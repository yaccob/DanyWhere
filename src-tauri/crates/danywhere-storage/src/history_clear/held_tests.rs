//! A dictation's writes while a clearing holds the database longer than
//! SQLite waits for a lock: none may fail with "database is locked", since
//! the dictation's entry would be missing from History. The clearing is
//! held in the middle of its write by the test (a progress handler on its
//! connection, once a second connection finds the database locked), not by
//! a load that might or might not be heavy enough, and SQLite's wait is
//! shortened, so the tests need seconds where a slow clearing of many
//! entries needs more than SQLite's five.

use super::*;
use danywhere_core::collected_context::ContextPiece;
use danywhere_core::dictation_context::{CapturedApp, EntryContextOutcome, SentAsContext};
use danywhere_core::dictation_record::{DeliveryWay, RecordedDelivery};
use danywhere_core::events::testing::RecordingSink;
use danywhere_core::failed_request::Reached;
use danywhere_core::history_entry::{EntryTextPiece, EntryTextPieces, TranscribedWith};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;

/// How long a connection waits for a lock here, instead of rusqlite's 5 s.
const SQLITE_WAITS: Duration = Duration::from_millis(200);
/// How long a clearing holds the database: far longer than that, also where
/// each of the sleeps SQLite makes of it lasts longer than asked (a busy Mac
/// took 2 s for 300 ms of them).
const HELD_FOR: Duration = Duration::from_secs(4);
/// The limit of every wait of these tests.
const LIMIT: Duration = Duration::from_secs(60);

/// The name of the thread whose connections are held.
const CLEARING: &str = "held-clearing";

fn open(dir: &Path) -> HistoryManager {
    HistoryManager::open(
        dir,
        Arc::new(RecordingSink::default()),
        Arc::new(|| danywhere_core::settings::RecordingStorageLimit::Unlimited),
    )
    .expect("open history")
}

fn save(history: &HistoryManager, name: &str) -> Result<i64> {
    let made_with = TranscribedWith {
        language: None,
        model: None,
        server: None,
    };
    history
        .save_entry(name.into(), "words".into(), false, None, made_with)
        .map(|entry| entry.id)
}

fn all() -> ClearRequest {
    ClearRequest {
        scope: ClearScope::All,
        include_saved: true,
        recordings_only: false,
        counted_up_to: None,
    }
}

/// Whether somebody holds the database at `path` against a write now.
fn locked(path: &Path) -> bool {
    let probe = Connection::open(path).unwrap();
    probe.busy_timeout(Duration::ZERO).unwrap();
    probe.execute_batch("BEGIN IMMEDIATE; ROLLBACK;").is_err()
}

/// Has every connection of `history` wait [`SQLITE_WAITS`], and the first
/// write of the thread [`CLEARING`] say that it holds the database (the
/// receiver) and go on holding it until the sender says so.
fn hold_the_clearing(history: &HistoryManager) -> (Receiver<()>, Sender<()>) {
    let (holding, held) = channel();
    let (go_on, may_go_on) = channel::<()>();
    let hold = Arc::new(Mutex::new(Some((holding, may_go_on))));
    let path = history.db_path().to_path_buf();
    let on_connect = move |conn: &mut Connection| {
        conn.busy_timeout(SQLITE_WAITS).unwrap();
        if std::thread::current().name() != Some(CLEARING) {
            return;
        }
        let (hold, path) = (hold.clone(), path.clone());
        let handler = move || {
            let mut hold = hold.lock().unwrap();
            if hold.is_some() && locked(&path) {
                let (holding, may_go_on) = hold.take().unwrap();
                let _ = holding.send(());
                let _ = may_go_on.recv_timeout(LIMIT);
            }
            false
        };
        conn.progress_handler(1, Some(handler)).unwrap();
    };
    assert!(history.on_connect.set(Box::new(on_connect)).is_ok());
    (held, go_on)
}

/// Runs `clearing`, and `write` once it holds the database, which it does
/// for [`HELD_FOR`]; what the write came to.
fn write_while_held<T: Send + 'static>(
    history: Arc<HistoryManager>,
    clearing: impl FnOnce(&HistoryManager) + Send + 'static,
    write: impl FnOnce(&HistoryManager) -> Result<T> + Send + 'static,
) -> Result<T> {
    let (held, go_on) = hold_the_clearing(&history);
    let clearing = {
        let history = history.clone();
        std::thread::Builder::new()
            .name(CLEARING.into())
            .spawn(move || clearing(&history))
            .unwrap()
    };
    held.recv_timeout(LIMIT)
        .expect("the clearing never held the database");
    let (written, came) = channel();
    std::thread::spawn(move || {
        let _ = written.send(write(&history));
    });
    // A write that failed beside the hold needs no more of it.
    let early = came.recv_timeout(HELD_FOR);
    go_on.send(()).unwrap();
    let outcome = match early {
        Err(RecvTimeoutError::Timeout) => came.recv_timeout(LIMIT).expect("the write never ended"),
        other => other.expect("the write panicked"),
    };
    clearing.join().expect("the clearing failed");
    outcome
}

/// The names of the recordings the entries in History have.
fn files(history: &HistoryManager) -> Vec<String> {
    let conn = history.get_connection().unwrap();
    let mut statement = conn
        .prepare("SELECT file_name FROM transcription_history ORDER BY id")
        .unwrap();
    let files = statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    files
}

/// Three entries, `before` a clearing's step, and a dictation saved while
/// `step` holds the database: its entry is in History afterwards.
fn saved_during(before: impl FnOnce(&HistoryManager), step: fn(&HistoryManager)) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let history = Arc::new(open(dir.path()));
    for n in 0..3 {
        save(&history, &format!("handy-{n}.opus")).unwrap();
    }
    before(&history);
    let saved = write_while_held(history.clone(), step, |history| {
        save(history, "handy-new.opus")
    });
    if let Err(e) = saved {
        panic!("a dictation's entry was not saved: {e}");
    }
    files(&history)
}

fn hide(history: &HistoryManager) {
    // Exactly what is there, as the question before it counted.
    let counted = history.count_to_clear(&all()).unwrap();
    let request = ClearRequest {
        counted_up_to: counted.newest,
        ..all()
    };
    history.hide_for_clearing(&request).unwrap().unwrap();
}

#[test]
fn a_dictation_is_saved_while_the_hiding_holds_the_database() {
    assert_eq!(saved_during(|_| (), hide), ["handy-new.opus"]);
}

#[test]
fn a_dictation_is_saved_while_a_step_of_deleting_holds_the_database() {
    let finish = |history: &HistoryManager| {
        assert_eq!(history.finish_every_clearing().unwrap().deleted, 3);
    };
    assert_eq!(saved_during(hide, finish), ["handy-new.opus"]);
}

#[test]
fn a_dictation_is_saved_while_undo_holds_the_database() {
    let undo = |history: &HistoryManager| {
        let batch = history.clearings_waiting().unwrap()[0];
        assert_eq!(history.undo_clearing(batch).unwrap().len(), 3);
    };
    assert_eq!(saved_during(hide, undo).len(), 4);
}

#[test]
fn a_dictation_is_saved_while_the_vacuum_holds_the_database() {
    let vacuum = |history: &HistoryManager| {
        history.give_space_back().unwrap();
    };
    assert_eq!(saved_during(|_| (), vacuum).len(), 4);
}

/// The recordings of a clearing of recordings only, whose rows go in one
/// step.
#[test]
fn a_dictation_is_saved_while_the_recordings_cleared_hold_the_database() {
    let recordings = ClearRequest {
        recordings_only: true,
        ..all()
    };
    let hide = move |history: &HistoryManager| {
        assert!(history.hide_for_clearing(&recordings).unwrap().is_some());
    };
    let finish = |history: &HistoryManager| {
        assert_eq!(history.finish_every_clearing().unwrap().deleted, 3);
    };
    assert_eq!(saved_during(hide, finish).len(), 4);
}

/// A write of what a dictation's entry holds beside its text, right after
/// the entry was saved.
type EntryWrite = fn(&HistoryManager, i64) -> Result<()>;

/// What a dictation stores with its entry afterwards waits the same way:
/// its window, its context, its pieces and where it went. Each against a
/// clearing of its own, side by side.
#[test]
fn what_belongs_to_the_entry_is_stored_while_a_clearing_holds_the_database() {
    let writes: [(&str, EntryWrite); 8] = [
        ("window", |history, id| {
            let window = CapturedApp {
                app_id: "com.example.editor".into(),
                app_name: "Editor".into(),
                title: None,
            };
            history.record_entry_context(id, Some(&window), &[], None)
        }),
        ("context's outcome", |history, id| {
            let outcome = EntryContextOutcome::NotAsked;
            history.record_context_outcome(id, Some(&outcome))
        }),
        ("context pieces", |history, id| {
            let piece = ContextPiece {
                text: "a piece".into(),
                app: None,
            };
            history.record_entry_pieces(id, &[piece])
        }),
        ("text pieces", |history, id| {
            let pieces = EntryTextPieces {
                pieces: vec![EntryTextPiece {
                    text: "a piece".into(),
                    ..Default::default()
                }],
                ..Default::default()
            };
            history.record_entry_text_pieces(id, &pieces)
        }),
        ("delivery", |history, id| {
            let delivered = RecordedDelivery {
                way: DeliveryWay::Service,
                paste_method: None,
                app_name: None,
                text: "words".into(),
                append_text: String::new(),
                at: 0,
            };
            history.record_entry_delivered(id, &delivered)
        }),
        ("recording not saved", |history, id| {
            history.recording_not_saved(id)
        }),
        ("History's own clock", |history, _| {
            // Its failure is only logged, so what it notes is looked at.
            history.set_age_limit(AgeLimit {
                keep: Arc::new(|| HistoryKeepFor::Forever),
                uptime: Arc::new(danywhere_core::history_keep::NoUptime),
                clock: AgeLimit::computer_clock(),
            });
            history.cleanup_old_entries()?;
            let noted: i64 = history.get_connection()?.query_row(
                "SELECT COUNT(*) FROM history_clock",
                [],
                |row| row.get(0),
            )?;
            anyhow::ensure!(noted == 1, "the clock was not noted");
            Ok(())
        }),
        ("sent as context", |history, id| {
            history.sent_as_context(&[id], Reached::Yes);
            let marked: bool = history.get_connection()?.query_row(
                "SELECT sent_as_context IS NOT NULL FROM transcription_history WHERE id = ?1",
                [id],
                |row| row.get(0),
            )?;
            anyhow::ensure!(marked, "not marked");
            Ok(())
        }),
    ];
    let failed: Vec<String> = std::thread::scope(|scope| {
        let running = writes.map(|(name, write)| {
            scope.spawn(move || {
                let dir = tempfile::tempdir().unwrap();
                let history = Arc::new(open(dir.path()));
                let old = save(&history, "handy-old.opus").unwrap();
                let new = save(&history, "handy-new.opus").unwrap();
                let clear_old = move |history: &HistoryManager| {
                    let request = ClearRequest {
                        scope: ClearScope::Entries { ids: vec![old] },
                        ..all()
                    };
                    history.hide_for_clearing(&request).unwrap().unwrap();
                };
                write_while_held(history, clear_old, move |history| write(history, new))
                    .err()
                    .map(|e| format!("{name}: {e}"))
            })
        });
        running
            .into_iter()
            .filter_map(|run| run.join().unwrap())
            .collect()
    });
    assert_eq!(failed, Vec::<String>::new());
}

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

/// A connection that looks at what the others do and waits for nobody. One
/// for all looks of a test: they come at every step SQLite makes, thousands
/// a statement, and opening one for each took a busy machine minutes.
fn probe(path: &Path) -> Connection {
    let probe = Connection::open(path).unwrap();
    probe.busy_timeout(Duration::ZERO).unwrap();
    probe
}

/// Whether somebody holds the database against a write now.
fn locked(probe: &Connection) -> bool {
    probe.execute_batch("BEGIN IMMEDIATE; ROLLBACK;").is_err()
}

/// Whether somebody reads the database now and nobody writes: a write can
/// begin beside it, and can't be committed.
fn read_from(probe: &Connection) -> bool {
    !locked(probe) && probe.execute_batch("BEGIN EXCLUSIVE; ROLLBACK;").is_err()
}

/// Whether the database is as `is_so`, a query, asks.
fn is_so(probe: &Connection, is_so: &str) -> bool {
    probe.query_row(is_so, [], |row| row.get(0)).unwrap()
}

/// Has every connection of `history` wait [`SQLITE_WAITS`], and the thread
/// [`CLEARING`] stop the first time it is in the middle of a statement and
/// `holds` says of the database that this is the moment: it says so (the
/// receiver) and holds what it has of the database until the sender says to
/// go on.
fn hold_the_clearing(
    history: &HistoryManager,
    holds: impl Fn(&Connection) -> bool + Send + Sync + 'static,
) -> (Receiver<()>, Sender<()>) {
    hold_the_clearing_looking_every(1, history, holds)
}

/// [`hold_the_clearing`], looking at every `steps`th step SQLite makes of a
/// statement: a clearing of many entries makes hundreds of thousands, and a
/// look at each takes a busy machine minutes.
fn hold_the_clearing_looking_every(
    steps: std::os::raw::c_int,
    history: &HistoryManager,
    holds: impl Fn(&Connection) -> bool + Send + Sync + 'static,
) -> (Receiver<()>, Sender<()>) {
    let (holding, held) = channel();
    let (go_on, may_go_on) = channel::<()>();
    let probe = probe(history.db_path());
    let holds = Arc::new(holds);
    let hold = Arc::new(Mutex::new(Some((holding, may_go_on, probe))));
    let on_connect = move |conn: &mut Connection| {
        conn.busy_timeout(SQLITE_WAITS).unwrap();
        if std::thread::current().name() != Some(CLEARING) {
            return;
        }
        let (hold, holds) = (hold.clone(), holds.clone());
        let handler = move || {
            let mut hold = hold.lock().unwrap();
            if hold.as_ref().is_some_and(|(_, _, probe)| holds(probe)) {
                let (holding, may_go_on, _) = hold.take().unwrap();
                let _ = holding.send(());
                let _ = may_go_on.recv_timeout(LIMIT);
            }
            false
        };
        conn.progress_handler(steps, Some(handler)).unwrap();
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
    write_while(history, locked, clearing, write)
}

/// [`write_while_held`], with the moment the clearing is held at
/// ([`hold_the_clearing`]).
fn write_while<T: Send + 'static>(
    history: Arc<HistoryManager>,
    holds: fn(&Connection) -> bool,
    clearing: impl FnOnce(&HistoryManager) + Send + 'static,
    write: impl FnOnce(&HistoryManager) -> Result<T> + Send + 'static,
) -> Result<T> {
    let (held, go_on) = hold_the_clearing(&history, holds);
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

/// A clearing made in the gap between the last page another one deletes and
/// its next look for more (here as a write, which is sure to come between):
/// the one that ends doesn't take it along.
#[test]
fn a_clearing_made_as_another_ends_can_be_taken_back() {
    let dir = tempfile::tempdir().unwrap();
    let history = Arc::new(open(dir.path()));
    save(&history, "handy-old.opus").unwrap();
    hide(&history);
    save(&history, "handy-new.opus").unwrap();
    let hidden = write_while_held(
        history.clone(),
        |history| {
            history.finish_every_clearing().unwrap();
        },
        |history| history.write(|conn| history.hide_on(conn, &all(), None)),
    );
    let (batch, ids) = hidden.unwrap().unwrap();
    assert_eq!(history.undo_clearing(batch).unwrap(), ids);
    assert_eq!(files(&history), ["handy-new.opus"]);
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
    assert_eq!(failed_beside_a_clearing(writes, |_, _| ()), NONE);
}

/// No write failed.
const NONE: [String; 0] = [];

/// Runs each of `writes` on an entry of a History of its own, made ready by
/// `ready`, side by side, while a clearing of another entry holds the
/// database; those that failed, with why.
fn failed_beside_a_clearing<const N: usize>(
    writes: [(
        &str,
        impl Fn(&HistoryManager, i64) -> Result<()> + Send + 'static,
    ); N],
    ready: fn(&HistoryManager, i64),
) -> Vec<String> {
    std::thread::scope(|scope| {
        let running = writes.map(|(name, write)| {
            scope.spawn(move || {
                let dir = tempfile::tempdir().unwrap();
                let history = Arc::new(open(dir.path()));
                let old = save(&history, "handy-old.opus").unwrap();
                let new = save(&history, "handy-new.opus").unwrap();
                ready(&history, new);
                let clear_old = move |history: &HistoryManager| hide_entry(history, old);
                write_while_held(history, clear_old, move |history| write(history, new))
                    .err()
                    .map(|e| format!("{name}: {e}"))
            })
        });
        running
            .into_iter()
            .filter_map(|run| run.join().unwrap())
            .collect()
    })
}

fn hide_entry(history: &HistoryManager, id: i64) {
    let request = ClearRequest {
        scope: ClearScope::Entries { ids: vec![id] },
        ..all()
    };
    history.hide_for_clearing(&request).unwrap().unwrap();
}

/// A step that keeps reading from everybody else too, as a large one does
/// once its changes no longer fit into SQLite's memory, for longer than a
/// connection waits: the entry is saved after it all the same.
#[test]
fn a_dictation_is_saved_after_a_step_beside_which_nothing_can_be_read() {
    let dir = tempfile::tempdir().unwrap();
    let history = Arc::new(open(dir.path()));
    let shorter = |conn: &mut Connection| conn.busy_timeout(SQLITE_WAITS).unwrap();
    assert!(history.on_connect.set(Box::new(shorter)).is_ok());
    let clearing = history.hold_as_a_clearing(super::held::Held::Everything);
    let (saved, came) = channel();
    let saving = history.clone();
    history.save_queue().push(Box::new(move || {
        let _ = saved.send(save(&saving, "handy-new.opus"));
    }));
    // One that failed beside the hold needs no more of it.
    let early = came.recv_timeout(HELD_FOR);
    drop(clearing);
    let outcome = early.or_else(|_| came.recv_timeout(LIMIT));
    outcome.expect("the save never ended").expect("not saved");
    assert_eq!(files(&history), ["handy-new.opus"]);
}

mod orders;
mod other_writes;
mod read_back;
mod version_back;

/// Two dictations in one window, and what a third's post-processing asks
/// History about them before its text goes in.
mod before_the_text {
    use super::*;
    use crate::history_clear::held::Held;
    use crate::save_queue::BesideTheText;
    use danywhere_core::dictation_context::{ContextQuery, EarlierDictations, SamePlace};

    fn editor() -> CapturedApp {
        CapturedApp {
            app_id: "com.example.editor".into(),
            app_name: "Editor".into(),
            title: None,
        }
    }

    fn dictate(history: &HistoryManager, name: &str) -> i64 {
        let id = save(history, name).unwrap();
        history
            .record_entry_context(id, Some(&editor()), &[], None)
            .unwrap();
        id
    }

    /// The earlier dictations found, by their numbers.
    fn earlier(history: &BesideTheText) -> Result<Vec<i64>> {
        earlier_after(history, None)
    }

    /// [`earlier`], waiting for so many jobs only.
    fn earlier_after(history: &BesideTheText, waits_for: Option<u64>) -> Result<Vec<i64>> {
        let query = ContextQuery {
            waits_for,
            before_timestamp: i64::MAX,
            before_id: i64::MAX,
            ..ContextQuery::default()
        };
        let place = SamePlace::App {
            app_id: editor().app_id,
        };
        let found = history.earlier_in_place(&place, &query, 0, &[])?;
        Ok(found.into_iter().map(|(id, _)| id).collect())
    }

    /// While a step can be read beside, the earlier dictations come at
    /// once; while it can't, they are done without soon, not after the five
    /// seconds SQLite waits.
    #[test]
    fn earlier_dictations_come_at_once_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let history = Arc::new(open(dir.path()));
        let first = dictate(&history, "handy-1.opus");
        let asked = BesideTheText(history.clone());
        {
            let _clearing = history.hold_as_a_clearing(Held::Writes);
            assert_eq!(earlier(&asked).unwrap(), [first]);
        }
        {
            let _clearing = history.hold_as_a_clearing(Held::Everything);
            let started = std::time::Instant::now();
            assert!(earlier(&asked).is_err());
            assert!(asked.made_at(first).is_err());
            // A quarter of a second each, where SQLite alone takes 10 s for
            // both; the limit lies between them, since a busy machine makes
            // each of SQLite's short sleeps many times as long.
            assert!(started.elapsed() < Duration::from_secs(8));
        }
        assert_eq!(earlier(&asked).unwrap(), [first]);
    }

    /// The dictation before is among them also where it is stored only
    /// now, and where it isn't stored in time, none are taken: the newest
    /// would be missing.
    #[test]
    fn the_dictation_before_is_waited_for_a_moment() {
        let dir = tempfile::tempdir().unwrap();
        let history = Arc::new(open(dir.path()));
        let first = dictate(&history, "handy-1.opus");
        let asked = BesideTheText(history.clone());
        let (go_on, may_go_on) = channel::<()>();
        let (saved, came) = channel();
        let saving = history.clone();
        history.save_queue().push(Box::new(move || {
            let _ = may_go_on.recv_timeout(LIMIT);
            saved.send(dictate(&saving, "handy-2.opus")).unwrap();
        }));
        assert!(earlier(&asked).is_err());
        drop(go_on);
        let second = came.recv_timeout(LIMIT).unwrap();
        assert!(history.save_queue().wait_until_done(LIMIT));
        assert_eq!(earlier(&asked).unwrap(), [second, first]);
    }

    /// The dictation that asks may be on its way itself, redone for the
    /// application in front: its own entry waits for a clearing's step, and
    /// the earlier ones, which are there and can be read, come all the same.
    #[test]
    fn a_dictation_s_own_entry_on_its_way_isn_t_waited_for() {
        let dir = tempfile::tempdir().unwrap();
        let history = Arc::new(open(dir.path()));
        let first = dictate(&history, "handy-1.opus");
        let asked = BesideTheText(history.clone());
        let waits_for = Some(history.save_queue().handed_over());
        let clearing = history.hold_as_a_clearing(Held::Writes);
        let saving = history.clone();
        history.save_queue().push(Box::new(move || {
            dictate(&saving, "handy-own.opus");
        }));
        assert_eq!(earlier_after(&asked, waits_for).unwrap(), [first]);
        assert!(asked.made_at(first).unwrap().is_some());
        drop(clearing);
        assert!(history.save_queue().wait_until_done(LIMIT));
    }

    /// The limits applied after an entry may delete many recordings, which
    /// takes longer than the text waits: nobody waits for them.
    #[test]
    fn the_limits_applied_after_an_entry_aren_t_waited_for() {
        let dir = tempfile::tempdir().unwrap();
        let history = Arc::new(open(dir.path()));
        let first = dictate(&history, "handy-1.opus");
        let asked = BesideTheText(history.clone());
        let (began, begins) = channel();
        let (go_on, may_go_on) = channel::<()>();
        history.save_queue().push_last(Box::new(move || {
            began.send(()).unwrap();
            let _ = may_go_on.recv_timeout(LIMIT);
        }));
        begins.recv_timeout(LIMIT).unwrap();
        assert_eq!(earlier(&asked).unwrap(), [first]);
        drop(go_on);
    }

    /// That earlier dictations went out as context is noted once the
    /// database is free, and nobody waits for it.
    #[test]
    fn what_went_out_as_context_is_noted_beside_the_text() {
        let dir = tempfile::tempdir().unwrap();
        let history = Arc::new(open(dir.path()));
        let first = dictate(&history, "handy-1.opus");
        let asked = BesideTheText(history.clone());
        let clearing = history.hold_as_a_clearing(Held::Everything);
        let (noted, came) = channel();
        let noting = std::thread::spawn(move || {
            asked.sent_as_context(&[first], Reached::Yes);
            noted.send(()).unwrap();
        });
        came.recv_timeout(Duration::from_secs(15))
            .expect("waited for the clearing");
        noting.join().unwrap();
        assert!(!history.save_queue().so_far().done());
        drop(clearing);
        assert!(history.save_queue().wait_until_done(LIMIT));
        let entry =
            HistoryManager::entry_with_conn(&history.get_connection().unwrap(), first).unwrap();
        assert!(entry.window_context.sent_as_context_at.is_some());
    }
}

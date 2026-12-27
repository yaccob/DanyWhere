mod entry_tests;

use super::*;
use danywhere_core::collected_context::ContextPiece;
use danywhere_core::events::testing::RecordingSink;
use danywhere_core::events::CoreEvent;
use std::path::PathBuf;
use std::sync::Mutex;

const DAY: i64 = 24 * 60 * 60;

struct Open {
    dir: tempfile::TempDir,
    history: Arc<HistoryManager>,
    announced: Arc<RecordingSink>,
}

fn open_in(dir: tempfile::TempDir) -> Open {
    let announced = Arc::new(RecordingSink::default());
    let history = HistoryManager::open(
        dir.path(),
        announced.clone(),
        Arc::new(|| danywhere_core::settings::RecordingStorageLimit::Unlimited),
    )
    .expect("open history");
    Open {
        dir,
        history: Arc::new(history),
        announced,
    }
}

fn open() -> Open {
    open_in(tempfile::tempdir().expect("temp dir"))
}

/// A secret no other text holds, so finding it in the file's bytes means it
/// is still readable there.
fn secret(n: usize) -> String {
    format!("zebra-quartz-{n:05}-whisper-of-the-entry")
}

impl Open {
    /// An entry made `age` seconds ago with `text`, a recording, an
    /// instruction's audio, a player's copy, two versions and pieces of both
    /// kinds; its id.
    fn entry(&self, age: i64, text: &str, saved: bool) -> i64 {
        let timestamp = Utc::now().timestamp() - age;
        let conn = self.history.connection_for_a_test().unwrap();
        let file = format!("handy-{timestamp}-{}.opus", text.len() + rand_suffix());
        let instruction = crate::history::spoken_instruction_file_name(&file);
        let versions = serde_json::json!([
            { "text": text, "steps": [{ "by": "transcription" }] },
            { "text": format!("{text} (improved)"), "steps": [{ "by": "ai" }] },
        ])
        .to_string();
        conn.execute(
            "INSERT INTO transcription_history
                (file_name, timestamp, saved, title, transcription_text, post_processed_text,
                 post_process_requested, versions, spoken_instruction, spoken_instruction_file,
                 window_title)
             VALUES (?1, ?2, ?3, 'title', ?4, ?5, 1, ?6, 'make it short', ?7, ?8)",
            params![
                file,
                timestamp,
                saved,
                text,
                format!("{text} (improved)"),
                versions,
                instruction,
                format!("Window of {text}")
            ],
        )
        .unwrap();
        let id = conn.last_insert_rowid();
        let dir = self.history.recordings_dir();
        fs::write(dir.join(&file), format!("audio of {text}")).unwrap();
        fs::write(dir.join(&instruction), "instruction audio").unwrap();
        fs::create_dir_all(self.history.playback_dir()).unwrap();
        let stem = file.trim_end_matches(".opus");
        fs::write(
            self.history
                .playback_dir()
                .join(format!("{stem}-123456789.wav")),
            "copy",
        )
        .unwrap();
        drop(conn);
        let mut conn = self.history.connection_for_a_test().unwrap();
        crate::context_piece_history::record_entry_pieces(
            &mut conn,
            id,
            &[
                ContextPiece {
                    text: format!("context piece of {text}"),
                    app: Some("Mail".into()),
                },
                ContextPiece {
                    text: "a context piece shared by all".into(),
                    app: None,
                },
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO entry_text_pieces (entry_id, position, text, app, taken_at_ms, spoken_from_ms)
             VALUES (?1, 0, ?2, 'Notes', 1, 2)",
            params![id, format!("text piece of {text}")],
        )
        .unwrap();
        id
    }

    /// Every row of History and its pieces, as text: what "as it was" means.
    fn snapshot(&self) -> String {
        let conn = self.history.get_connection().unwrap();
        let mut out = String::new();
        for (table, order) in [
            ("transcription_history", "id"),
            ("entry_text_pieces", "entry_id, position"),
        ] {
            let mut statement = conn
                .prepare(&format!("SELECT * FROM {table} ORDER BY {order}"))
                .unwrap();
            let count = statement.column_count();
            let rows = statement
                .query_map([], |row| {
                    let values: Vec<String> = (0..count)
                        .map(|i| format!("{:?}", row.get_ref(i).unwrap()))
                        .collect();
                    Ok(values.join("|"))
                })
                .unwrap();
            for row in rows {
                out.push_str(&row.unwrap());
                out.push('\n');
            }
        }
        let mut statement = conn
            .prepare(
                "SELECT p.entry_id, p.position, p.app, t.text FROM entry_context_pieces p
                 JOIN context_piece_texts t ON t.id = p.text_id ORDER BY p.entry_id, p.position",
            )
            .unwrap();
        let rows = statement
            .query_map([], |row| {
                Ok(format!(
                    "{}|{}|{:?}|{}",
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, String>(3)?
                ))
            })
            .unwrap();
        for row in rows {
            out.push_str(&row.unwrap());
            out.push('\n');
        }
        out
    }

    fn ids(&self) -> Vec<i64> {
        let conn = self.history.get_connection().unwrap();
        let mut statement = conn
            .prepare("SELECT id FROM transcription_history ORDER BY id")
            .unwrap();
        let ids = statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<i64>>>()
            .unwrap();
        ids
    }

    /// The files of the database and beside it that hold `needle`.
    fn files_holding(&self, needle: &str) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for file in fs::read_dir(self.dir.path()).unwrap().flatten() {
            let name = file.file_name().to_string_lossy().to_string();
            if !name.starts_with("history") || !file.path().is_file() {
                continue;
            }
            let bytes = fs::read(file.path()).unwrap();
            if bytes
                .windows(needle.len())
                .any(|window| window == needle.as_bytes())
            {
                found.push(file.path());
            }
        }
        found
    }

    fn recordings(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.history.recordings_dir())
            .unwrap()
            .flatten()
            .map(|f| f.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        names
    }

    fn deleted_announced(&self) -> Vec<i64> {
        self.announced
            .take()
            .into_iter()
            .filter_map(|event| match event {
                CoreEvent::History(HistoryChange::Deleted { id }) => Some(id),
                _ => None,
            })
            .collect()
    }
}

fn counts(count: ClearCount) -> (u32, u32) {
    (count.entries, count.saved)
}

fn rand_suffix() -> usize {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn request(scope: ClearScope) -> ClearRequest {
    ClearRequest {
        scope,
        include_saved: false,
        recordings_only: false,
        counted_up_to: None,
    }
}

#[test]
fn deleting_one_entry_leaves_nothing_of_it_readable_in_the_file() {
    let h = open();
    let keep = h.entry(10, &secret(1), false);
    let gone = h.entry(5, &secret(2), false);
    pollster_block(h.history.delete_entry(gone)).unwrap();
    assert_eq!(h.ids(), vec![keep]);
    assert_eq!(h.files_holding(&secret(2)), Vec::<PathBuf>::new());
    assert!(!h.files_holding(&secret(1)).is_empty());
    // Nor its files: only the other entry's recording and instruction stay.
    let left = h.recordings();
    assert_eq!(left.len(), 2, "{left:?}");
    let conn = h.history.get_connection().unwrap();
    let kept = HistoryManager::entry_with_conn(&conn, keep).unwrap();
    assert!(left.contains(&kept.file_name), "{left:?}");
}

#[test]
fn clearing_everything_leaves_nothing_readable_and_removes_the_files_set_aside() {
    let h = open();
    for n in 0..30 {
        h.entry(n * DAY, &secret(n as usize), n % 7 == 0);
    }
    fs::write(
        h.dir.path().join("history.unreadable-20261205-041500.db"),
        secret(99),
    )
    .unwrap();
    fs::write(
        h.dir
            .path()
            .join("history.unreadable-20261205-041500.db-journal"),
        "x",
    )
    .unwrap();
    let all = ClearRequest {
        scope: ClearScope::All,
        include_saved: true,
        recordings_only: false,
        counted_up_to: None,
    };
    assert_eq!(
        h.history.count_to_clear(&all).unwrap(),
        ClearCount {
            entries: 30,
            saved: 5,
            newest: Some(30),
            set_aside: 1,
        }
    );
    let batch = h.history.hide_for_clearing(&all).unwrap().unwrap();
    assert_eq!(batch.count, 30);
    assert_eq!(h.ids(), Vec::<i64>::new());
    let finished = h.history.finish_clearing(batch.batch).unwrap();
    assert_eq!(
        finished,
        Finished {
            deleted: 30,
            left: 0
        }
    );
    h.history.give_space_back().unwrap();
    for n in 0..30 {
        assert_eq!(h.files_holding(&secret(n)), Vec::<PathBuf>::new(), "{n}");
    }
    assert_eq!(h.files_holding(&secret(99)), Vec::<PathBuf>::new());
    assert_eq!(h.recordings(), Vec::<String>::new());
    let playback: Vec<_> = fs::read_dir(h.history.playback_dir()).unwrap().collect();
    assert!(playback.is_empty());
    assert!(!h
        .dir
        .path()
        .join("history.unreadable-20261205-041500.db-journal")
        .exists());
}

#[test]
fn entries_with_a_star_stay_unless_asked_for() {
    let h = open();
    let plain = h.entry(3 * DAY, "plain", false);
    let starred = h.entry(2 * DAY, "starred", true);
    let all = request(ClearScope::All);
    assert_eq!(counts(h.history.count_to_clear(&all).unwrap()), (2, 1));
    let batch = h.history.hide_for_clearing(&all).unwrap().unwrap();
    assert_eq!(batch.count, 1);
    assert_eq!(h.ids(), vec![starred]);
    assert_eq!(h.deleted_announced(), vec![plain]);
}

#[test]
fn older_than_takes_only_the_older_entries() {
    let h = open();
    let old = h.entry(40 * DAY, "old", false);
    let old_starred = h.entry(41 * DAY, "old starred", true);
    let young = h.entry(DAY, "young", false);
    let before = Utc::now().timestamp() - 30 * DAY;
    let scope = request(ClearScope::OlderThan { before });
    assert_eq!(counts(h.history.count_to_clear(&scope).unwrap()), (2, 1));
    h.history.hide_for_clearing(&scope).unwrap().unwrap();
    assert_eq!(h.ids(), vec![old_starred, young]);
    let _ = old;
}

#[test]
fn the_entries_a_filter_showed_go_by_their_ids_not_one_that_came_in_since() {
    let h = open();
    let a = h.entry(10, "a", false);
    let b = h.entry(9, "b", true);
    let c = h.entry(8, "c", false);
    let shown = ClearRequest {
        scope: ClearScope::Entries { ids: vec![a, b] },
        include_saved: true,
        recordings_only: false,
        counted_up_to: None,
    };
    assert_eq!(counts(h.history.count_to_clear(&shown).unwrap()), (2, 1));
    // A dictation comes in while the question is open.
    let d = h.entry(0, "a", false);
    h.history.hide_for_clearing(&shown).unwrap().unwrap();
    assert_eq!(h.ids(), vec![c, d]);
}

#[test]
fn everything_means_what_the_question_counted() {
    let h = open();
    let a = h.entry(10, "a", false);
    let counted = h.history.count_to_clear(&request(ClearScope::All)).unwrap();
    assert_eq!(counted.newest, Some(a));
    let b = h.entry(0, "came in while the question was open", false);
    let batch = h
        .history
        .hide_for_clearing(&ClearRequest {
            counted_up_to: counted.newest,
            ..request(ClearScope::All)
        })
        .unwrap()
        .unwrap();
    assert_eq!(batch.count, 1);
    assert_eq!(h.ids(), vec![b]);
}

#[test]
fn hidden_entries_are_found_nowhere() {
    let h = open();
    h.entry(10, "hidden one", false);
    let batch = h
        .history
        .hide_for_clearing(&request(ClearScope::All))
        .unwrap()
        .unwrap();
    assert!(h.history.get_latest_completed_entry().unwrap().is_none());
    assert!(h.history.latest_dictations(10).unwrap().is_empty());
    let page = pollster_block(h.history.get_history_entries(None, Some(10))).unwrap();
    assert!(page.entries.is_empty());
    h.history.undo_clearing(batch.batch).unwrap();
    assert_eq!(h.history.latest_dictations(10).unwrap().len(), 1);
}

#[test]
fn undo_brings_everything_back_as_it_was() {
    let h = open();
    for n in 0..12 {
        h.entry((20 - n) * DAY, &format!("entry {n}"), n % 3 == 0);
    }
    let before = h.snapshot();
    let files = h.recordings();
    for request in [
        ClearRequest {
            scope: ClearScope::All,
            include_saved: true,
            recordings_only: false,
            counted_up_to: None,
        },
        request(ClearScope::OlderThan {
            before: Utc::now().timestamp() - 10 * DAY,
        }),
        ClearRequest {
            scope: ClearScope::Entries { ids: vec![2, 5, 9] },
            include_saved: true,
            recordings_only: true,
            counted_up_to: None,
        },
    ] {
        let batch = h.history.hide_for_clearing(&request).unwrap().unwrap();
        assert_ne!(h.snapshot(), before, "{request:?}");
        let back = h.history.undo_clearing(batch.batch).unwrap();
        assert_eq!(back.len() as u32, batch.count);
        assert_eq!(h.snapshot(), before, "{request:?}");
        assert_eq!(h.recordings(), files);
        assert!(h.history.clearings_waiting().unwrap().is_empty());
    }
}

#[test]
fn undo_after_the_clearing_finished_brings_nothing_back() {
    let h = open();
    h.entry(10, "x", false);
    let batch = h
        .history
        .hide_for_clearing(&request(ClearScope::All))
        .unwrap()
        .unwrap();
    h.history.finish_clearing(batch.batch).unwrap();
    assert_eq!(
        h.history.undo_clearing(batch.batch).unwrap(),
        Vec::<i64>::new()
    );
    assert!(h.ids().is_empty());
}

#[test]
fn only_the_recordings_go_and_the_texts_stay() {
    let h = open();
    let a = h.entry(10, "first", false);
    let b = h.entry(9, "second", true);
    let only = ClearRequest {
        scope: ClearScope::All,
        include_saved: false,
        recordings_only: true,
        counted_up_to: None,
    };
    assert_eq!(counts(h.history.count_to_clear(&only).unwrap()), (2, 1));
    let batch = h.history.hide_for_clearing(&only).unwrap().unwrap();
    assert_eq!(batch.count, 1);
    h.history.finish_clearing(batch.batch).unwrap();
    assert_eq!(h.ids(), vec![a, b]);
    let conn = h.history.get_connection().unwrap();
    let a_entry = HistoryManager::entry_with_conn(&conn, a).unwrap();
    assert!(a_entry.recording_removed);
    assert_eq!(a_entry.spoken_instruction_file, None);
    assert_eq!(a_entry.transcription_text, "first");
    assert!(
        !HistoryManager::entry_with_conn(&conn, b)
            .unwrap()
            .recording_removed
    );
    // b's recording and instruction stay.
    assert_eq!(h.recordings().len(), 2);
}

#[test]
fn a_deleted_entry_s_text_leaves_the_requests_newer_entries_kept() {
    let h = open();
    let old = h.entry(5 * DAY, &secret(7), false);
    let newer = h.entry(DAY, "newer", false);
    let conn = h.history.connection_for_a_test().unwrap();
    let versions = serde_json::json!([
        { "text": "newer", "steps": [{ "by": "transcription" }] },
        { "text": "newer, improved", "steps": [{ "by": "ai", "request": {
            "system": format!("Rules\n<earlier number=\"1\">\n{}\n</earlier>", secret(7)),
            "user": "newer",
            "context_entry_ids": [old]
        }}]},
    ])
    .to_string();
    conn.execute(
        "UPDATE transcription_history SET versions = ?1 WHERE id = ?2",
        params![versions, newer],
    )
    .unwrap();
    drop(conn);
    pollster_block(h.history.delete_entry(old)).unwrap();
    assert_eq!(h.files_holding(&secret(7)), Vec::<PathBuf>::new());
    let conn = h.history.get_connection().unwrap();
    let kept: String = conn
        .query_row(
            "SELECT versions FROM transcription_history WHERE id = ?1",
            [newer],
            |row| row.get(0),
        )
        .unwrap();
    let kept: serde_json::Value = serde_json::from_str(&kept).unwrap();
    let request = &kept[1]["steps"][0]["request"];
    assert_eq!(
        request["system"],
        serde_json::json!("Rules\n<earlier number=\"1\">\n(deleted)\n</earlier>")
    );
    assert_eq!(request["context_entry_ids"], serde_json::json!([old]));
}

#[test]
fn a_file_that_can_t_be_deleted_keeps_its_entry_hidden_until_the_next_start_finishes_it() {
    let h = open();
    let id = h.entry(10, &secret(3), false);
    let file = {
        let conn = h.history.get_connection().unwrap();
        HistoryManager::entry_with_conn(&conn, id)
            .unwrap()
            .file_name
    };
    // A file the system won't delete now (on Windows a file another program
    // holds open): here a folder in its place.
    let path = h.history.recordings_dir().join(&file);
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    fs::write(path.join("inside"), "x").unwrap();
    let batch = h
        .history
        .hide_for_clearing(&request(ClearScope::All))
        .unwrap()
        .unwrap();
    let finished = h.history.finish_clearing(batch.batch).unwrap();
    assert_eq!(
        finished,
        Finished {
            deleted: 0,
            left: 1
        }
    );
    assert!(h.ids().is_empty(), "it stays hidden");
    assert_eq!(h.history.clearings_waiting().unwrap(), vec![batch.batch]);
    // The next start, once the file lets go.
    fs::remove_dir_all(&path).unwrap();
    let dir = h.dir;
    drop(h.history);
    let h = open_in(dir);
    let finished = h.history.finish_every_clearing().unwrap();
    assert_eq!(
        finished,
        Finished {
            deleted: 1,
            left: 0
        }
    );
    assert!(h.ids().is_empty());
    assert_eq!(h.files_holding(&secret(3)), Vec::<PathBuf>::new());
}

/// A clearing an earlier build left unfinished, whose mirror lacks columns
/// a later build's migrations added to the entries (as `failed_step` and
/// `post_process_requested` came): its id, and the entry kept beside it.
fn clearing_left_by_an_older_build(h: &Open) -> (i64, i64, i64) {
    let keep = h.entry(20, &secret(41), false);
    let gone = h.entry(10, &secret(42), true);
    let batch = h
        .history
        .hide_for_clearing(&ClearRequest {
            scope: ClearScope::Entries { ids: vec![gone] },
            include_saved: true,
            recordings_only: false,
            counted_up_to: None,
        })
        .unwrap()
        .unwrap();
    let conn = h.history.connection_for_a_test().unwrap();
    for column in ["failed_step", "post_process_requested"] {
        conn.execute(
            &format!("ALTER TABLE history_clear_entries DROP COLUMN {column}"),
            [],
        )
        .unwrap();
    }
    (batch.batch, keep, gone)
}

#[test]
fn a_clearing_an_older_build_left_is_finished_at_the_next_start() {
    let h = open();
    let (_, keep, _) = clearing_left_by_an_older_build(&h);
    let dir = h.dir;
    drop(h.history);
    let h = open_in(dir);
    assert_eq!(
        h.history.finish_every_clearing().unwrap(),
        Finished {
            deleted: 1,
            left: 0
        }
    );
    assert!(h.history.clearings_waiting().unwrap().is_empty());
    assert_eq!(h.files_holding(&secret(42)), Vec::<PathBuf>::new());
    // Deleting goes on as before, and so does the next clearing.
    pollster_block(h.history.delete_entry(keep)).unwrap();
    assert!(h.ids().is_empty());
    assert_eq!(h.files_holding(&secret(41)), Vec::<PathBuf>::new());
}

#[test]
fn a_later_build_deletes_and_clears_while_an_older_build_s_clearing_waits() {
    let h = open();
    let (batch, keep, _) = clearing_left_by_an_older_build(&h);
    let third = h.entry(5, &secret(43), false);
    pollster_block(h.history.delete_entry(third)).unwrap();
    assert_eq!(h.ids(), vec![keep]);
    assert_eq!(h.files_holding(&secret(43)), Vec::<PathBuf>::new());
    assert_eq!(h.history.clearings_waiting().unwrap(), vec![batch]);
}

#[test]
fn undo_brings_back_a_clearing_an_older_build_hid() {
    let h = open();
    let (batch, keep, gone) = clearing_left_by_an_older_build(&h);
    assert_eq!(h.history.undo_clearing(batch).unwrap(), vec![gone]);
    assert_eq!(h.ids(), vec![keep, gone]);
    let conn = h.history.get_connection().unwrap();
    let back = HistoryManager::entry_with_conn(&conn, gone).unwrap();
    assert_eq!(back.transcription_text, secret(42));
    assert!(back.saved);
}

#[test]
fn a_database_another_program_reads_leaves_nothing_half_deleted() {
    let h = open();
    let a = h.entry(10, &secret(4), false);
    let b = h.entry(9, &secret(5), false);
    let before = h.snapshot();
    let files = h.recordings();
    // Another process holds a read lock: nothing can be written.
    let reader = Connection::open(h.dir.path().join("history.db")).unwrap();
    reader
        .execute_batch("BEGIN; SELECT COUNT(*) FROM transcription_history;")
        .unwrap();
    let hidden = h.history.hide_for_clearing(&request(ClearScope::All));
    assert!(hidden.is_err());
    reader.execute_batch("COMMIT").unwrap();
    assert_eq!(h.snapshot(), before);
    assert_eq!(h.recordings(), files);
    // Hidden, then the reader comes before it is finished.
    let batch = h
        .history
        .hide_for_clearing(&request(ClearScope::All))
        .unwrap()
        .unwrap();
    reader
        .execute_batch("BEGIN; SELECT COUNT(*) FROM history_clear_entries;")
        .unwrap();
    assert!(h.history.finish_clearing(batch.batch).is_err());
    reader.execute_batch("COMMIT").unwrap();
    drop(reader);
    assert!(h.ids().is_empty());
    // The next start finishes it.
    let finished = h.history.finish_every_clearing().unwrap();
    assert_eq!(
        finished,
        Finished {
            deleted: 2,
            left: 0
        }
    );
    assert_eq!(h.files_holding(&secret(4)), Vec::<PathBuf>::new());
    assert_eq!(h.files_holding(&secret(5)), Vec::<PathBuf>::new());
    let _ = (a, b);
}

/// Run by the test below in a process of its own: hides everything, then
/// ends the process hard, without finishing.
#[test]
#[ignore = "run by a_crash_in_the_ten_seconds_deletes_at_the_next_start"]
fn crash_helper_hides_and_dies() {
    let Some(dir) = std::env::var_os("DANYWHERE_CLEAR_CRASH_DIR") else {
        return;
    };
    let announced = Arc::new(RecordingSink::default());
    let history = HistoryManager::open(
        std::path::Path::new(&dir),
        announced,
        Arc::new(|| danywhere_core::settings::RecordingStorageLimit::Unlimited),
    )
    .unwrap();
    history
        .hide_for_clearing(&ClearRequest {
            scope: ClearScope::All,
            include_saved: true,
            recordings_only: false,
            counted_up_to: None,
        })
        .unwrap()
        .unwrap();
    std::process::abort();
}

#[test]
fn a_crash_in_the_ten_seconds_deletes_at_the_next_start() {
    let h = open();
    for n in 0..5 {
        h.entry(n, &secret(20 + n as usize), n == 2);
    }
    let dir = h.dir;
    drop(h.history);
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "history_clear::tests::crash_helper_hides_and_dies",
            "--exact",
            "--ignored",
            "--nocapture",
        ])
        .env("DANYWHERE_CLEAR_CRASH_DIR", dir.path())
        .status()
        .unwrap();
    assert!(!status.success(), "the helper was to end hard");
    let h = open_in(dir);
    // Hidden after the crash: they never come back.
    assert!(h.ids().is_empty());
    h.history.finish_every_clearing().unwrap();
    h.history.give_space_back().unwrap();
    for n in 0..5 {
        assert_eq!(
            h.files_holding(&secret(20 + n)),
            Vec::<PathBuf>::new(),
            "{n}"
        );
    }
    assert!(h.history.clearings_waiting().unwrap().is_empty());
}

struct FakeUptime(Mutex<Option<Duration>>);

impl Uptime for FakeUptime {
    fn since_boot(&self) -> Option<Duration> {
        *self.0.lock().unwrap()
    }
}

fn with_age_limit(h: &Open, keep: HistoryKeepFor) -> Arc<Mutex<HistoryKeepFor>> {
    let setting = Arc::new(Mutex::new(keep));
    let read = setting.clone();
    h.history.set_age_limit(AgeLimit {
        keep: Arc::new(move || *read.lock().unwrap()),
        uptime: Arc::new(FakeUptime(Mutex::new(Some(Duration::from_secs(1000))))),
        clock: AgeLimit::computer_clock(),
    });
    setting
}

/// The system's uptime and the computer's clock as a test sets them.
#[derive(Clone)]
struct Clocks {
    uptime: Arc<FakeUptime>,
    now: Arc<std::sync::atomic::AtomicI64>,
}

impl Clocks {
    /// Both clocks moved: the system has run `up` seconds, and the
    /// computer's clock says `now`.
    fn set(&self, up: i64, now: i64) {
        *self.uptime.0.lock().unwrap() = Some(Duration::from_secs(up as u64));
        self.now.store(now, std::sync::atomic::Ordering::SeqCst);
    }
}

fn with_clocks(h: &Open, keep: HistoryKeepFor, up: i64, now: i64) -> Clocks {
    let clocks = Clocks {
        uptime: Arc::new(FakeUptime(Mutex::new(None))),
        now: Arc::new(std::sync::atomic::AtomicI64::new(0)),
    };
    clocks.set(up, now);
    let read = clocks.now.clone();
    h.history.set_age_limit(AgeLimit {
        keep: Arc::new(move || keep),
        uptime: clocks.uptime.clone(),
        clock: Arc::new(move || read.load(std::sync::atomic::Ordering::SeqCst)),
    });
    clocks
}

/// An entry made while the computer's clock said `timestamp`; its id.
fn entry_at(h: &Open, timestamp: i64, text: &str) -> i64 {
    let conn = h.history.connection_for_a_test().unwrap();
    conn.execute(
        "INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text)
         VALUES (?1, ?2, 0, 't', ?3)",
        params![
            format!("handy-{timestamp}-{}.opus", rand_suffix()),
            timestamp,
            text
        ],
    )
    .unwrap();
    conn.last_insert_rowid()
}

/// The review's case through the database: the clock a year behind (an
/// empty CMOS battery, a virtual machine, a clock set by hand), a
/// dictation, then the clock set right. The entry's time is a year old by
/// the computer's clock; it stays with 7 and with 90 days, and goes once it
/// is old by History's own clock. (An entry from before the clock was
/// noted is judged by its time, as before:
/// `the_age_limit_deletes_old_entries_without_a_star`.)
#[test]
fn an_entry_made_while_the_clock_was_a_year_behind_stays_once_the_clock_is_right() {
    const YEAR: i64 = 365 * DAY;
    for keep in [HistoryKeepFor::Days7, HistoryKeepFor::Days90] {
        let h = open();
        let t0 = Utc::now().timestamp();
        let clocks = with_clocks(&h, keep, 1_000, t0);
        // The start: History notes its clock.
        assert_eq!(h.history.apply_age_limit().unwrap(), 0, "{keep:?}");
        // The clock a year behind; somebody dictates, the dictation's end
        // applies the limit.
        clocks.set(1_200, t0 - YEAR + 200);
        let made_behind = entry_at(&h, t0 - YEAR + 200, &secret(40));
        h.history.cleanup_old_entries().unwrap();
        assert_eq!(h.ids(), vec![made_behind], "{keep:?}");
        // Days later, still behind, another one.
        clocks.set(1_200 + 20 * DAY, t0 - YEAR + 20 * DAY);
        let later_behind = entry_at(&h, t0 - YEAR + 20 * DAY, "later, still behind");
        h.history.cleanup_old_entries().unwrap();
        // The clock set right; the next start and dictation.
        clocks.set(1_260 + 20 * DAY, t0 + 20 * DAY + 60);
        assert_eq!(
            h.history.count_beyond(keep).unwrap().entries,
            u32::from(keep == HistoryKeepFor::Days7),
            "{keep:?}"
        );
        let deleted = h.history.apply_age_limit().unwrap();
        h.history.cleanup_old_entries().unwrap();
        if keep == HistoryKeepFor::Days7 {
            // Twenty days old by History's clock: older than 7 days.
            assert_eq!(deleted, 1);
            assert_eq!(h.ids(), vec![later_behind]);
        } else {
            assert_eq!(deleted, 0, "{keep:?}: an entry twenty days old went");
            assert_eq!(h.ids(), vec![made_behind, later_behind]);
        }
        // Once both are old by History's clock, they go.
        let past = keep.seconds().unwrap() + 30 * DAY;
        clocks.set(1_260 + past, t0 + past);
        h.history.apply_age_limit().unwrap();
        assert!(h.ids().is_empty(), "{keep:?}");
        assert_eq!(h.files_holding(&secret(40)), Vec::<PathBuf>::new());
    }
}

/// An entry an older build made, or this build made between two notes, is
/// noted at the next note and judged by it; and the clock is noted with
/// the limit for ever, so a limit chosen later finds every entry noted.
#[test]
fn the_clock_is_noted_with_the_limit_for_ever_too() {
    const YEAR: i64 = 365 * DAY;
    let h = open();
    let t0 = Utc::now().timestamp();
    let clocks = with_clocks(&h, HistoryKeepFor::Forever, 1_000, t0);
    h.history.apply_age_limit().unwrap();
    clocks.set(1_100, t0 - YEAR);
    let behind = entry_at(&h, t0 - YEAR, "made while behind");
    h.history.cleanup_old_entries().unwrap();
    clocks.set(1_200, t0 + 100);
    assert_eq!(
        h.history
            .count_beyond(HistoryKeepFor::Days7)
            .unwrap()
            .entries,
        0
    );
    assert_eq!(
        h.history
            .count_beyond(HistoryKeepFor::Days90)
            .unwrap()
            .entries,
        0
    );
    assert_eq!(h.ids(), vec![behind]);
}

#[test]
fn the_age_limit_deletes_old_entries_without_a_star() {
    let h = open();
    let two_years = h.entry(2 * 365 * DAY, &secret(30), false);
    let two_years_starred = h.entry(2 * 365 * DAY - 10, "starred", true);
    let month = h.entry(30 * DAY, "a month", false);
    let today = h.entry(10, "today", false);
    let setting = with_age_limit(&h, HistoryKeepFor::Forever);
    assert_eq!(h.history.apply_age_limit().unwrap(), 0);
    assert_eq!(h.ids().len(), 4);
    *setting.lock().unwrap() = HistoryKeepFor::Days90;
    assert_eq!(h.history.apply_age_limit().unwrap(), 1);
    assert_eq!(h.ids(), vec![two_years_starred, month, today]);
    assert_eq!(h.files_holding(&secret(30)), Vec::<PathBuf>::new());
    *setting.lock().unwrap() = HistoryKeepFor::Days7;
    // A dictation applies it too.
    h.history.cleanup_old_entries().unwrap();
    assert_eq!(h.ids(), vec![two_years_starred, today]);
    let _ = (two_years, month);
}

#[test]
fn without_an_age_limit_set_nothing_goes_by_age() {
    let h = open();
    h.entry(3 * 365 * DAY, "old", false);
    assert_eq!(h.history.apply_age_limit().unwrap(), 0);
    h.history.cleanup_old_entries().unwrap();
    assert_eq!(h.ids().len(), 1);
}

#[test]
fn a_playback_copy_of_another_recording_with_the_same_beginning_stays() {
    let dir = tempfile::tempdir().unwrap();
    for name in [
        "handy-176-123.wav",
        "handy-176-2-456.wav",
        "handy-176-x.wav",
        "handy-1760-1.wav",
    ] {
        fs::write(dir.path().join(name), "x").unwrap();
    }
    assert!(remove_playback_copies(dir.path(), "handy-176.opus"));
    let mut left: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .map(|f| f.file_name().to_string_lossy().to_string())
        .collect();
    left.sort();
    assert_eq!(
        left,
        vec!["handy-176-2-456.wav", "handy-176-x.wav", "handy-1760-1.wav"]
    );
}

/// Comes back once `reached` says so, however long a busy machine takes;
/// after a minute it never will.
pub(super) fn wait_until(what: &str, reached: impl Fn() -> bool) {
    let started = std::time::Instant::now();
    while !reached() {
        assert!(started.elapsed() < Duration::from_secs(60), "never: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Fills `history` with `count` entries without files, in one transaction.
pub(super) fn entries_without_files(history: &HistoryManager, count: i64) {
    let mut conn = history.connection_for_a_test().unwrap();
    let tx = conn.transaction().unwrap();
    let now = Utc::now().timestamp();
    for n in 0..count {
        tx.execute(
            "INSERT INTO transcription_history
                (file_name, timestamp, saved, title, transcription_text, post_processed_text, versions)
             VALUES (?1, ?2, 0, 't', ?3, ?4, ?5)",
            params![
                format!("handy-{n}.opus"),
                now - n * 60,
                format!("A dictation of a few sentences, number {n}, long enough to fill some pages."),
                format!("A dictation of a few sentences, number {n}, improved."),
                serde_json::json!([{ "text": format!("text {n}"), "steps": [{ "by": "transcription" }] }]).to_string()
            ],
        )
        .unwrap();
    }
    tx.commit().unwrap();
}

/// Measures clearing 20,000 entries while a dictation saves its entry at
/// the same moment. Hiding is one transaction, so that the list and the
/// search never show a clearing half done: a save that meets it waits for
/// all of it, however long that is (`write_turn`; `held_tests` hold it for
/// longer than SQLite waits), and goes in before the clearing's next step
/// ([`a_save_that_waits_goes_before_the_clearing_s_next_step`] holds that by
/// itself). The
/// bound is twice the hiding's own time and a quarter of a second, rather
/// than a fixed time, since a loaded machine stretches both alike (`clearing_twenty_thousand_entries_holds_a_dictation_up_briefly`
/// failed on a Mac at a load of 16 with a fixed second: hidden after
/// 1.17 s, the save after 1.21 s). The entries are counted before anything
/// is saved, as the question before a clearing does: one saved before the
/// count belongs to what goes (`held_tests::orders` has every order).
#[test]
fn clearing_twenty_thousand_entries_holds_a_dictation_up_briefly() {
    let h = open();
    entries_without_files(&h.history, 20_000);
    let history = h.history.clone();
    let counted = history.count_to_clear(&request(ClearScope::All)).unwrap();
    let clearing = {
        let history = history.clone();
        std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let batch = history
                .hide_for_clearing(&ClearRequest {
                    counted_up_to: counted.newest,
                    ..request(ClearScope::All)
                })
                .unwrap()
                .unwrap();
            let hidden = started.elapsed();
            history.finish_clearing(batch.batch).unwrap();
            let finished = started.elapsed();
            let vacuum = history.give_space_back().unwrap();
            (hidden, finished, vacuum)
        })
    };
    // Over already where this thread got no time meanwhile.
    wait_until("the hiding begins", || {
        history.write_turn.step_runs() || clearing.is_finished()
    });
    let saved = std::time::Instant::now();
    let entry = history
        .save_entry(
            "handy-new.opus".into(),
            "the dictation of now".into(),
            false,
            None,
            danywhere_core::history_entry::TranscribedWith {
                language: None,
                model: None,
                server: None,
            },
        )
        .unwrap();
    let save_took = saved.elapsed();
    let (hidden, finished, vacuum) = clearing.join().unwrap();
    eprintln!(
        "20,000 entries: hidden after {hidden:?}, deleted after {finished:?}, VACUUM {vacuum:?}; \
         a dictation's entry saved meanwhile in {save_took:?}"
    );
    assert!(
        save_took < hidden * 2 + Duration::from_millis(250),
        "a dictation's save waited {save_took:?}, the hiding took {hidden:?}"
    );
    let conn = history.get_connection().unwrap();
    assert!(HistoryManager::entry_with_conn(&conn, entry.id).is_ok());
}

/// A dictation that saves its entry while a clearing deletes in steps gets
/// the next turn: the clearing doesn't begin another step while the save
/// waits, however short its wait still is. SQLite's busy handler looks again
/// only every 100 ms after a while, and the clearing's next step follows its
/// commit at once, so a save met the moment between two steps only by
/// chance: where a step's commit takes longer than the files deleted
/// between two steps (a Mac, whose commits flush), it waited for nearly the
/// whole clearing. Counted in steps, not in time, so a loaded machine
/// changes nothing. The save waits first for a write of another program, which lets go of the
/// database once the clearing waits for its turn behind the save.
#[test]
fn a_save_that_waits_goes_before_the_clearing_s_next_step() {
    let h = open();
    entries_without_files(&h.history, 2_000);
    let batch = h
        .history
        .hide_for_clearing(&request(ClearScope::All))
        .unwrap()
        .unwrap();
    // What the clearing has left when the save's row goes in.
    let mut other = h.history.connection_for_a_test().unwrap();
    other
        .execute_batch(
            "CREATE TABLE left_at_save (n INTEGER);
             CREATE TRIGGER left_at_save AFTER INSERT ON transcription_history BEGIN
                 INSERT INTO left_at_save SELECT COUNT(*) FROM history_clear_entries;
             END;",
        )
        .unwrap();
    let held = other
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let history = h.history.clone();
    let saving = {
        let history = history.clone();
        std::thread::spawn(move || {
            history
                .save_entry(
                    "handy-new.opus".into(),
                    "the dictation of now".into(),
                    false,
                    None,
                    danywhere_core::history_entry::TranscribedWith {
                        language: None,
                        model: None,
                        server: None,
                    },
                )
                .unwrap()
        })
    };
    wait_until("the save has its turn", || history.write_turn.write_noted());
    let clearing = {
        let history = history.clone();
        std::thread::spawn(move || history.finish_clearing(batch.batch).unwrap())
    };
    wait_until("the clearing comes to its first step", || {
        history.write_turn.step_waits() || history.write_turn.step_runs()
    });
    assert!(
        !history.write_turn.step_runs(),
        "the clearing began a step beside a save that waits"
    );
    held.commit().unwrap();
    saving.join().unwrap();
    let finished = clearing.join().unwrap();
    assert_eq!(finished.deleted, 2_000);
    let left: i64 = other
        .query_row("SELECT n FROM left_at_save", [], |row| row.get(0))
        .unwrap();
    assert!(
        left == 2_000,
        "{} entries were deleted before the waiting save went in",
        2_000 - left
    );
}

fn pollster_block<F: std::future::Future>(future: F) -> F::Output {
    danywhere_core::runtime::block_on(future)
}

mod version_tests;

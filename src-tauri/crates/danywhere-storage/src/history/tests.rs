use super::*;
use rusqlite::{params, Connection};

fn setup_conn() -> Connection {
    let conn = Connection::open_in_memory().expect("open in-memory db");
    conn.execute_batch(
        "CREATE TABLE transcription_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                file_name TEXT NOT NULL,
                timestamp INTEGER NOT NULL,
                saved BOOLEAN NOT NULL DEFAULT 0,
                title TEXT NOT NULL,
                transcription_text TEXT NOT NULL,
                post_processed_text TEXT,
                post_process_prompt TEXT,
                post_process_requested BOOLEAN NOT NULL DEFAULT 0,
                source_name TEXT,
                language TEXT,
                language_source TEXT,
                recording_removed TEXT,
                transcription_correction TEXT,
                post_processed_correction TEXT,
                post_processed_from_correction TEXT,
                window_app_id TEXT,
                window_app_name TEXT,
                window_title TEXT,
                context_entry_ids TEXT,
                sent_as_context TEXT,
                word_replacements TEXT,
                versions TEXT,
                transcription_model TEXT,
                spoken_instruction TEXT,
                spoken_instruction_file TEXT,
                selected_text TEXT,
                selected_text_sent TEXT,
                dictation_profile TEXT,
                dictation_end TEXT,
                post_process_failure TEXT,
                delivered TEXT,
                context_outcome TEXT, failed_requests TEXT, sent_as_context_maybe TEXT,
                server_needed TEXT, own_post_process_requested TEXT, recording_servers TEXT,
                failed_step TEXT, not_transcribed TEXT
            );",
    )
    .expect("create transcription_history table");
    conn
}

fn insert_entry(conn: &Connection, timestamp: i64, text: &str, post_processed: Option<&str>) {
    conn.execute(
        "INSERT INTO transcription_history (
                file_name,
                timestamp,
                saved,
                title,
                transcription_text,
                post_processed_text,
                post_process_prompt,
                post_process_requested
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            format!("handy-{}.wav", timestamp),
            timestamp,
            false,
            format!("Recording {}", timestamp),
            text,
            post_processed,
            Option::<String>::None,
            false,
        ],
    )
    .expect("insert history entry");
}

fn user_version(conn: &Connection) -> i32 {
    conn.pragma_query_value(None, "user_version", |row| row.get(0))
        .expect("read user_version")
}

#[test]
fn migrating_adds_columns_without_raising_the_version() {
    let mut conn = Connection::open_in_memory().expect("open in-memory db");
    HistoryManager::apply_migrations(&mut conn).expect("migrate");
    for column in ADDED_COLUMNS {
        assert!(HistoryManager::has_column(&conn, column).expect("read table info"));
    }
    assert_eq!(user_version(&conn), MIGRATIONS.len() as i32);

    // Opening it again changes nothing.
    HistoryManager::apply_migrations(&mut conn).expect("migrate again");
    assert_eq!(user_version(&conn), MIGRATIONS.len() as i32);
}

/// How many transactions `apply_migrations` commits on `conn`.
fn commits_bringing_up_to_date(conn: &mut Connection) -> usize {
    let commits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = commits.clone();
    conn.commit_hook(Some(move || {
        counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        false
    }))
    .expect("a commit hook");
    HistoryManager::apply_migrations(conn).expect("migrate");
    conn.commit_hook(None::<fn() -> bool>)
        .expect("no commit hook");
    commits.load(std::sync::atomic::Ordering::SeqCst)
}

/// DanyWhere: each transaction writes its journal and waits for the disk
/// (on Windows `FlushFileBuffers`, many milliseconds), so a new database,
/// as every test's History, or one from before many added columns gets
/// its schema in three at most: the migrations, what lies beside them, and
/// the indexes, whose failure may not undo the rest.
#[test]
fn bringing_a_database_up_to_date_commits_at_most_three_times() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut new = Connection::open(dir.path().join("new.db")).expect("a new database");
    let commits = commits_bringing_up_to_date(&mut new);
    assert!(commits <= 3, "a new database: {commits} commits");
    for column in ADDED_COLUMNS {
        assert!(HistoryManager::has_column(&new, column).expect("read table info"));
    }

    // One from before every column added outside the migrations.
    let mut before = Connection::open(dir.path().join("before.db")).expect("an old database");
    Migrations::new(MIGRATIONS.to_vec())
        .to_latest(&mut before)
        .expect("the migrations alone");
    let commits = commits_bringing_up_to_date(&mut before);
    assert!(commits <= 3, "a database from before: {commits} commits");
    for column in ADDED_COLUMNS {
        assert!(HistoryManager::has_column(&before, column).expect("read table info"));
    }

    // Up to date, nothing is written.
    assert_eq!(commits_bringing_up_to_date(&mut new), 0);
}

#[test]
fn a_database_from_a_newer_handy_still_opens() {
    let mut conn = Connection::open_in_memory().expect("open in-memory db");
    HistoryManager::apply_migrations(&mut conn).expect("migrate");
    conn.execute(
        "ALTER TABLE transcription_history ADD COLUMN from_the_future TEXT",
        [],
    )
    .expect("add newer column");
    conn.pragma_update(None, "user_version", MIGRATIONS.len() as i32 + 3)
        .expect("set newer version");

    HistoryManager::apply_migrations(&mut conn).expect("open newer database");
    insert_entry(&conn, 100, "still works", None);
    let entry = HistoryManager::get_latest_entry_with_conn(&conn)
        .expect("fetch latest entry")
        .expect("entry exists");
    assert_eq!(entry.transcription_text, "still works");
}

#[test]
fn reads_the_language_and_ignores_an_unknown_source() {
    let conn = setup_conn();
    let latest = |source: &str| {
        conn.execute(
                "INSERT INTO transcription_history (file_name, timestamp, title, transcription_text, language, language_source)
                 VALUES ('a.wav', (SELECT COUNT(*) FROM transcription_history), 'a', 'hallo', 'de', ?1)",
                [source],
            )
            .expect("insert entry");
        HistoryManager::get_latest_entry_with_conn(&conn)
            .unwrap()
            .unwrap()
    };
    let entry = latest("detected");
    assert_eq!(entry.language.as_deref(), Some("de"));
    assert_eq!(entry.language_source, Some(LanguageSource::Detected));
    assert_eq!(latest("from_the_future").language_source, None);
}

#[test]
fn get_latest_entry_returns_none_when_empty() {
    let conn = setup_conn();
    let entry = HistoryManager::get_latest_entry_with_conn(&conn).expect("fetch latest entry");
    assert!(entry.is_none());
}

#[test]
fn get_latest_entry_returns_newest_entry() {
    let conn = setup_conn();
    insert_entry(&conn, 100, "first", None);
    insert_entry(&conn, 200, "second", Some("processed"));

    let entry = HistoryManager::get_latest_entry_with_conn(&conn)
        .expect("fetch latest entry")
        .expect("entry exists");

    assert_eq!(entry.timestamp, 200);
    assert_eq!(entry.transcription_text, "second");
    assert_eq!(entry.post_processed_text.as_deref(), Some("processed"));
}

#[test]
fn get_latest_completed_entry_skips_empty_entries() {
    let conn = setup_conn();
    insert_entry(&conn, 100, "completed", None);
    insert_entry(&conn, 200, "", None);

    let entry = HistoryManager::get_latest_completed_entry_with_conn(&conn)
        .expect("fetch latest completed entry")
        .expect("completed entry exists");

    assert_eq!(entry.timestamp, 100);
    assert_eq!(entry.transcription_text, "completed");
}

#[test]
fn get_latest_completed_entry_skips_files() {
    let conn = setup_conn();
    insert_entry(&conn, 100, "dictated", None);
    conn.execute(
            "INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text, source_name)
             VALUES ('handy-file-1.wav', 200, 1, 'file', 'from a file', 'talk.mp3')",
            [],
        )
        .expect("insert file entry");

    let entry = HistoryManager::get_latest_completed_entry_with_conn(&conn)
        .expect("fetch latest completed entry")
        .expect("completed entry exists");

    assert_eq!(entry.transcription_text, "dictated");
}

// ---- Storage limit -------------------------------------------------

fn rec(id: i64, bytes: u64, timestamp: i64) -> StoredRecording {
    StoredRecording {
        id,
        bytes,
        saved: false,
        is_file: false,
        timestamp,
    }
}

#[test]
fn unlimited_storage_removes_nothing() {
    let recordings = [rec(1, 900, 1), rec(2, 900, 2)];
    assert!(recordings_to_remove(&recordings, None).is_empty());
}

#[test]
fn recordings_within_the_limit_stay() {
    let recordings = [rec(1, 100, 1), rec(2, 150, 2)];
    assert!(recordings_to_remove(&recordings, Some(250)).is_empty());
    assert!(recordings_to_remove(&recordings, Some(1_000)).is_empty());
}

#[test]
fn the_oldest_recordings_go_first_until_the_rest_fits() {
    let recordings = [
        rec(1, 100, 10),
        rec(2, 100, 30),
        rec(3, 100, 20),
        rec(4, 100, 40),
    ];
    assert_eq!(recordings_to_remove(&recordings, Some(250)), vec![1, 3]);
    assert_eq!(recordings_to_remove(&recordings, Some(300)), vec![1]);
}

#[test]
fn recordings_of_the_same_time_go_in_the_order_they_were_made() {
    let recordings = [rec(7, 100, 5), rec(3, 100, 5), rec(9, 100, 6)];
    assert_eq!(recordings_to_remove(&recordings, Some(150)), vec![3, 7]);
}

#[test]
fn starred_recordings_are_never_removed_but_count() {
    let starred = StoredRecording {
        saved: true,
        ..rec(1, 300, 1)
    };
    let recordings = [starred, rec(2, 100, 2), rec(3, 100, 3)];
    assert_eq!(recordings_to_remove(&recordings, Some(450)), vec![2]);
}

#[test]
fn transcribed_files_are_never_removed_but_count() {
    let file = StoredRecording {
        is_file: true,
        ..rec(1, 300, 1)
    };
    let recordings = [file, rec(2, 100, 2), rec(3, 100, 3)];
    assert_eq!(recordings_to_remove(&recordings, Some(450)), vec![2]);
}

#[test]
fn when_protected_recordings_alone_exceed_the_limit_only_the_newest_stays() {
    let starred = StoredRecording {
        saved: true,
        ..rec(1, 600, 1)
    };
    let file = StoredRecording {
        is_file: true,
        ..rec(2, 100, 2)
    };
    let recordings = [rec(4, 50, 4), starred, file, rec(3, 50, 3), rec(5, 50, 5)];
    assert_eq!(recordings_to_remove(&recordings, Some(500)), vec![3, 4]);
}

#[test]
fn the_newest_recording_stays_even_when_it_alone_exceeds_the_limit() {
    let recordings = [rec(1, 100, 1), rec(2, 900, 2)];
    assert_eq!(recordings_to_remove(&recordings, Some(500)), vec![1]);
    assert!(recordings_to_remove(&[rec(3, 900, 3)], Some(500)).is_empty());
}

#[test]
fn the_newest_recording_stays_when_a_newer_one_is_starred() {
    let starred = StoredRecording {
        saved: true,
        ..rec(3, 600, 3)
    };
    let recordings = [rec(1, 50, 1), rec(2, 50, 2), starred];
    assert_eq!(recordings_to_remove(&recordings, Some(500)), vec![1]);
}

#[test]
fn usage_counts_all_recordings_and_the_protected_ones() {
    let starred = StoredRecording {
        saved: true,
        ..rec(1, 300, 1)
    };
    let file = StoredRecording {
        is_file: true,
        ..rec(2, 200, 2)
    };
    let usage = storage_usage(&[starred, file, rec(3, 50, 3)]);
    assert_eq!(
        usage,
        RecordingStorageUsage {
            total_bytes: 550,
            protected_bytes: 500,
        }
    );
    assert_eq!(storage_usage(&[]), RecordingStorageUsage::default());
}

// ---- Recordings on disk ----------------------------------------------

/// Insert an entry whose recording is `file_name`; returns its id.
fn insert_recording(
    conn: &Connection,
    timestamp: i64,
    file_name: &str,
    saved: bool,
    source_name: Option<&str>,
) -> i64 {
    conn.execute(
            "INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text, source_name)
             VALUES (?1, ?2, ?3, 'title', ?4, ?5)",
            params![file_name, timestamp, saved, format!("text {timestamp}"), source_name],
        )
        .expect("insert recording entry");
    conn.last_insert_rowid()
}

fn entry_by_id(conn: &Connection, id: i64) -> Option<HistoryEntry> {
    conn.query_row(
        &format!("SELECT {ENTRY_COLUMNS} FROM transcription_history WHERE id = ?1"),
        params![id],
        HistoryManager::map_history_entry,
    )
    .optional()
    .expect("read entry")
}

fn tone(n: usize) -> Vec<f32> {
    (0..n).map(|i| 0.4 * (i as f32 * 0.05).sin()).collect()
}

#[test]
fn finds_the_recordings_that_are_still_there() {
    let conn = setup_conn();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.opus"), vec![0u8; 1_000]).unwrap();
    std::fs::write(dir.path().join("b.opus"), vec![0u8; 2_000]).unwrap();
    std::fs::write(dir.path().join("f.opus"), vec![0u8; 3_000]).unwrap();
    let a = insert_recording(&conn, 1, "a.opus", false, None);
    let b = insert_recording(&conn, 2, "b.opus", true, None);
    let f = insert_recording(&conn, 3, "f.opus", false, Some("talk.mp3"));
    let removed = insert_recording(&conn, 4, "gone.opus", false, None);
    conn.execute(
        "UPDATE transcription_history SET recording_removed = '5' WHERE id = ?1",
        params![removed],
    )
    .unwrap();
    insert_recording(&conn, 5, "missing.opus", false, None);

    let mut found =
        HistoryManager::stored_recordings_with_conn(&conn, dir.path()).expect("list recordings");
    found.sort_by_key(|r| r.id);
    assert_eq!(
        found,
        vec![
            StoredRecording {
                id: a,
                bytes: 1_000,
                saved: false,
                is_file: false,
                timestamp: 1
            },
            StoredRecording {
                id: b,
                bytes: 2_000,
                saved: true,
                is_file: false,
                timestamp: 2
            },
            StoredRecording {
                id: f,
                bytes: 3_000,
                saved: false,
                is_file: true,
                timestamp: 3
            },
        ]
    );
}

#[test]
fn removing_a_recording_keeps_the_entry_and_its_text() {
    let conn = setup_conn();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.opus"), b"audio").unwrap();
    std::fs::write(dir.path().join("b.opus"), b"audio").unwrap();
    let a = insert_recording(&conn, 1, "a.opus", false, None);
    let b = insert_recording(&conn, 2, "b.opus", false, None);

    HistoryManager::remove_recordings_with_conn(&conn, dir.path(), &[a], 99)
        .expect("remove recording");

    assert!(!dir.path().join("a.opus").exists(), "file deleted");
    let entry = entry_by_id(&conn, a).expect("entry kept");
    assert_eq!(entry.transcription_text, "text 1");
    assert!(entry.recording_removed);
    let other = entry_by_id(&conn, b).expect("other entry kept");
    assert!(!other.recording_removed);
    assert!(dir.path().join("b.opus").exists());
}

fn convert_wavs(conn: &Connection, recordings_dir: &Path) -> Result<Vec<i64>> {
    HistoryManager::convert_wav_recordings_with(conn, recordings_dir, |id, wav, opus| {
        HistoryManager::point_at_converted(conn, id, wav, opus)
    })
}

#[test]
fn converts_wav_recordings_to_opus() {
    let conn = setup_conn();
    let dir = tempfile::tempdir().unwrap();
    crate::recording::save_wav_file(dir.path().join("handy-1.wav"), &tone(16_000)).unwrap();
    let id = insert_recording(&conn, 1, "handy-1.wav", false, None);

    let converted = convert_wavs(&conn, dir.path()).expect("convert recordings");

    assert_eq!(converted, vec![id]);
    let entry = entry_by_id(&conn, id).unwrap();
    assert_eq!(entry.file_name, "handy-1.opus");
    assert!(!dir.path().join("handy-1.wav").exists(), "WAV deleted");
    let samples = crate::recording::read_opus_samples(dir.path().join("handy-1.opus"))
        .expect("read converted recording");
    assert_eq!(samples.len(), 16_000);
    let leftovers: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(leftovers, vec!["handy-1.opus".to_string()]);
}

/// A clearing of recordings only while one of them is converted: once its
/// time is over nothing of it is left, and "Undo" brings back the WAV.
#[test]
fn a_wav_converted_while_its_recording_is_cleared_leaves_no_file() {
    for taken_back in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let history = HistoryManager::open_without_flushes(
            dir.path(),
            Arc::new(danywhere_core::events::testing::RecordingSink::default()),
            Arc::new(|| RecordingStorageLimit::Unlimited),
        )
        .unwrap();
        let recordings = history.recordings_dir().to_path_buf();
        let conn = history.get_connection().unwrap();
        crate::recording::save_wav_file(recordings.join("handy-1.wav"), &tone(16_000)).unwrap();
        let insert =
            |conn: &mut Connection| Ok(insert_recording(conn, 1, "handy-1.wav", false, None));
        let id = history.write(insert).unwrap();
        let request = danywhere_core::history_clear::ClearRequest {
            scope: danywhere_core::history_clear::ClearScope::All,
            include_saved: true,
            recordings_only: true,
            counted_up_to: None,
        };

        let point_at = |id, wav: &str, opus: &str| {
            let batch = history.hide_for_clearing(&request)?.unwrap().batch;
            if !taken_back {
                history.finish_clearing(batch)?;
            }
            let pointed =
                history.write(|conn| HistoryManager::point_at_converted(conn, id, wav, opus));
            history.undo_clearing(batch)?;
            pointed
        };
        HistoryManager::convert_wav_recordings_with(&conn, &recordings, point_at).unwrap();

        let entry = entry_by_id(&conn, id).unwrap();
        assert_eq!(entry.recording_removed, !taken_back);
        let there: Vec<_> = std::fs::read_dir(&recordings)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        let named: Vec<_> = taken_back.then_some(entry.file_name).into_iter().collect();
        assert_eq!(there, named, "taken back: {taken_back}");
    }
}

#[test]
fn a_wav_that_cannot_be_read_stays_as_it_is() {
    let conn = setup_conn();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("broken.wav"), b"not a wav at all").unwrap();
    let id = insert_recording(&conn, 1, "broken.wav", false, None);

    let converted = convert_wavs(&conn, dir.path()).expect("conversion runs");

    assert!(converted.is_empty());
    assert_eq!(entry_by_id(&conn, id).unwrap().file_name, "broken.wav");
    let files: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files, vec!["broken.wav".to_string()]);
}

#[test]
fn conversion_leaves_opus_missing_and_removed_recordings_alone() {
    let conn = setup_conn();
    let dir = tempfile::tempdir().unwrap();
    crate::recording::save_opus_file(dir.path().join("new.opus"), &tone(800)).unwrap();
    crate::recording::save_wav_file(dir.path().join("old.wav"), &tone(800)).unwrap();
    insert_recording(&conn, 1, "new.opus", false, None);
    insert_recording(&conn, 2, "missing.wav", false, None);
    let removed = insert_recording(&conn, 3, "old.wav", false, None);
    conn.execute(
        "UPDATE transcription_history SET recording_removed = '5' WHERE id = ?1",
        params![removed],
    )
    .unwrap();

    let converted = convert_wavs(&conn, dir.path()).expect("conversion runs");

    assert!(converted.is_empty());
    assert_eq!(entry_by_id(&conn, removed).unwrap().file_name, "old.wav");
}

#[test]
fn reads_the_samples_of_opus_and_wav_recordings() {
    let conn = setup_conn();
    let dir = tempfile::tempdir().unwrap();
    crate::recording::save_opus_file(dir.path().join("a.opus"), &tone(5_000)).unwrap();
    crate::recording::save_wav_file(dir.path().join("b.wav"), &tone(3_000)).unwrap();
    let a = insert_recording(&conn, 1, "a.opus", false, None);
    let b = insert_recording(&conn, 2, "b.wav", false, None);

    let samples = |id| {
        HistoryManager::recording_samples_in(&entry_by_id(&conn, id).unwrap(), dir.path())
            .expect("read samples")
            .len()
    };
    assert_eq!(samples(a), 5_000);
    assert_eq!(samples(b), 3_000);
}

#[test]
fn a_removed_recording_has_no_samples() {
    let conn = setup_conn();
    let dir = tempfile::tempdir().unwrap();
    crate::recording::save_wav_file(dir.path().join("a.wav"), &tone(3_000)).unwrap();
    let id = insert_recording(&conn, 1, "a.wav", false, None);
    conn.execute(
        "UPDATE transcription_history SET recording_removed = '5' WHERE id = ?1",
        params![id],
    )
    .unwrap();

    let entry = entry_by_id(&conn, id).unwrap();
    assert!(HistoryManager::recording_samples_in(&entry, dir.path()).is_err());
}

// Transcribing an entry again from History.

fn post_process_requested(conn: &Connection, id: i64) -> bool {
    entry_by_id(conn, id)
        .expect("entry exists")
        .post_process_requested
}

#[test]
fn transcribing_again_with_post_processing_marks_the_entry() {
    let conn = setup_conn();
    insert_entry(&conn, 100, "raw words", None);

    HistoryManager::update_transcription_with_conn(
        &conn,
        1,
        "new words".into(),
        Some("New words.".into()),
        None,
        TranscribedWith::default(),
        true,
    )
    .expect("update transcription");

    let entry = entry_by_id(&conn, 1).unwrap();
    assert_eq!(entry.transcription_text, "new words");
    assert_eq!(entry.post_processed_text.as_deref(), Some("New words."));
    assert!(entry.post_process_requested);
}

#[test]
fn transcribing_again_as_dictated_keeps_how_it_was_dictated() {
    let conn = setup_conn();
    insert_entry(&conn, 100, "plain", None);
    insert_entry(&conn, 200, "with post-processing", Some("Processed."));
    conn.execute(
        "UPDATE transcription_history SET post_process_requested = 1 WHERE id = 2",
        [],
    )
    .unwrap();

    HistoryManager::update_transcription_with_conn(
        &conn,
        1,
        "a".into(),
        None,
        None,
        TranscribedWith::default(),
        false,
    )
    .expect("update plain entry");
    HistoryManager::update_transcription_with_conn(
        &conn,
        2,
        "b".into(),
        Some("B.".into()),
        None,
        TranscribedWith::default(),
        true,
    )
    .expect("update post-processed entry");

    assert!(!post_process_requested(&conn, 1));
    assert!(post_process_requested(&conn, 2));
}

// DanyWhere: which speech model made an entry's transcription.

fn entry_made_by(model: Option<&str>) -> HistoryEntry {
    HistoryEntry {
        text_parts: Vec::new(),
        id: 0,
        file_name: "handy-7.opus".to_string(),
        timestamp: 7,
        saved: false,
        title: "Recording 7".to_string(),
        transcription_text: "seven words".to_string(),
        post_processed_text: None,
        post_process_prompt: None,
        post_process_requested: false,
        own_post_process_requested: None,
        source_name: None,
        language: None,
        language_source: None,
        transcription_model: model.map(str::to_string),
        recording_removed: false,
        recording_not_saved: false,
        versions: danywhere_core::history_versions::versions_of_new_entry(
            "seven words",
            None,
            Some(7_000),
            model,
        ),
        window_context: Default::default(),
        spoken_instruction: None,
        spoken_instruction_file: None,
        selection: None,
        dictation: None,
        recording_servers: Vec::new(),
        recording_servers_unreadable: false,
    }
}

#[test]
fn migrating_adds_the_transcription_model_column() {
    let mut conn = Connection::open_in_memory().expect("open in-memory db");
    HistoryManager::apply_migrations(&mut conn).expect("migrate");
    assert!(HistoryManager::has_column(&conn, "transcription_model").expect("read table info"));
}

#[test]
fn a_new_entry_keeps_the_model_that_transcribed_it() {
    let conn = setup_conn();
    let id = HistoryManager::insert_with_conn(&conn, &entry_made_by(Some("canary-1b-v2")))
        .expect("insert entry");

    let entry = entry_by_id(&conn, id).unwrap();
    assert_eq!(entry.transcription_model.as_deref(), Some("canary-1b-v2"));
    // Its transcription, the entry's only version, knows it too.
    assert_eq!(
        entry.versions[0].steps[0].model.as_deref(),
        Some("canary-1b-v2")
    );
}

/// The column `versions` of entry `id` as stored.
fn versions_column(conn: &Connection, id: i64) -> Option<String> {
    conn.query_row(
        "SELECT versions FROM transcription_history WHERE id = ?1",
        params![id],
        |row| row.get(0),
    )
    .expect("read versions")
}

#[test]
fn a_new_entry_stores_its_stack_only_where_its_columns_lack_something() {
    let conn = setup_conn();
    // As before: derived from the other columns when it is read.
    let id = HistoryManager::insert_with_conn(&conn, &entry_made_by(Some("canary-1b-v2")))
        .expect("insert entry");
    assert_eq!(versions_column(&conn, id), None);

    // Its post-processing's prompt has a name those columns don't hold.
    let mut named = entry_made_by(None);
    named.post_processed_text = Some("Seven words.".to_string());
    named.versions = danywhere_core::history_versions::versions_of_new_entry(
        "seven words",
        Some("Seven words."),
        Some(7_000),
        None,
    );
    danywhere_core::history_versions::name_the_prompt(&mut named.versions, Some("E-Mail"));
    let id = HistoryManager::insert_with_conn(&conn, &named).expect("insert entry");
    assert!(versions_column(&conn, id).is_some());
    let read = entry_by_id(&conn, id).unwrap();
    assert_eq!(read.versions, named.versions);
    assert_eq!(
        read.versions[1].steps[0].prompt_name.as_deref(),
        Some("E-Mail")
    );
}

#[test]
fn an_entry_from_before_has_no_model() {
    let conn = setup_conn();
    insert_entry(&conn, 100, "old words", Some("Old words."));

    let entry = entry_by_id(&conn, 1).unwrap();
    assert_eq!(entry.transcription_model, None);
    assert!(entry.versions.iter().all(|v| v.steps[0].model.is_none()));
}

#[test]
fn transcribing_again_records_the_new_model() {
    let conn = setup_conn();
    HistoryManager::insert_with_conn(&conn, &entry_made_by(Some("canary-1b-v2")))
        .expect("insert entry");

    HistoryManager::update_transcription_with_conn(
        &conn,
        1,
        "new words".into(),
        Some("New words.".into()),
        None,
        TranscribedWith {
            language: None,
            model: Some("turbo".into()),
            server: None,
        },
        true,
    )
    .expect("update transcription");

    let entry = entry_by_id(&conn, 1).unwrap();
    assert_eq!(entry.transcription_model.as_deref(), Some("turbo"));
    assert_eq!(entry.versions[0].steps[0].model.as_deref(), Some("turbo"));
    // Post-processing is no speech model's.
    assert_eq!(entry.versions[1].steps[0].model, None);
}

// ---- History without the app (DanyWhere) -----------------------------

use danywhere_core::events::testing::RecordingSink;
use std::sync::Mutex;

/// History opened in a folder of its own, with what it announced and a
/// storage limit the test can change.
struct OpenHistory {
    dir: tempfile::TempDir,
    history: HistoryManager,
    announced: Arc<RecordingSink>,
    limit: Arc<Mutex<RecordingStorageLimit>>,
}

fn open_history(limit: RecordingStorageLimit) -> OpenHistory {
    let dir = tempfile::tempdir().expect("temp dir");
    let announced = Arc::new(RecordingSink::default());
    let limit = Arc::new(Mutex::new(limit));
    let history = HistoryManager::open(dir.path(), announced.clone(), {
        let limit = Arc::clone(&limit);
        Arc::new(move || *limit.lock().unwrap())
    })
    .expect("open history");
    OpenHistory {
        dir,
        history,
        announced,
        limit,
    }
}

/// What a change is about: its action and the entry's id.
fn about(change: &HistoryChange) -> (&'static str, i64) {
    match change {
        HistoryChange::Added { entry } => ("added", entry.id),
        HistoryChange::Updated { entry } => ("updated", entry.id),
        HistoryChange::Deleted { id } => ("deleted", *id),
        HistoryChange::Toggled { id, .. } => ("toggled", *id),
    }
}

impl OpenHistory {
    /// What it announced since the last call.
    fn take_announced(&self) -> Vec<HistoryChange> {
        self.announced
            .take()
            .into_iter()
            .map(|event| match event {
                CoreEvent::History(change) => change,
                other => panic!("History sent {other:?}"),
            })
            .collect()
    }

    fn announced_about(&self) -> Vec<(&'static str, i64)> {
        self.take_announced().iter().map(about).collect()
    }

    /// A recording `file_name` of `bytes` (sparse: only its size counts).
    fn recording(&self, file_name: &str, bytes: u64) -> PathBuf {
        let path = self.history.recordings_dir().join(file_name);
        fs::File::create(&path)
            .and_then(|file| file.set_len(bytes))
            .expect("write recording");
        path
    }

    /// Save a dictation of `text` whose recording is `file_name`.
    fn save(&self, file_name: &str, text: &str) -> HistoryEntry {
        self.history
            .save_entry(
                file_name.into(),
                text.into(),
                false,
                None,
                TranscribedWith {
                    language: None,
                    model: Some("test-model".into()),
                    server: None,
                },
            )
            .expect("save entry")
    }

    fn entry(&self, id: i64) -> Option<HistoryEntry> {
        danywhere_core::runtime::block_on(self.history.get_entry_by_id(id)).expect("read entry")
    }
}

const MB: u64 = 1_000_000;

#[test]
fn opening_a_folder_creates_the_recordings_folder_and_the_database() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    assert_eq!(
        open.history.recordings_dir(),
        open.dir.path().join("recordings")
    );
    assert!(open.dir.path().join("recordings").is_dir());
    assert!(open.dir.path().join("history.db").is_file());
    assert!(open.take_announced().is_empty());
}

#[test]
fn saving_a_dictation_stores_it_and_announces_it() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("handy-1.opus", 1_000);

    let saved = open.save("handy-1.opus", "hello world");

    let announced = open.take_announced();
    assert_eq!(
        announced.iter().map(about).collect::<Vec<_>>(),
        vec![("added", saved.id)]
    );
    let HistoryChange::Added { entry } = &announced[0] else {
        unreachable!()
    };
    assert_eq!(entry.transcription_text, "hello world");
    let stored = open.entry(saved.id).expect("stored");
    assert_eq!(stored.transcription_text, "hello world");
    assert_eq!(stored.file_name, "handy-1.opus");
    assert_eq!(stored.transcription_model.as_deref(), Some("test-model"));
    assert!(!stored.recording_removed);
}

#[test]
fn the_storage_limit_is_read_each_time_it_is_applied() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    let a_path = open.recording("a.opus", 60 * MB);
    let a = open.save("a.opus", "first");
    let b_path = open.recording("b.opus", 60 * MB);
    let b = open.save("b.opus", "second");
    // Unlimited: both stay.
    assert_eq!(
        open.announced_about(),
        vec![("added", a.id), ("added", b.id)]
    );
    assert!(a_path.exists() && b_path.exists());

    *open.limit.lock().unwrap() = RecordingStorageLimit::Mb100;
    let c_path = open.recording("c.opus", 60 * MB);
    let c = open.save("c.opus", "third");

    // 180 MB in 100 MB: the two older go, the newest stays.
    assert_eq!(
        open.announced_about(),
        vec![("added", c.id), ("updated", a.id), ("updated", b.id)]
    );
    assert!(!a_path.exists() && !b_path.exists() && c_path.exists());
    assert!(open.entry(a.id).unwrap().recording_removed);
    assert!(open.entry(b.id).unwrap().recording_removed);
    assert!(!open.entry(c.id).unwrap().recording_removed);
    // DanyWhere: removed by the limit, not unsaved.
    assert!(!open.entry(a.id).unwrap().recording_not_saved);
    assert_eq!(open.entry(a.id).unwrap().transcription_text, "first");
}

/// DanyWhere (review of 2026-12-05, finding 24): a storage limit that
/// can't be applied after the entry is saved doesn't make the saved
/// entry look failed; the limit is applied with the next one.
#[test]
fn a_storage_limit_that_cant_be_applied_keeps_the_saved_entry() {
    let open = open_history(RecordingStorageLimit::Mb100);
    open.recording("a.opus", 60 * MB);
    open.save("a.opus", "first");
    // Marking a recording removed fails, as on a full disk.
    open.history
        .connection_for_a_test()
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER no_room BEFORE UPDATE OF recording_removed
                 ON transcription_history
                 BEGIN SELECT RAISE(FAIL, 'database or disk is full'); END;",
        )
        .unwrap();
    open.take_announced();
    open.recording("b.opus", 60 * MB);

    let saved = open.history.save_entry(
        "b.opus".into(),
        "second".into(),
        false,
        None,
        TranscribedWith::default(),
    );

    let saved = saved.expect("the entry is saved, so saving it didn't fail");
    assert_eq!(
        open.entry(saved.id).map(|entry| entry.transcription_text),
        Some("second".to_string())
    );
    assert_eq!(open.announced_about(), vec![("added", saved.id)]);
}

/// DanyWhere (finding 24): an entry whose recording couldn't be saved
/// and checked stays without one, and what of the file is there goes.
#[test]
fn an_entry_whose_recording_was_not_saved_is_kept_without_it() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    let path = open.recording("a.opus", 1_000);
    let a = open.save("a.opus", "first");
    open.take_announced();

    open.history
        .recording_not_saved(a.id)
        .expect("marked as without recording");

    let entry = open.entry(a.id).expect("the entry stays");
    assert!(entry.recording_removed);
    assert!(
        entry.recording_not_saved,
        "History says why it has no recording"
    );
    assert_eq!(entry.transcription_text, "first");
    assert!(!path.exists(), "nothing of the recording stays behind");
    assert_eq!(open.announced_about(), vec![("updated", a.id)]);
    // 0.9.0 reads the column as an optional text and takes any value
    // as removed (`map_history_entry`): the mark must be a text.
    let stored: String = open
        .history
        .get_connection()
        .unwrap()
        .query_row(
            "SELECT typeof(recording_removed) FROM transcription_history WHERE id = ?1",
            params![a.id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stored, "text");
}

/// DanyWhere (layer rework, step 1e-a): History in the app's data folder
/// is built without the app; its storage limit is the one in the settings
/// file, read whenever it is applied.
#[test]
fn history_in_the_apps_folder_takes_its_limit_from_the_settings_file() {
    use danywhere_core::app_paths::SystemDirs;
    use danywhere_core::settings::testing::MemoryFile;

    let dir = tempfile::tempdir().expect("temp dir");
    let paths = AppPaths::new(
        SystemDirs {
            app_data: Some(dir.path().to_path_buf()),
            ..SystemDirs::default()
        },
        None,
        None,
    );
    let mut stored = danywhere_core::settings::get_default_settings();
    stored.recording_storage_limit = RecordingStorageLimit::Unlimited;
    let file = Arc::new(MemoryFile::holding(serde_json::to_value(&stored).unwrap()));
    let announced = Arc::new(RecordingSink::default());
    let open = OpenHistory {
        history: {
            let (history, start) = HistoryManager::new(
                &paths,
                announced.clone(),
                file.clone(),
                Arc::new(danywhere_core::notice_board::testing::RecordingNotices::default()),
            )
            .expect("history in the app's folder");
            assert_eq!(start, crate::history_open::HistoryStart::Opened);
            history
        },
        dir,
        announced,
        limit: Arc::new(Mutex::new(RecordingStorageLimit::Unlimited)),
    };
    assert_eq!(
        open.history.recordings_dir(),
        open.dir.path().join("recordings")
    );
    // The start's conversion, until whose end the limit waits.
    open.history.convert_wav_recordings().expect("converted");

    let a_path = open.recording("a.opus", 60 * MB);
    open.save("a.opus", "first");
    assert!(a_path.exists());

    danywhere_core::settings::update(&*file, |settings| {
        settings.recording_storage_limit = RecordingStorageLimit::Mb100;
        Ok(())
    })
    .unwrap();
    let b_path = open.recording("b.opus", 60 * MB);
    open.save("b.opus", "second");

    // 120 MB in 100 MB: the older recording goes.
    assert!(!a_path.exists() && b_path.exists());
}

#[test]
fn recording_the_context_announces_the_entry_and_its_context() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("a.opus", 1_000);
    let earlier = open.save("a.opus", "earlier");
    open.recording("b.opus", 1_000);
    let current = open.save("b.opus", "current");
    open.take_announced();

    let window = danywhere_core::dictation_context::CapturedApp {
        app_id: "com.apple.TextEdit".into(),
        app_name: "TextEdit".into(),
        title: Some("Notes".into()),
    };
    open.history
        .record_entry_context(current.id, Some(&window), &[], Some(&[earlier.id]))
        .expect("record context");

    let announced = open.take_announced();
    assert_eq!(
        announced.iter().map(about).collect::<Vec<_>>(),
        vec![("updated", current.id)]
    );
    let HistoryChange::Updated { entry } = &announced[0] else {
        unreachable!()
    };
    let context = &entry.window_context;
    assert_eq!(context.window_app_id.as_deref(), Some("com.apple.TextEdit"));
    assert_eq!(context.window_title.as_deref(), Some("Notes"));
    assert_eq!(context.context_entry_ids, vec![earlier.id]);
    // The request that took it marks it, surely or maybe, as it goes out
    // (`SentAsContext`), not the entry's save.
    let stored_earlier = open.entry(earlier.id).unwrap();
    assert_eq!(stored_earlier.window_context.sent_as_context_at, None);
}

// DanyWhere: a request that took entries as context marks them by how far
// it got: sent, may have been sent, or neither (`SentAsContext`).
#[test]
fn the_request_marks_its_context_by_how_far_it_got() {
    use danywhere_core::dictation_context::SentAsContext;
    use danywhere_core::failed_request::Reached;
    let open = open_history(RecordingStorageLimit::Unlimited);
    let mut ids = Vec::new();
    for (file, text) in [("a.opus", "sure"), ("b.opus", "maybe"), ("c.opus", "no")] {
        open.recording(file, 1_000);
        ids.push(open.save(file, text).id);
    }
    open.take_announced();

    open.history.sent_as_context(&ids[0..1], Reached::Yes);
    open.history.sent_as_context(&ids[1..2], Reached::Maybe);
    open.history.sent_as_context(&ids[2..3], Reached::No);

    let marks = |id: i64| {
        let context = open.entry(id).unwrap().window_context;
        (
            context.sent_as_context_at.is_some(),
            context.maybe_sent_as_context_at.is_some(),
        )
    };
    assert_eq!(marks(ids[0]), (true, false), "sent");
    assert_eq!(marks(ids[1]), (false, true), "may have been sent");
    assert_eq!(marks(ids[2]), (false, false), "not sent");
    assert_eq!(
        open.take_announced().iter().map(about).collect::<Vec<_>>(),
        vec![("updated", ids[0]), ("updated", ids[1])]
    );
}

// DanyWhere: what became of an entry's context (`history_context`).
#[test]
fn recording_what_became_of_the_context_announces_the_entry_when_it_changed() {
    use danywhere_core::dictation_context::EntryContextOutcome;
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("a.opus", 1_000);
    let saved = open.save("a.opus", "first");
    open.take_announced();

    let outcome = EntryContextOutcome::NoTitle;
    open.history
        .record_context_outcome(saved.id, Some(&outcome))
        .expect("record the outcome");
    let announced = open.take_announced();
    assert_eq!(
        announced.iter().map(about).collect::<Vec<_>>(),
        vec![("updated", saved.id)]
    );
    let HistoryChange::Updated { entry } = &announced[0] else {
        unreachable!()
    };
    assert_eq!(entry.window_context.context_outcome, Some(outcome.clone()));
    let stored = open.entry(saved.id).unwrap();
    assert_eq!(stored.window_context.context_outcome, Some(outcome.clone()));

    // The same again changes nothing, so there is nothing to tell.
    open.history
        .record_context_outcome(saved.id, Some(&outcome))
        .expect("record it again");
    assert!(open.take_announced().is_empty());
    // Clearing it is a change, once.
    open.history
        .record_context_outcome(saved.id, None)
        .expect("clear it");
    assert_eq!(open.announced_about(), vec![("updated", saved.id)]);
    open.history
        .record_context_outcome(saved.id, None)
        .expect("clear it again");
    assert!(open.take_announced().is_empty());
    let stored = open.entry(saved.id).unwrap();
    assert_eq!(stored.window_context.context_outcome, None);
}

#[test]
fn starring_an_entry_announces_it() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("a.opus", 1_000);
    let entry = open.save("a.opus", "keep me");
    open.take_announced();

    danywhere_core::runtime::block_on(open.history.toggle_saved_status(entry.id)).expect("toggle");
    assert!(open.entry(entry.id).unwrap().saved);
    danywhere_core::runtime::block_on(open.history.toggle_saved_status(entry.id))
        .expect("toggle back");
    assert!(!open.entry(entry.id).unwrap().saved);

    // Each says the star as it is then: a window's list may be older.
    let id = entry.id;
    assert_eq!(
        open.take_announced(),
        vec![
            HistoryChange::Toggled { id, saved: true },
            HistoryChange::Toggled { id, saved: false },
        ]
    );
}

#[test]
fn deleting_an_entry_removes_its_recording_and_announces_it() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    let path = open.recording("a.opus", 1_000);
    let entry = open.save("a.opus", "gone soon");
    open.take_announced();

    danywhere_core::runtime::block_on(open.history.delete_entry(entry.id)).expect("delete");

    assert!(!path.exists());
    assert!(open.entry(entry.id).is_none());
    assert_eq!(open.announced_about(), vec![("deleted", entry.id)]);
}

#[test]
fn transcribing_again_announces_the_new_text() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("a.opus", 1_000);
    let entry = open.save("a.opus", "old words");
    open.take_announced();

    open.history
        .update_transcription(
            entry.id,
            "new words".into(),
            None,
            None,
            TranscribedWith {
                language: None,
                model: Some("other-model".into()),
                server: None,
            },
            false,
        )
        .expect("update transcription");

    let announced = open.take_announced();
    assert_eq!(
        announced.iter().map(about).collect::<Vec<_>>(),
        vec![("updated", entry.id)]
    );
    let HistoryChange::Updated { entry: updated } = &announced[0] else {
        unreachable!()
    };
    assert_eq!(updated.transcription_text, "new words");
    assert_eq!(updated.transcription_model.as_deref(), Some("other-model"));
}

// ---- A DanyWhere server's part in a transcription (DanyWhere) ----------

/// What a transcription says that the server of these tests wrote.
fn the_server_ran() -> danywhere_core::history_versions::StepServer {
    danywhere_core::history_versions::StepServer::ran(Some("trooper-frankfurt".into()))
}

/// What ran `model`, with what `server` had to do with it.
fn made_with(
    model: &str,
    server: Option<danywhere_core::history_versions::StepServer>,
) -> TranscribedWith {
    TranscribedWith {
        language: None,
        model: Some(model.into()),
        server,
    }
}

#[test]
fn a_dictation_keeps_what_the_server_had_to_do_with_its_transcription() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("a.opus", 1_000);
    let entry = open
        .history
        .save_entry(
            "a.opus".into(),
            "raw words".into(),
            false,
            None,
            made_with("test-model", Some(the_server_ran())),
        )
        .expect("save entry");
    assert_eq!(entry.versions[0].steps[0].server, Some(the_server_ran()));
    // As the database gives it back.
    let read = open.entry(entry.id).expect("the entry");
    assert_eq!(read.versions, entry.versions);

    // One made without a server set says nothing of one.
    open.recording("b.opus", 1_000);
    let plain = open.save("b.opus", "other words");
    assert_eq!(plain.versions[0].steps[0].server, None);
}

#[test]
fn a_transcription_that_replaces_the_entrys_keeps_what_the_server_had_to_do_with_it() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("a.opus", 1_000);
    let entry = open.save("a.opus", "old words");

    let updated = open
        .history
        .update_transcription(
            entry.id,
            "new words".into(),
            Some("New words.".into()),
            None,
            made_with("other-model", Some(the_server_ran())),
            true,
        )
        .expect("update transcription");
    assert_eq!(updated.versions.len(), 2);
    assert_eq!(updated.versions[0].text, "new words");
    assert_eq!(updated.versions[0].steps[0].server, Some(the_server_ran()));
    assert_eq!(updated.versions[1].steps[0].server, None);
    let read = open.entry(entry.id).expect("the entry");
    assert_eq!(read.versions, updated.versions);

    // Replaced once more by this computer without a server set: nothing
    // of the older transcription's server is left.
    let again = open
        .history
        .update_transcription(
            entry.id,
            "newer words".into(),
            None,
            None,
            made_with("other-model", None),
            false,
        )
        .expect("update transcription");
    assert_eq!(again.versions.len(), 1);
    assert_eq!(again.versions[0].steps[0].server, None);
}

// ---- The spoken instruction (DanyWhere, F6 ii) -------------------------

/// The columns of [`ADDED_COLUMNS`] a database had before the spoken
/// instruction.
const COLUMNS_BEFORE_THE_INSTRUCTION: &[&str] = &[
    "source_name",
    "language",
    "language_source",
    "recording_removed",
    "transcription_correction",
    "post_processed_correction",
    "post_processed_from_correction",
    "window_app_id",
    "window_app_name",
    "window_title",
    "context_entry_ids",
    "sent_as_context",
    "word_replacements",
    "versions",
    "transcription_model",
];

#[test]
fn an_old_database_gets_the_instruction_columns_and_keeps_its_entries() {
    let mut conn = Connection::open_in_memory().expect("open in-memory db");
    Migrations::new(MIGRATIONS.to_vec())
        .to_latest(&mut conn)
        .expect("old migrations");
    for column in COLUMNS_BEFORE_THE_INSTRUCTION {
        conn.execute(
            &format!("ALTER TABLE transcription_history ADD COLUMN {column} TEXT"),
            [],
        )
        .expect("old column");
    }
    insert_entry(&conn, 100, "old words", Some("Old words."));

    HistoryManager::apply_migrations(&mut conn).expect("migrate");

    for column in ["spoken_instruction", "spoken_instruction_file"] {
        assert!(
            HistoryManager::has_column(&conn, column).expect("read table info"),
            "{column}"
        );
    }
    assert_eq!(user_version(&conn), MIGRATIONS.len() as i32);
    let entry = entry_by_id(&conn, 1).expect("entry kept");
    assert_eq!(entry.transcription_text, "old words");
    assert_eq!(entry.post_processed_text.as_deref(), Some("Old words."));
    assert_eq!(entry.versions.len(), 2);
    assert_eq!(entry.spoken_instruction, None);
    assert_eq!(entry.spoken_instruction_file, None);
}

// DanyWhere: the column with what became of an entry's context
// (`history_context::OUTCOME_COLUMN`) came after every other one.
#[test]
fn an_old_database_gets_the_context_outcome_column_and_keeps_its_entries() {
    let outcome = crate::history_context::OUTCOME_COLUMN;
    let mut conn = Connection::open_in_memory().expect("open in-memory db");
    Migrations::new(MIGRATIONS.to_vec())
        .to_latest(&mut conn)
        .expect("old migrations");
    for column in ADDED_COLUMNS.iter().filter(|column| **column != outcome) {
        conn.execute(
            &format!("ALTER TABLE transcription_history ADD COLUMN {column} TEXT"),
            [],
        )
        .expect("old column");
    }
    insert_entry(&conn, 100, "old words", Some("Old words."));
    assert!(!HistoryManager::has_column(&conn, outcome).expect("read table info"));

    HistoryManager::apply_migrations(&mut conn).expect("migrate");

    assert!(HistoryManager::has_column(&conn, outcome).expect("read table info"));
    assert_eq!(user_version(&conn), MIGRATIONS.len() as i32);
    let entry = entry_by_id(&conn, 1).expect("entry kept");
    assert_eq!(entry.transcription_text, "old words");
    assert_eq!(entry.post_processed_text.as_deref(), Some("Old words."));
    assert_eq!(entry.window_context.context_outcome, None);
    assert_eq!(entry.window_context, Default::default());
}

#[test]
fn the_instruction_audio_is_named_after_the_recording() {
    assert_eq!(
        spoken_instruction_file_name("handy-1764180000.opus"),
        "handy-1764180000-instruction.opus"
    );
    assert_eq!(
        spoken_instruction_file_name("handy-1.wav"),
        "handy-1-instruction.opus"
    );
}

fn instruction(text: &str, samples: usize) -> SpokenInstruction {
    SpokenInstruction {
        text: text.to_string(),
        samples: tone(samples),
    }
}

impl OpenHistory {
    /// Save a dictation of `text` (post-processed to `post_processed`)
    /// with `instruction`, whose recording is `file_name`.
    fn save_with(
        &self,
        file_name: &str,
        text: &str,
        post_processed: Option<&str>,
        instruction: Option<SpokenInstruction>,
    ) -> HistoryEntry {
        self.history
            .save_entry_with_instruction(
                file_name.into(),
                text.into(),
                post_processed.is_some(),
                post_processed.map(|text| danywhere_core::history_versions::PostProcessed {
                    text: text.into(),
                    prompt: Some("Fix it".into()),
                    prompt_name: Some("Dictation".into()),
                    spoken_instruction: false,
                    ..Default::default()
                }),
                TranscribedWith::default(),
                instruction,
            )
            .expect("save entry")
    }

    /// The files in the recordings folder, sorted.
    fn files(&self) -> Vec<String> {
        let mut files: Vec<String> = fs::read_dir(self.history.recordings_dir())
            .expect("read recordings")
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        files.sort();
        files
    }
}

#[test]
fn saving_a_dictation_with_an_instruction_keeps_its_text_and_its_audio() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("handy-5.opus", 1_000);

    let saved = open.save_with(
        "handy-5.opus",
        "Dzień dobry",
        None,
        Some(instruction("translate it into Polish", 8_000)),
    );

    assert_eq!(
        saved.spoken_instruction.as_deref(),
        Some("translate it into Polish")
    );
    assert_eq!(
        saved.spoken_instruction_file.as_deref(),
        Some("handy-5-instruction.opus")
    );
    let audio = open
        .history
        .recordings_dir()
        .join("handy-5-instruction.opus");
    let samples = crate::recording::read_recording_samples(&audio).expect("read audio");
    assert_eq!(samples.len(), 8_000);
    let stored = open.entry(saved.id).expect("stored");
    assert_eq!(stored.spoken_instruction, saved.spoken_instruction);
    assert_eq!(
        stored.spoken_instruction_file,
        saved.spoken_instruction_file
    );
    let announced = open.take_announced();
    let HistoryChange::Added { entry } = &announced[0] else {
        unreachable!()
    };
    assert_eq!(entry.spoken_instruction, saved.spoken_instruction);
    // Nothing written aside is left.
    assert_eq!(
        open.files(),
        vec![
            "handy-5-instruction.opus".to_string(),
            "handy-5.opus".to_string()
        ]
    );
}

// DanyWhere (user, 2026-11-29): a dictation's ✨ version keeps what made
// it, in the column, as one made in History does.
#[test]
fn saving_a_post_processed_dictation_keeps_what_made_it() {
    use danywhere_core::history_versions::{
        AiStepDetails, PostProcessed, SentRequest, StepProfile, StepPrompt,
    };
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("handy-8.opus", 1_000);
    let details = AiStepDetails {
        prompts: vec![StepPrompt {
            name: "Diktat".into(),
            text: "Bereinige das Diktat.".into(),
        }],
        profile: Some(StepProfile {
            id: "default".into(),
            name: "Standard".into(),
        }),
        provider: Some("openrouter".into()),
        model: Some("baidu/ernie-5.5-flash:free".into()),
        instruction: Some("auf Englisch".into()),
        selection: None,
        // DanyWhere (user, 2026-12-06): the request as it went out.
        request: Some(SentRequest {
            system: None,
            user: "Bereinige das Diktat.\n\n<transcript>\nrohe Worte\n</transcript>".into(),
            context_entry_ids: vec![5],
        }),
        server: None,
        // DanyWhere: and how long it took.
        took_ms: Some(1_234),
        text_pieces: 0,
    };

    let saved = open
        .history
        .save_entry_with_instruction(
            "handy-8.opus".into(),
            "rohe Worte".into(),
            true,
            Some(PostProcessed {
                text: "Raw words.".into(),
                prompt: Some("Bereinige das Diktat.".into()),
                prompt_name: Some("Diktat".into()),
                spoken_instruction: true,
                details: details.clone(),
            }),
            TranscribedWith {
                language: None,
                model: Some("parakeet-tdt-0.6b-v3".into()),
                server: None,
            },
            Some(instruction("auf Englisch", 4_000)),
        )
        .expect("save entry");

    let step = &saved.versions[1].steps[0];
    assert_eq!(step.took_ms, Some(1_234));
    assert_eq!(step.prompts, details.prompts);
    assert_eq!(step.profile, details.profile);
    assert_eq!(step.provider, details.provider);
    assert_eq!(step.model, details.model);
    assert_eq!(step.instruction.as_deref(), Some("auf Englisch"));
    assert!(step.spoken_instruction);
    assert_eq!(step.request, details.request);
    // The transcription keeps its own model, and nothing of the AI's.
    let transcribed = &saved.versions[0].steps[0];
    assert_eq!(transcribed.model.as_deref(), Some("parakeet-tdt-0.6b-v3"));
    assert!(transcribed.prompts.is_empty());
    assert_eq!(transcribed.profile, None);
    assert_eq!(transcribed.request, None);
    assert_eq!(
        open.entry(saved.id).expect("stored").versions,
        saved.versions
    );
}

#[test]
fn saving_a_dictation_without_an_instruction_keeps_none() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("handy-6.opus", 1_000);

    let saved = open.save_with("handy-6.opus", "plain words", None, None);

    assert_eq!(saved.spoken_instruction, None);
    assert_eq!(saved.spoken_instruction_file, None);
    let stored = open.entry(saved.id).expect("stored");
    assert_eq!(stored.spoken_instruction, None);
    assert_eq!(open.files(), vec!["handy-6.opus".to_string()]);
}

#[test]
fn an_instruction_heard_as_nothing_keeps_its_audio() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("handy-7.opus", 1_000);

    let saved = open.save_with("handy-7.opus", "words", None, Some(instruction("", 4_000)));

    assert_eq!(saved.spoken_instruction.as_deref(), Some(""));
    assert_eq!(
        saved.spoken_instruction_file.as_deref(),
        Some("handy-7-instruction.opus")
    );
}

#[test]
fn an_instruction_without_audio_keeps_only_its_text() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("handy-8.opus", 1_000);

    let saved = open.save_with(
        "handy-8.opus",
        "words",
        None,
        Some(instruction("make it formal", 0)),
    );

    assert_eq!(saved.spoken_instruction.as_deref(), Some("make it formal"));
    assert_eq!(saved.spoken_instruction_file, None);
    assert_eq!(open.files(), vec!["handy-8.opus".to_string()]);
}

#[test]
fn a_post_processing_with_the_instruction_says_so_on_its_step() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("a.opus", 1_000);
    open.recording("b.opus", 1_000);

    let with = open.save_with(
        "a.opus",
        "dear sir",
        Some("Dear Sir or Madam,"),
        Some(instruction("make it formal", 1_600)),
    );
    let without = open.save_with("b.opus", "dear sir", Some("Dear Sir,"), None);

    assert!(!with.versions[0].steps[0].spoken_instruction);
    assert!(with.versions[1].steps[0].spoken_instruction);
    assert_eq!(
        with.versions[1].steps[0].prompt_name.as_deref(),
        Some("Dictation")
    );
    assert_eq!(open.entry(with.id).unwrap().versions, with.versions);
    assert!(!without.versions[1].steps[0].spoken_instruction);
    assert_eq!(open.entry(without.id).unwrap().versions, without.versions);
}

/// DanyWhere (strand Z1): an instruction heard as nothing went to no
/// model, so its post-processing ran with the profile's prompts alone.
#[test]
fn a_post_processing_with_an_instruction_heard_as_nothing_is_not_marked() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("a.opus", 1_000);
    let saved = open.save_with(
        "a.opus",
        "dear sir",
        Some("Dear Sir,"),
        Some(instruction("  ", 1_600)),
    );
    assert_eq!(saved.spoken_instruction.as_deref(), Some(""));
    assert!(!saved.versions[1].steps[0].spoken_instruction);
}

#[test]
fn deleting_an_entry_deletes_its_instruction_audio() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("handy-9.opus", 1_000);
    let saved = open.save_with(
        "handy-9.opus",
        "words",
        None,
        Some(instruction("translate it", 1_600)),
    );
    assert_eq!(open.files().len(), 2);

    danywhere_core::runtime::block_on(open.history.delete_entry(saved.id)).expect("delete");

    assert!(open.files().is_empty(), "{:?}", open.files());
    assert!(open.entry(saved.id).is_none());
}

#[test]
fn the_storage_limit_counts_and_removes_the_instruction_audio_with_the_recording() {
    let conn = setup_conn();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.opus"), vec![0u8; 1_000]).unwrap();
    std::fs::write(dir.path().join("a-instruction.opus"), vec![0u8; 300]).unwrap();
    let a = insert_recording(&conn, 1, "a.opus", false, None);
    conn.execute(
        "UPDATE transcription_history
             SET spoken_instruction = 'translate it', spoken_instruction_file = 'a-instruction.opus'
             WHERE id = ?1",
        params![a],
    )
    .unwrap();

    let found =
        HistoryManager::stored_recordings_with_conn(&conn, dir.path()).expect("list recordings");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].bytes, 1_300);

    HistoryManager::remove_recordings_with_conn(&conn, dir.path(), &[a], 99)
        .expect("remove recording");

    assert!(!dir.path().join("a.opus").exists());
    assert!(!dir.path().join("a-instruction.opus").exists());
    let entry = entry_by_id(&conn, a).expect("entry kept");
    assert!(entry.recording_removed);
    assert_eq!(entry.spoken_instruction.as_deref(), Some("translate it"));
    assert_eq!(entry.spoken_instruction_file, None);
}

// ---- The servers that got a recording (`sent_recording_history`) --------

/// What the entry `id` keeps of the servers that got its recording: one,
/// as a deleted version left it.
fn kept_server(conn: &Connection, id: i64) {
    conn.execute(
        "UPDATE transcription_history SET recording_servers = ?1 WHERE id = ?2",
        params![r#"[{"name":"trooper-frankfurt","at":1800000000000}]"#, id],
    )
    .expect("keep a server");
}

#[test]
fn removing_a_recording_keeps_the_servers_that_got_it() {
    let conn = setup_conn();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.opus"), b"audio").unwrap();
    let a = insert_recording(&conn, 1, "a.opus", false, None);
    kept_server(&conn, a);

    HistoryManager::remove_recordings_with_conn(&conn, dir.path(), &[a], 99)
        .expect("remove recording");

    let entry = entry_by_id(&conn, a).expect("entry kept");
    assert!(entry.recording_removed);
    assert_eq!(
        entry
            .recording_servers
            .iter()
            .map(|server| server.name.as_deref())
            .collect::<Vec<_>>(),
        vec![Some("trooper-frankfurt")]
    );
}

#[test]
fn deleting_an_entry_takes_the_servers_that_got_its_recording_with_it() {
    let open = open_history(RecordingStorageLimit::Unlimited);
    open.recording("a.opus", 1_000);
    let entry = open.save("a.opus", "gone soon");
    let conn = open.history.connection_for_a_test().expect("connection");
    kept_server(&conn, entry.id);
    assert_eq!(open.entry(entry.id).unwrap().recording_servers.len(), 1);

    danywhere_core::runtime::block_on(open.history.delete_entry(entry.id)).expect("delete");

    assert!(open.entry(entry.id).is_none());
    let rows: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM transcription_history WHERE recording_servers IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .expect("count");
    assert_eq!(rows, 0);
}

/// The app's History keeps each commit on the disk before it goes on: it
/// flushes (`synchronous` FULL) and keeps its journal in a file.
#[test]
fn the_apps_history_waits_for_the_disk_at_every_commit() {
    let opened = open_history(RecordingStorageLimit::Unlimited);
    assert_eq!(
        opened.history.commit_mode().expect("commit mode"),
        (2, "delete".to_string())
    );
}

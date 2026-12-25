//! DanyWhere: the stacks of History's entries in the database (layer
//! rework, strand W4b). What a stack holds and how it changes is the core's
//! (`history_versions`); this reads it from a row and stores it, with
//! Handy's columns following it (see that module's doc).

use anyhow::Result;
use rusqlite::{params, Connection, Row};

use super::history::HistoryManager;
use super::history_query::text_ref;
use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::history_versions::deleted::{
    self, DeletedVersion, VersionDeleted, VersionRestored,
};
use danywhere_core::history_versions::named::{move_version_to, VersionAt};
use danywhere_core::history_versions::{
    apply_post_processing, post_processed_columns, refuse_blank, requested_after_delete,
    save_version, stored_json, transcript_column, with_new_transcription, HistoryVersion,
    NewTranscription, PostProcessTarget, PostProcessed, SaveVersionMode, StackColumns,
    StoredPostProcessing, VersionError, VersionStep,
};
use danywhere_core::language_decision::LanguageSource;

/// The columns of a row read with the entry's columns, without copying
/// them.
pub fn stack_columns<'a>(row: &'a Row<'_>) -> rusqlite::Result<StackColumns<'a>> {
    Ok(StackColumns {
        transcription: text_ref(row, "transcription_text")?.unwrap_or_default(),
        versions: text_ref(row, "versions")?,
        transcription_correction: text_ref(row, "transcription_correction")?,
        post_processed: text_ref(row, "post_processed_text")?,
        post_processed_correction: text_ref(row, "post_processed_correction")?,
        from_correction: text_ref(row, "post_processed_from_correction")?,
        made_at: row
            .get::<_, Option<i64>>("timestamp")?
            .map(|seconds| seconds.saturating_mul(1000)),
        is_file: text_ref(row, "source_name")?.is_some(),
        transcription_model: text_ref(row, "transcription_model")?,
    })
}

/// Runs `change` in a transaction begun `Immediate`: the entry it reads is
/// the one it writes, so a writer elsewhere is waited for before the read
/// instead of being overwritten with an old stand (or refusing at once with
/// "database is locked" in the middle of a deferred transaction).
pub(crate) fn in_write<T>(
    conn: &Connection,
    change: impl FnOnce(&Connection) -> Result<T>,
) -> Result<T> {
    let transaction =
        rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?;
    let out = change(&transaction)?;
    transaction.commit()?;
    Ok(out)
}

fn now_millis() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Stores `versions` as the stack of `entry`, with Handy's columns following
/// it (see the module's doc): `transcription_text` its transcript;
/// `post_processed` (text and prompt) a new post-processing, else the latest
/// one stays only while the stack has its text; the corrections from before
/// versions cleared. `requested`: whether the entry counts as post-processed
/// from now on, `None` leaves it. DanyWhere: the first change of it keeps
/// what it said before in `own_post_process_requested`, whether the
/// dictation or the file's transcription itself asked for post-processing
/// (`HistoryEntry::own_post_process_requested`), which History's wand, a
/// transcription again and the redo would hide; a value from before this
/// was kept stays as unknown as it was.
fn store_stack(
    conn: &Connection,
    entry: &HistoryEntry,
    versions: &[HistoryVersion],
    post_processed: Option<(&str, Option<&str>)>,
    requested: Option<bool>,
) -> Result<()> {
    let (post_processed_text, post_process_prompt) =
        post_processed_columns(entry, versions, post_processed);
    // DanyWhere: the servers the steps before say got the recording stay
    // said, whatever the new stack keeps (`sent_recording_history`).
    crate::sent_recording_history::keep_servers(
        conn,
        entry.id,
        danywhere_core::sent_recording::servers_of(&entry.versions),
    )?;
    conn.execute(
        "UPDATE transcription_history
         SET versions = ?1,
             transcription_text = ?2,
             post_processed_text = ?3,
             post_process_prompt = ?4,
             own_post_process_requested = CASE WHEN ?5 IS NULL
                 THEN own_post_process_requested
                 ELSE COALESCE(own_post_process_requested, post_process_requested) END,
             post_process_requested = COALESCE(?5, post_process_requested),
             transcription_correction = NULL,
             post_processed_correction = NULL,
             post_processed_from_correction = NULL
         WHERE id = ?6",
        params![
            stored_json(versions)?,
            transcript_column(versions),
            post_processed_text,
            post_process_prompt,
            requested,
            entry.id
        ],
    )?;
    Ok(())
}

/// See [`save_version`]; stores the stack and returns the entry as it is
/// now. What is saved as a new version needs the one it was made from no
/// more, so its text is kept also where that one is gone. Errors: [`VersionError`], or the database's.
pub fn save_version_with_conn(
    conn: &Connection,
    id: i64,
    base: impl VersionAt,
    text: &str,
    mode: SaveVersionMode,
    at: i64,
) -> Result<HistoryEntry> {
    in_write(conn, |conn| {
        let entry = HistoryManager::entry_with_conn(conn, id)?;
        let base = match (base.place_in(&entry.versions), mode) {
            (Err(VersionError::NoSuchVersion), SaveVersionMode::New) => {
                u32::try_from(entry.versions.len().saturating_sub(1)).unwrap_or(u32::MAX)
            }
            (base, _) => base?,
        };
        let Some(versions) = save_version(&entry.versions, base, text, mode, at)? else {
            return Ok(entry);
        };
        store_stack(conn, &entry, &versions, None, None)?;
        HistoryManager::entry_with_conn(conn, id)
    })
}

/// See [`deleted::delete`]. When the version deleted had a ✨ step, the
/// entry counts as post-processed only while another version with one
/// stays, so transcribing it again post-processes only then. Its text is
/// nowhere in the database any more; what "Undo" needs is the answer's.
pub fn delete_version_with_conn(
    conn: &Connection,
    id: i64,
    version: impl VersionAt,
    earlier: Option<&DeletedVersion>,
) -> Result<VersionDeleted> {
    in_write(conn, |conn| {
        let entry = HistoryManager::entry_with_conn(conn, id)?;
        let index = version.place_in(&entry.versions)?;
        let (versions, deleted) = deleted::delete(&entry, index, earlier)?;
        let marked = entry.post_process_requested;
        let requested = requested_after_delete(&entry.versions, marked, index, &versions);
        store_stack(conn, &entry, &versions, None, requested)?;
        Ok(VersionDeleted {
            entry: HistoryManager::entry_with_conn(conn, id)?,
            deleted,
        })
    })
}

/// See [`deleted::restore`]; `None`: the entry is gone, and nothing of it
/// comes back with the version.
pub fn restore_version_with_conn(
    conn: &Connection,
    id: i64,
    deleted: &DeletedVersion,
    latest: Option<&DeletedVersion>,
) -> Result<Option<VersionRestored>> {
    in_write(conn, |conn| {
        let Some(entry) = HistoryManager::entry_if_there(conn, id)? else {
            return Ok(None);
        };
        let restored = deleted::restore(&entry, deleted, latest)?;
        let post_processed = restored
            .post_processed
            .as_ref()
            .map(|(text, prompt)| (text.as_str(), prompt.as_deref()));
        store_stack(
            conn,
            &entry,
            &restored.versions,
            post_processed,
            restored.requested,
        )?;
        if restored.untouched {
            conn.execute(
                "UPDATE transcription_history SET own_post_process_requested = ?1 WHERE id = ?2",
                params![deleted.own_post_process_requested, id],
            )?;
        }
        Ok(Some(VersionRestored {
            entry: HistoryManager::entry_with_conn(conn, id)?,
            place: restored.place,
        }))
    })
}

/// See [`move_version_to`].
pub fn move_version_with_conn(
    conn: &Connection,
    id: i64,
    from: impl VersionAt,
    to: impl VersionAt,
) -> Result<HistoryEntry> {
    in_write(conn, |conn| {
        let entry = HistoryManager::entry_with_conn(conn, id)?;
        let Some(versions) = move_version_to(&entry.versions, &from, &to)? else {
            return Ok(entry);
        };
        store_stack(conn, &entry, &versions, None, None)?;
        HistoryManager::entry_with_conn(conn, id)
    })
}

/// Applies a post-processing to the entry's stack as it is now (see
/// [`apply_post_processing`]) at `at` (Unix milliseconds). Handy's
/// `post_processed_text` and `post_process_prompt` get the result, and the
/// entry counts as post-processed from now on, even when the stack stays.
pub fn store_post_processing_with_conn(
    conn: &Connection,
    id: i64,
    target: PostProcessTarget,
    result: PostProcessed,
    at: i64,
) -> Result<StoredPostProcessing> {
    in_write(conn, |conn| {
        let entry = HistoryManager::entry_with_conn(conn, id)?;
        // DanyWhere: History's or the redo's, never the dictation's own
        // post-processing, which the entry was saved with.
        let mut step = VersionStep::ai(Some(at), &result);
        step.added_later = true;
        let applied = apply_post_processing(&entry.versions, target, &result.text, step);
        let versions = applied.unwrap_or_else(|| entry.versions.clone());
        // DanyWhere: no version came, though the stack may keep the request.
        let texts = |versions: &[HistoryVersion]| -> Vec<String> {
            versions.iter().map(|v| v.text.clone()).collect()
        };
        let unchanged = texts(&entry.versions) == texts(&versions);
        store_stack(
            conn,
            &entry,
            &versions,
            Some((&result.text, result.prompt.as_deref())),
            Some(true),
        )?;
        Ok(StoredPostProcessing {
            entry: HistoryManager::entry_with_conn(conn, id)?,
            unchanged,
        })
    })
}

/// Puts a new transcription on top of the entry's stack at `at` (Unix
/// milliseconds), and its post-processing on top of it; the versions there
/// stay, except the empty transcription of an entry not transcribed yet (a
/// file, a dictation whose transcription failed). A text equal to the top's
/// adds nothing. The entry's language and speech model become the new
/// transcription's, and its spoken instruction the one heard again, if any.
/// Errors: `blank` for an empty transcription, or the database's.
pub fn add_transcription_with_conn(
    conn: &Connection,
    id: i64,
    new: NewTranscription,
    at: i64,
) -> Result<HistoryEntry> {
    refuse_blank(&new)?;
    // DanyWhere: the entry is read inside the transaction, begun
    // `Immediate`: a writer elsewhere is waited for first, and what it
    // wrote (an edited version, say) is what this changes, not overwrites.
    let transaction =
        rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?;
    let entry = HistoryManager::entry_with_conn(&transaction, id)?;
    let versions = with_new_transcription(&entry.versions, &new, at);
    let (language, language_source) = match new.language {
        Some(decision) => (decision.language, Some(decision.source)),
        None => (None, None),
    };
    store_stack(
        &transaction,
        &entry,
        &versions,
        new.post_processed
            .as_ref()
            .map(|p| (p.text.as_str(), p.prompt.as_deref())),
        Some(new.post_process_requested),
    )?;
    transaction.execute(
        "UPDATE transcription_history
         SET language = ?1, language_source = ?2, transcription_model = ?3
         WHERE id = ?4",
        params![
            language,
            language_source.map(LanguageSource::as_str),
            new.model,
            id
        ],
    )?;
    // DanyWhere: the server that got the recording this time, also where
    // its text equals the top's and adds no version.
    crate::sent_recording_history::keep_servers(
        &transaction,
        id,
        danywhere_core::sent_recording::server_of(new.server.as_ref(), Some(at)),
    )?;
    // DanyWhere: with a text (`refuse_blank`), why it had none is over.
    crate::dictation_record_history::forget_why_without_text(&transaction, id)?;
    // DanyWhere: the spoken instruction, heard again (F6 ii).
    if let Some(instruction) = &new.spoken_instruction {
        transaction.execute(
            "UPDATE transcription_history SET spoken_instruction = ?1 WHERE id = ?2",
            params![instruction.trim(), id],
        )?;
    }
    transaction.commit()?;
    HistoryManager::entry_with_conn(conn, id)
}

impl HistoryManager {
    /// See [`save_version_with_conn`]; tells the frontend.
    pub fn save_version(
        &self,
        id: i64,
        base: impl VersionAt,
        text: &str,
        mode: SaveVersionMode,
    ) -> Result<HistoryEntry> {
        let entry =
            self.write(|conn| save_version_with_conn(conn, id, &base, text, mode, now_millis()))?;
        self.emit_entry(&entry);
        Ok(entry)
    }

    /// See [`delete_version_with_conn`]; tells the frontend.
    pub fn delete_version(
        &self,
        id: i64,
        version: impl VersionAt,
        earlier: Option<&DeletedVersion>,
    ) -> Result<VersionDeleted> {
        let done = self.write(|conn| delete_version_with_conn(conn, id, &version, earlier))?;
        self.emit_entry(&done.entry);
        Ok(done)
    }

    /// See [`restore_version_with_conn`]; tells the frontend.
    pub fn restore_version(
        &self,
        id: i64,
        deleted: &DeletedVersion,
        latest: Option<&DeletedVersion>,
    ) -> Result<Option<VersionRestored>> {
        // An entry gone for good since then doesn't come back with a request.
        // Looked for before this waits for its turn, which may take longer than
        // the texts are kept, and once it has it: the step it waited for may
        // have been the entry's end.
        let without = |deleted: &DeletedVersion| DeletedVersion {
            stack: self.deleted_lately.taken_out_of(&deleted.stack),
            order: self.deleted_lately.taken_out_of(&deleted.order),
            ..deleted.clone()
        };
        let deleted = without(deleted);
        let done =
            self.write(|conn| restore_version_with_conn(conn, id, &without(&deleted), latest))?;
        if let Some(done) = &done {
            self.emit_entry(&done.entry);
        }
        Ok(done)
    }

    /// See [`move_version_with_conn`]; tells the frontend.
    pub fn move_version(
        &self,
        id: i64,
        from: impl VersionAt,
        to: impl VersionAt,
    ) -> Result<HistoryEntry> {
        let entry = self.write(|conn| move_version_with_conn(conn, id, &from, &to))?;
        self.emit_entry(&entry);
        Ok(entry)
    }

    /// See [`store_post_processing_with_conn`]; tells the frontend.
    pub fn store_post_processing(
        &self,
        id: i64,
        target: PostProcessTarget,
        result: PostProcessed,
    ) -> Result<StoredPostProcessing> {
        let stored = self.write(|conn| {
            store_post_processing_with_conn(conn, id, target, result, now_millis())
        })?;
        self.emit_entry(&stored.entry);
        Ok(stored)
    }

    /// See [`add_transcription_with_conn`]; tells the frontend.
    pub fn add_transcription(&self, id: i64, new: NewTranscription) -> Result<HistoryEntry> {
        let entry = self.write(|conn| add_transcription_with_conn(conn, id, new, now_millis()))?;
        self.emit_entry(&entry);
        Ok(entry)
    }
}

#[cfg(test)]
mod told_tests;
#[cfg(test)]
mod undo_sequences;
#[cfg(test)]
mod undo_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::history_versions::tests::*;
    use danywhere_core::history_versions::*;
    use danywhere_core::language_decision::LanguageDecision;
    use PostProcessTarget::{InPlaceOfAiTop, OnTop};
    use VersionAuthor::{Ai, Transcription, User};

    // ---- In the database ---------------------------------------------------

    fn database() -> Connection {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        HistoryManager::apply_migrations(&mut conn).expect("migrate");
        conn
    }

    fn insert(conn: &Connection, transcription: &str, post_processed: Option<&str>) -> i64 {
        conn.execute(
            "INSERT INTO transcription_history (
                file_name, timestamp, saved, title, transcription_text,
                post_processed_text, post_process_prompt, post_process_requested
            ) VALUES ('handy-1.opus', 1, 0, 't', ?1, ?2, ?3, ?4)",
            params![
                transcription,
                post_processed,
                post_processed.map(|_| "Fix it"),
                post_processed.is_some()
            ],
        )
        .expect("insert entry");
        conn.last_insert_rowid()
    }

    fn get(conn: &Connection, id: i64) -> HistoryEntry {
        HistoryManager::entry_with_conn(conn, id).expect("entry exists")
    }

    fn column(conn: &Connection, id: i64, name: &str) -> Option<String> {
        conn.query_row(
            &format!("SELECT {name} FROM transcription_history WHERE id = ?1"),
            params![id],
            |row| row.get(0),
        )
        .expect("read column")
    }

    fn stored_column(conn: &Connection, id: i64) -> Option<String> {
        column(conn, id, "versions")
    }

    /// The stack as the column stores it, read without the other columns.
    fn stored_stack(conn: &Connection, id: i64) -> Vec<HistoryVersion> {
        let json = stored_column(conn, id).expect("stored");
        StackColumns {
            transcription: "not read",
            versions: Some(&json),
            ..Default::default()
        }
        .versions()
    }

    fn set(conn: &Connection, id: i64, column: &str, value: &str) {
        conn.execute(
            &format!("UPDATE transcription_history SET {column} = ?1 WHERE id = ?2"),
            params![value, id],
        )
        .expect("set column");
    }

    /// Two connections to one file, one in the middle of writing: the other
    /// waits its busy time for the lock instead of being refused at once,
    /// since its transaction reads before it writes.
    #[test]
    fn transcribing_again_waits_for_a_connection_that_is_writing() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("history.db");
        let mut first = Connection::open(&path).expect("open");
        HistoryManager::apply_migrations(&mut first).expect("migrate");
        let id = insert(&first, "raw", None);
        first
            .busy_timeout(std::time::Duration::from_secs(5))
            .expect("timeout");
        let writer = Connection::open(&path).expect("second connection");
        writer.execute_batch("BEGIN IMMEDIATE").expect("writing");
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            writer.execute_batch("COMMIT").expect("commit");
        });

        let e = add_transcription_with_conn(&first, id, new_transcription("raw again", None), 77)
            .expect("waits for the writer, no 'database is locked'");

        release.join().expect("writer ends");
        assert_eq!(texts(&e.versions), vec!["raw", "raw again"]);
    }

    #[test]
    fn transcribing_again_keeps_a_version_saved_while_it_waited() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("history.db");
        let mut first = Connection::open(&path).expect("open");
        HistoryManager::apply_migrations(&mut first).expect("migrate");
        let id = insert(&first, "raw", None);
        first
            .busy_timeout(std::time::Duration::from_secs(5))
            .expect("timeout");
        let writer = Connection::open(&path).expect("second connection");
        let original: String = writer
            .query_row("SELECT versions FROM transcription_history", [], |r| {
                r.get(0)
            })
            .unwrap_or_default();
        save_version_with_conn(&writer, id, 0, "raw, mine", SaveVersionMode::New, 70)
            .expect("edit");
        let edited: String = writer
            .query_row("SELECT versions FROM transcription_history", [], |r| {
                r.get(0)
            })
            .expect("edited stack");
        writer
            .execute(
                "UPDATE transcription_history SET versions = ?1",
                [&original],
            )
            .expect("back");
        writer.execute_batch("BEGIN IMMEDIATE").expect("writing");
        let again = std::thread::spawn(move || {
            add_transcription_with_conn(&first, id, new_transcription("raw again", None), 77)
        });
        // It is waiting for the writer now; the writer saves an edit.
        std::thread::sleep(std::time::Duration::from_millis(400));
        writer
            .execute("UPDATE transcription_history SET versions = ?1", [&edited])
            .expect("edit saved");
        writer.execute_batch("COMMIT").expect("commit");

        let e = again.join().expect("thread").expect("transcribed again");

        assert_eq!(texts(&e.versions), vec!["raw", "raw, mine", "raw again"]);
    }

    #[test]
    fn transcribing_again_puts_its_model_on_the_new_version_and_keeps_the_old_one() {
        let conn = database();
        let id = insert(&conn, "raw", None);
        set(&conn, id, "transcription_model", "canary-1b-v2");
        let mut new = new_transcription("raw again", None);
        new.model = Some("turbo".into());

        let e = add_transcription_with_conn(&conn, id, new, 77).expect("transcribe again");

        assert_eq!(texts(&e.versions), vec!["raw", "raw again"]);
        let models: Vec<Option<&str>> = e
            .versions
            .iter()
            .map(|v| v.steps[0].model.as_deref())
            .collect();
        assert_eq!(models, vec![Some("canary-1b-v2"), Some("turbo")]);
        assert_eq!(e.transcription_model.as_deref(), Some("turbo"));
        let stored: Vec<Option<String>> = stored_stack(&conn, id)
            .into_iter()
            .map(|v| v.steps[0].model.clone())
            .collect();
        assert_eq!(
            stored,
            vec![Some("canary-1b-v2".to_string()), Some("turbo".to_string())]
        );
    }

    #[test]
    fn saving_an_edit_keeps_the_model_of_the_transcription() {
        let conn = database();
        let id = insert(&conn, "raw", None);
        set(&conn, id, "transcription_model", "canary-1b-v2");

        save_version_with_conn(&conn, id, 0, "raw, mine", SaveVersionMode::New, 88)
            .expect("save version");

        let stored = stored_stack(&conn, id);
        assert_eq!(texts(&stored), vec!["raw", "raw, mine"]);
        assert_eq!(stored[0].steps[0].model.as_deref(), Some("canary-1b-v2"));
        // The user's version is no speech model's.
        assert_eq!(stored[1].steps[0].model, None);
    }

    #[test]
    fn an_old_database_gets_the_versions_column_and_keeps_its_stacks() {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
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
                transcription_correction TEXT,
                post_processed_correction TEXT,
                post_processed_from_correction TEXT
            );
            PRAGMA user_version = 4;
            INSERT INTO transcription_history (file_name, timestamp, title, transcription_text,
                post_processed_text, post_processed_correction)
            VALUES ('a.wav', 1, 'a', 'old words', 'Old words.', 'Old words, mine.');",
        )
        .expect("old schema");
        HistoryManager::apply_migrations(&mut conn).expect("migrate");

        let e = get(&conn, 1);
        assert_eq!(
            texts(&e.versions),
            vec!["old words", "Old words.", "Old words, mine."]
        );
        assert_eq!(entry_text(&e), "Old words, mine.");
        assert_eq!(times(&e.versions)[0], vec![Some(1_000)]);
        assert_eq!(stored_column(&conn, 1), None);
    }

    #[test]
    fn a_stack_from_danywhere_0_2_is_read_and_stored_whole_on_its_next_change() {
        let conn = database();
        let id = insert(&conn, "raw", Some("Clean."));
        set(
            &conn,
            id,
            "versions",
            &above_json(&[v("Clean.", Ai), v("Clean, mine.", User)]),
        );
        assert_eq!(
            texts(&get(&conn, id).versions),
            vec!["raw", "Clean.", "Clean, mine."]
        );

        let e = move_version_with_conn(&conn, id, 0, 2).expect("move");

        assert_eq!(texts(&e.versions), vec!["Clean.", "Clean, mine.", "raw"]);
        assert_eq!(stored_stack(&conn, id), e.versions);
        assert_eq!(e.transcription_text, "raw");
    }

    /// An entry from before versions were stored: what the window named by
    /// its columns is the same once its stack is stored.
    #[test]
    fn a_version_named_in_an_old_entry_is_found_once_its_stack_is_stored() {
        let conn = database();
        let id = insert(&conn, "raw", Some("Clean."));
        set(&conn, id, "transcription_model", "canary-1b-v2");
        set(&conn, id, "post_processed_correction", "Clean, mine.");
        let seen = get(&conn, id).versions;
        assert_eq!(texts(&seen), vec!["raw", "Clean.", "Clean, mine."]);
        let name = |index| named::VersionName::of(&seen, index);

        delete_version_with_conn(&conn, id, name(0), None).expect("delete");
        assert!(stored_column(&conn, id).is_some());

        let e = move_version_with_conn(&conn, id, name(1), name(2)).expect("move");
        assert_eq!(texts(&e.versions), vec!["Clean, mine.", "Clean."]);
        let e = delete_version_with_conn(&conn, id, name(2), None).expect("delete");
        assert_eq!(texts(&e.entry.versions), vec!["Clean."]);
        let gone = delete_version_with_conn(&conn, id, name(2), None).expect_err("gone");
        assert_eq!(gone.to_string(), "no_such_version");
    }

    #[test]
    fn a_saved_version_is_stored_with_the_whole_stack() {
        let conn = database();
        let id = insert(&conn, "raw", Some("Clean."));
        let e = save_version_with_conn(&conn, id, 1, "Clean, mine.", SaveVersionMode::New, 42)
            .expect("save");
        assert_eq!(texts(&e.versions), vec!["raw", "Clean.", "Clean, mine."]);
        assert_eq!(e.versions[2].steps, vec![step(User, 42)]);
        assert_eq!(get(&conn, id).versions, e.versions);
        assert_eq!(stored_stack(&conn, id), e.versions);
        // Handy's columns still hold texts the stack has.
        assert_eq!(e.post_processed_text.as_deref(), Some("Clean."));
        assert_eq!(e.post_process_prompt.as_deref(), Some("Fix it"));
        assert_eq!(e.transcription_text, "raw");
    }

    #[test]
    fn saving_an_edit_of_a_lower_version_keeps_every_version() {
        let conn = database();
        let id = insert(&conn, "raw", Some("Clean."));
        let e = save_version_with_conn(&conn, id, 0, "raw fixed", SaveVersionMode::New, 42)
            .expect("save");
        assert_eq!(texts(&e.versions), vec!["raw", "Clean.", "raw fixed"]);
        assert!(e.post_process_requested);
    }

    #[test]
    fn once_stored_the_columns_of_before_are_no_longer_read() {
        let conn = database();
        let id = insert(&conn, "raw", None);
        set(&conn, id, "transcription_correction", "raw fixed");
        assert_eq!(texts(&get(&conn, id).versions), vec!["raw", "raw fixed"]);

        save_version_with_conn(
            &conn,
            id,
            1,
            "raw fixed, mine",
            SaveVersionMode::Replace,
            42,
        )
        .expect("save");
        set(&conn, id, "transcription_correction", "something else");
        set(&conn, id, "post_processed_correction", "and more");

        let e = get(&conn, id);
        assert_eq!(texts(&e.versions), vec!["raw", "raw fixed, mine"]);
        assert_eq!(
            authors(&e.versions),
            vec![vec![Transcription], vec![User, User]]
        );
    }

    #[test]
    fn storing_a_stack_clears_the_corrections_of_before() {
        let conn = database();
        let id = insert(&conn, "raw", Some("Clean."));
        set(&conn, id, "transcription_correction", "raw fixed");
        set(&conn, id, "post_processed_from_correction", "raw fixed");
        set(&conn, id, "post_processed_correction", "Clean, mine.");
        assert_eq!(
            texts(&get(&conn, id).versions),
            vec!["raw", "raw fixed", "Clean.", "Clean, mine."]
        );

        let e = delete_version_with_conn(&conn, id, 1, None)
            .expect("delete")
            .entry;

        assert_eq!(texts(&e.versions), vec!["raw", "Clean.", "Clean, mine."]);
        for name in [
            "transcription_correction",
            "post_processed_from_correction",
            "post_processed_correction",
        ] {
            assert_eq!(column(&conn, id, name), None, "{name}");
        }
    }

    #[test]
    fn an_unchanged_save_writes_nothing() {
        let conn = database();
        let id = insert(&conn, "raw", Some("Clean."));
        let e = save_version_with_conn(&conn, id, 1, "Clean.", SaveVersionMode::Replace, 42)
            .expect("save");
        assert_eq!(texts(&e.versions), vec!["raw", "Clean."]);
        assert_eq!(stored_column(&conn, id), None);
    }

    #[test]
    fn a_refused_change_changes_nothing() {
        let conn = database();
        let id = insert(&conn, "raw", Some("Clean."));
        for (base, text, mode, code) in [
            (0, "x", SaveVersionMode::Replace, "not_top"),
            (1, " ", SaveVersionMode::New, "blank"),
            (4, "x", SaveVersionMode::Replace, "no_such_version"),
        ] {
            let error =
                save_version_with_conn(&conn, id, base, text, mode, 42).expect_err("refused");
            assert_eq!(error.to_string(), code);
        }
        let alone = insert(&conn, "raw", None);
        let error = delete_version_with_conn(&conn, alone, 0, None).expect_err("refused");
        assert_eq!(error.to_string(), "last_version");
        let error = move_version_with_conn(&conn, id, 0, 5).expect_err("refused");
        assert_eq!(error.to_string(), "no_such_version");
        assert_eq!(stored_column(&conn, id), None);
        assert_eq!(stored_column(&conn, alone), None);
    }

    #[test]
    fn saving_leaves_the_post_processing_mark_as_it_was() {
        let conn = database();
        // Dictated with post-processing that failed: marked, but no ✨.
        let id = insert(&conn, "raw", None);
        set(&conn, id, "post_process_requested", "1");
        let e = save_version_with_conn(&conn, id, 0, "raw fixed", SaveVersionMode::New, 42)
            .expect("save");
        assert!(e.post_process_requested);
        let plain = insert(&conn, "raw", None);
        let e = save_version_with_conn(&conn, plain, 0, "raw fixed", SaveVersionMode::New, 42)
            .expect("save");
        assert!(!e.post_process_requested);
    }

    // ---- Deleting really deletes ---------------------------------------------

    #[test]
    fn deleting_the_transcription_deletes_it_from_handys_column() {
        let conn = database();
        let id = insert(&conn, "raw words", Some("Clean."));

        let e = delete_version_with_conn(&conn, id, 0, None)
            .expect("delete")
            .entry;

        assert_eq!(texts(&e.versions), vec!["Clean."]);
        assert_eq!(stored_stack(&conn, id), e.versions);
        // No transcription is left: the column holds the entry's result.
        assert_eq!(e.transcription_text, "Clean.");
        assert_eq!(
            column(&conn, id, "transcription_text").as_deref(),
            Some("Clean.")
        );
        assert_eq!(entry_text(&e), "Clean.");
    }

    #[test]
    fn deleting_a_post_processing_deletes_it_from_handys_columns() {
        let conn = database();
        let id = insert(&conn, "raw", Some("Clean."));

        let e = delete_version_with_conn(&conn, id, 1, None)
            .expect("delete")
            .entry;

        assert_eq!(texts(&e.versions), vec!["raw"]);
        assert_eq!(e.post_processed_text, None);
        assert_eq!(e.post_process_prompt, None);
        // Nothing post-processed is left: transcribing again doesn't
        // post-process.
        assert!(!e.post_process_requested);
    }

    #[test]
    fn deleting_keeps_the_mark_while_a_post_processing_stays() {
        let conn = database();
        let id = insert(&conn, "raw", Some("Clean."));
        store_post_processing_with_conn(
            &conn,
            id,
            OnTop,
            PostProcessed {
                text: "Cleaner.".into(),
                ..Default::default()
            },
            5,
        )
        .expect("post-process");

        let e = delete_version_with_conn(&conn, id, 2, None)
            .expect("delete")
            .entry;

        assert_eq!(texts(&e.versions), vec!["raw", "Clean."]);
        assert!(e.post_process_requested);
        // Handy's column held the deleted one.
        assert_eq!(e.post_processed_text, None);
        // Deleting a user's version leaves the mark alone.
        let marked = insert(&conn, "raw", None);
        set(&conn, marked, "post_process_requested", "1");
        save_version_with_conn(&conn, marked, 0, "mine", SaveVersionMode::New, 6).expect("save");
        let e = delete_version_with_conn(&conn, marked, 1, None)
            .expect("delete")
            .entry;
        assert!(e.post_process_requested);
    }

    #[test]
    fn moving_the_transcription_keeps_it_the_transcript() {
        let conn = database();
        let id = insert(&conn, "raw", Some("Clean."));

        let e = move_version_with_conn(&conn, id, 0, 1).expect("move");

        assert_eq!(texts(&e.versions), vec!["Clean.", "raw"]);
        assert_eq!(entry_text(&e), "raw");
        assert_eq!(e.transcription_text, "raw");
        assert_eq!(e.post_processed_text.as_deref(), Some("Clean."));
        assert!(e.post_process_requested);
    }

    #[test]
    fn a_move_to_its_place_writes_nothing() {
        let conn = database();
        let id = insert(&conn, "raw", Some("Clean."));
        let e = move_version_with_conn(&conn, id, 1, 1).expect("move");
        assert_eq!(texts(&e.versions), vec!["raw", "Clean."]);
        assert_eq!(stored_column(&conn, id), None);
    }

    // ---- Post-processing and transcribing again --------------------------

    #[test]
    fn a_post_processing_from_history_becomes_a_version() {
        let conn = database();
        let id = insert(&conn, "raw words", None);
        assert!(!get(&conn, id).post_process_requested);

        let stored = store_post_processing_with_conn(
            &conn,
            id,
            OnTop,
            PostProcessed {
                text: "Clean words.".into(),
                prompt: Some("Fix the grammar".into()),
                prompt_name: Some("Grammar".into()),
                spoken_instruction: false,
                ..Default::default()
            },
            77,
        )
        .expect("store");

        assert!(!stored.unchanged);
        let e = stored.entry;
        assert_eq!(e.transcription_text, "raw words");
        assert_eq!(texts(&e.versions), vec!["raw words", "Clean words."]);
        assert_eq!(
            e.versions[1].steps,
            vec![VersionStep {
                by: Ai,
                at: Some(77),
                prompt_name: Some("Grammar".into()),
                model: None,
                spoken_instruction: false,
                prompts: Vec::new(),
                profile: None,
                provider: None,
                instruction: None,
                selection: None,
                request: None,
                server: None,
                text_pieces: 0,
                added_later: true,
                took_ms: None,
                replaced: None,
            }]
        );
        assert_eq!(e.post_processed_text.as_deref(), Some("Clean words."));
        assert_eq!(e.post_process_prompt.as_deref(), Some("Fix the grammar"));
        assert!(e.post_process_requested);
        assert_eq!(get(&conn, id).versions, e.versions);
    }

    // DanyWhere (user, 2026-11-29): a version keeps what made it, so History
    // can show it after the prompt changed or went.
    #[test]
    fn a_post_processing_from_history_keeps_what_made_it() {
        let conn = database();
        let id = insert(&conn, "raw words", None);

        let e = store_post_processing_with_conn(
            &conn,
            id,
            OnTop,
            PostProcessed {
                text: "Clean words.".into(),
                prompt_name: Some("Grammar + Formal".into()),
                details: details(),
                ..Default::default()
            },
            77,
        )
        .expect("store")
        .entry;

        let step = &e.versions[1].steps[0];
        assert_eq!(step.prompt_name.as_deref(), Some("Grammar + Formal"));
        assert_eq!(step.prompts, details().prompts);
        assert_eq!(step.profile, details().profile);
        assert_eq!(step.provider.as_deref(), Some("anthropic"));
        assert_eq!(step.model.as_deref(), Some("claude-sonnet-4-5"));
        assert_eq!(
            step.instruction.as_deref(),
            Some("translate it into English")
        );
        // Typed, not the entry's spoken one.
        assert!(!step.spoken_instruction);
        assert_eq!(get(&conn, id).versions, e.versions);
    }

    #[test]
    fn transcribing_again_keeps_what_made_its_post_processing() {
        let conn = database();
        let id = insert(&conn, "raw", None);
        let mut new = new_transcription("new words", Some("New words."));
        if let Some(post_processed) = new.post_processed.as_mut() {
            post_processed.details = details();
        }

        let e = add_transcription_with_conn(&conn, id, new, LATER).expect("transcribe again");

        let top = e.versions.last().expect("a top version");
        assert_eq!(top.steps[0].prompts, details().prompts);
        assert_eq!(top.steps[0].profile, details().profile);
        assert_eq!(top.steps[0].model.as_deref(), Some("claude-sonnet-4-5"));
        // The transcription under it keeps its own model, none here.
        let below = &e.versions[e.versions.len() - 2];
        assert!(below.made_by(Transcription));
        assert_eq!(below.steps[0].model, None);
        assert!(below.steps[0].prompts.is_empty());
        assert_eq!(get(&conn, id).versions, e.versions);
    }

    #[test]
    fn a_post_processing_equal_to_the_top_says_it_added_nothing() {
        let conn = database();
        let id = insert(&conn, "raw words", Some("Clean words."));
        let before = get(&conn, id).versions;

        let stored = store_post_processing_with_conn(
            &conn,
            id,
            OnTop,
            PostProcessed {
                text: " Clean words. ".into(),
                ..Default::default()
            },
            78,
        )
        .expect("store");

        assert!(stored.unchanged);
        assert_eq!(stored.entry.versions, before);
        assert_eq!(get(&conn, id).versions, before);
        // A result below the top still goes on top.
        let stored = store_post_processing_with_conn(
            &conn,
            id,
            OnTop,
            PostProcessed {
                text: "raw words".into(),
                ..Default::default()
            },
            79,
        )
        .expect("store");
        assert!(!stored.unchanged);
        assert_eq!(
            texts(&stored.entry.versions),
            vec!["raw words", "Clean words.", "raw words"]
        );
    }

    /// DanyWhere: the provider gave the top's text back: no version came,
    /// and History says so, but whom the request went to stays said.
    #[test]
    fn a_post_processing_equal_to_the_top_keeps_its_request() {
        let conn = database();
        let id = insert(&conn, "raw words", Some("Clean words."));
        let before = texts(&get(&conn, id).versions)
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<_>>();

        let stored = store_post_processing_with_conn(
            &conn,
            id,
            OnTop,
            PostProcessed {
                text: "Clean words.".into(),
                details: danywhere_core::history_versions::AiStepDetails {
                    provider: Some("anthropic".into()),
                    ..Default::default()
                },
                ..Default::default()
            },
            78,
        )
        .expect("store");

        assert!(stored.unchanged);
        assert_eq!(texts(&stored.entry.versions), before);
        let top = stored.entry.versions.last().expect("the top");
        let kept = top.steps[0].replaced.as_deref().expect("kept");
        assert_eq!(kept.provider.as_deref(), Some("anthropic"));
        assert!(kept.added_later);
        assert_eq!(get(&conn, id).versions, stored.entry.versions);
    }

    #[test]
    fn the_redo_for_another_application_is_stored_in_place_of_the_dictations() {
        let conn = database();
        let id = insert(&conn, "raw", Some("Clean."));
        let own = get(&conn, id).versions[1].steps[0].clone();
        let redone = store_post_processing_with_conn(
            &conn,
            id,
            InPlaceOfAiTop,
            PostProcessed {
                text: "Again.".into(),
                ..Default::default()
            },
            6,
        )
        .expect("redo")
        .entry;
        assert_eq!(texts(&redone.versions), vec!["raw", "Again."]);
        assert_eq!(
            redone.versions[1].steps,
            vec![VersionStep {
                added_later: true,
                took_ms: None,
                // DanyWhere: where the dictation's own request went stays.
                replaced: Some(Box::new(own)),
                ..step(Ai, 6)
            }]
        );
        assert_eq!(redone.post_processed_text.as_deref(), Some("Again."));
        assert_eq!(get(&conn, id).versions, redone.versions);
    }

    fn new_transcription(text: &str, post_processed: Option<&str>) -> NewTranscription {
        NewTranscription {
            text: text.into(),
            language: Some(LanguageDecision {
                language: Some("de".into()),
                source: LanguageSource::Detected,
            }),
            post_processed: post_processed.map(|text| PostProcessed {
                text: text.into(),
                prompt: Some("Fix it again".into()),
                prompt_name: Some("Again".into()),
                spoken_instruction: false,
                ..Default::default()
            }),
            post_process_requested: post_processed.is_some(),
            model: None,
            spoken_instruction: None,
            instruction_applied: false,
            server: None,
        }
    }

    /// A time after the entries' (made at second 1).
    const LATER: i64 = 1_800_000_000_000;

    // DanyWhere: History's wand, a transcription again with
    // post-processing, a file's transcription and the redo for another
    // application's profile set the mark `post_process_requested`; the
    // entry keeps whether the dictation itself asked for post-processing,
    // which History's line "Sent" reads (`own_post_process_requested`).
    #[test]
    fn the_dictations_own_ask_is_kept_once_history_changes_the_mark() {
        let conn = database();
        let local = || PostProcessed {
            text: "Clean.".into(),
            ..Default::default()
        };
        // Nothing changed it yet: the mark is all there is.
        let untouched = insert(&conn, "raw", None);
        assert_eq!(get(&conn, untouched).own_post_process_requested, None);

        // The wand, and the redo in place of the top, on a dictation that
        // didn't ask.
        for target in [OnTop, InPlaceOfAiTop] {
            let id = insert(&conn, "raw", None);
            let e = store_post_processing_with_conn(&conn, id, target, local(), 5)
                .expect("store")
                .entry;
            assert!(e.post_process_requested, "{target:?}");
            assert_eq!(e.own_post_process_requested, Some(false), "{target:?}");
            // A second one keeps what the dictation did.
            let e = store_post_processing_with_conn(&conn, id, OnTop, local(), 6)
                .expect("store")
                .entry;
            assert_eq!(e.own_post_process_requested, Some(false), "{target:?}");
        }

        // A transcription again with post-processing, and a file's (saved
        // empty, then transcribed as a job of History's).
        for transcript in ["raw", ""] {
            let id = insert(&conn, transcript, None);
            let e = add_transcription_with_conn(
                &conn,
                id,
                new_transcription("raw again", Some("Clean again.")),
                7,
            )
            .expect("add");
            assert!(e.post_process_requested, "{transcript:?}");
            assert_eq!(e.own_post_process_requested, Some(false), "{transcript:?}");
        }

        // A dictation that asked (one of 0.9.0 too) keeps that it did.
        let asked = insert(&conn, "raw", Some("Clean."));
        let e = store_post_processing_with_conn(&conn, asked, OnTop, local(), 8)
            .expect("store")
            .entry;
        assert_eq!(e.own_post_process_requested, Some(true));

        // Saving or moving a version changes no mark and keeps nothing.
        let saved = insert(&conn, "raw", Some("Clean."));
        let e =
            save_version_with_conn(&conn, saved, 0, "mine", SaveVersionMode::New, 9).expect("save");
        assert_eq!(e.own_post_process_requested, None);
    }

    // DanyWhere: the redo for another application's profile that
    // transcribes again starts the stack anew (`update_transcription`); the
    // entry keeps whether the dictation itself asked for post-processing,
    // and where the dictation's own request went, without its texts.
    #[test]
    fn the_redo_that_transcribes_again_keeps_the_dictations_own_ask_and_request() {
        let conn = database();
        let redo = |id: i64, post_processed: Option<&str>| {
            HistoryManager::update_transcription_with_conn(
                &conn,
                id,
                "new words".into(),
                post_processed.map(str::to_string),
                None,
                danywhere_core::history_entry::TranscribedWith::default(),
                true,
            )
            .expect("transcribe again")
        };

        // A dictation that didn't ask, redone with a post-processing that
        // gave no text: it still didn't ask.
        let never = insert(&conn, "raw", None);
        let e = redo(never, None);
        assert!(e.post_process_requested);
        assert_eq!(e.own_post_process_requested, Some(false));

        // A dictation whose own request went to Anthropic.
        let own = insert(&conn, "raw", None);
        let mut step = VersionStep::new(Ai, Some(5));
        step.provider = Some("anthropic".into());
        step.model = Some("claude-fable-5-2".into());
        step.instruction = Some("formeller".into());
        step.request = Some(SentRequest {
            system: Some("system words".into()),
            user: "the dictation's words".into(),
            context_entry_ids: vec![3],
        });
        let stack = vec![
            HistoryVersion::transcribed("raw", Some(1)),
            HistoryVersion {
                text: "Clean.".into(),
                steps: vec![step],
            },
        ];
        conn.execute(
            "UPDATE transcription_history SET versions = ?1, post_process_requested = 1
             WHERE id = ?2",
            params![stored_json(&stack).expect("json"), own],
        )
        .expect("store the dictation's stack");
        for (post_processed, ai_steps) in [(None, 0), (Some("New words."), 1)] {
            let e = redo(own, post_processed);
            assert_eq!(e.own_post_process_requested, Some(true));
            let steps: Vec<&VersionStep> = e
                .versions
                .iter()
                .flat_map(|version| version.steps.iter())
                .collect();
            let kept: Vec<&VersionStep> = steps
                .iter()
                .filter_map(|step| step.replaced.as_deref())
                .collect();
            assert_eq!(kept.len(), 1, "{post_processed:?}");
            assert_eq!(kept[0].provider.as_deref(), Some("anthropic"));
            assert_eq!(kept[0].instruction, None);
            let request = kept[0].request.as_ref().expect("what went along");
            assert_eq!(
                (request.system.as_deref(), request.user.as_str()),
                (None, "")
            );
            // The redo's own post-processing is History's, not the
            // dictation's.
            let redone: Vec<&&VersionStep> = steps.iter().filter(|s| s.by == Ai).collect();
            assert_eq!(redone.len(), ai_steps);
            assert!(redone.iter().all(|step| step.added_later));
            let column = stored_column(&conn, own).expect("stored");
            assert!(!column.contains("dictation's words"), "{column}");
            assert!(!column.contains("system words"), "{column}");
            assert!(!column.contains("formeller"), "{column}");
        }
    }

    // ---- The spoken instruction (DanyWhere, F6 ii) ----------------------

    fn set_instruction(conn: &Connection, id: i64, text: &str) {
        conn.execute(
            "UPDATE transcription_history SET spoken_instruction = ?1 WHERE id = ?2",
            params![text, id],
        )
        .expect("set the instruction");
    }

    #[test]
    fn transcribing_again_stores_the_instruction_heard_again() {
        let conn = database();
        let id = insert(&conn, "raw", None);
        set_instruction(&conn, id, "translate it into Polsh");

        let e = add_transcription_with_conn(
            &conn,
            id,
            NewTranscription {
                spoken_instruction: Some("translate it into Polish".into()),
                ..new_transcription("new words", None)
            },
            LATER,
        )
        .expect("transcribe again");

        assert_eq!(
            e.spoken_instruction.as_deref(),
            Some("translate it into Polish")
        );
        assert_eq!(
            get(&conn, id).spoken_instruction.as_deref(),
            Some("translate it into Polish")
        );
    }

    #[test]
    fn transcribing_again_without_hearing_the_instruction_keeps_it() {
        let conn = database();
        let id = insert(&conn, "raw", None);
        set_instruction(&conn, id, "make it formal");

        let e = add_transcription_with_conn(&conn, id, new_transcription("new", None), LATER)
            .expect("transcribe again");

        assert_eq!(e.spoken_instruction.as_deref(), Some("make it formal"));
    }

    #[test]
    fn a_post_processing_with_the_instruction_says_so_on_its_step() {
        let conn = database();
        let id = insert(&conn, "raw", None);
        set_instruction(&conn, id, "translate it into Polish");

        let e = add_transcription_with_conn(
            &conn,
            id,
            NewTranscription {
                instruction_applied: true,
                ..new_transcription("new words", Some("Nowe słowa."))
            },
            LATER,
        )
        .expect("transcribe again");

        let top = e.versions.last().expect("a top version");
        assert_eq!(top.text, "Nowe słowa.");
        assert!(top.steps[0].spoken_instruction);
        // The transcription under it ran without one.
        assert!(!e.versions[e.versions.len() - 2].steps[0].spoken_instruction);
        assert_eq!(get(&conn, id).versions, e.versions);
    }

    /// DanyWhere (strand Z1): the wand, or a redo, with the entry's spoken
    /// instruction.
    #[test]
    fn a_post_processing_from_history_with_the_instruction_says_so_on_its_step() {
        let conn = database();
        let id = insert(&conn, "raw words", None);
        set_instruction(&conn, id, "translate it into Polish");
        let with = store_post_processing_with_conn(
            &conn,
            id,
            PostProcessTarget::OnTop,
            PostProcessed {
                text: "Surowe słowa.".into(),
                spoken_instruction: true,
                ..Default::default()
            },
            80,
        )
        .expect("store");
        assert!(with.entry.versions[1].steps[0].spoken_instruction);
        let without = store_post_processing_with_conn(
            &conn,
            id,
            PostProcessTarget::OnTop,
            PostProcessed {
                text: "Raw words.".into(),
                ..Default::default()
            },
            81,
        )
        .expect("store");
        assert!(!without.entry.versions[2].steps[0].spoken_instruction);
        assert_eq!(get(&conn, id).versions, without.entry.versions);
    }

    /// DanyWhere (strand Z1): an entry made of an instruction alone (F5 i)
    /// has no text to transcribe again; its post-processing goes on top.
    #[test]
    fn transcribing_again_without_text_puts_its_post_processing_on_top() {
        let conn = database();
        let id = insert(&conn, "", Some("A polite no."));
        set_instruction(&conn, id, "write a polite no");
        let before = get(&conn, id).versions;

        let e = add_transcription_with_conn(
            &conn,
            id,
            NewTranscription {
                instruction_applied: true,
                ..new_transcription("", Some("A polite no, again."))
            },
            LATER,
        )
        .expect("transcribe again");

        let top = e.versions.last().expect("a top version");
        assert_eq!(top.text, "A polite no, again.");
        assert!(top.steps[0].spoken_instruction);
        assert!(
            e.versions[..e.versions.len() - 1]
                .iter()
                .any(|version| version.text == "A polite no."),
            "the version before stays: {:?} from {:?}",
            e.versions,
            before
        );
        // Without a post-processing there is nothing to add.
        assert!(
            add_transcription_with_conn(&conn, id, new_transcription("", None), LATER).is_err()
        );
    }

    #[test]
    fn transcribing_again_puts_the_new_transcription_on_top() {
        let conn = database();
        let id = insert(&conn, "raw", Some("Clean."));
        save_version_with_conn(&conn, id, 1, "Clean, mine.", SaveVersionMode::New, 42)
            .expect("save");

        let e = add_transcription_with_conn(
            &conn,
            id,
            new_transcription("new words", Some("New words.")),
            LATER,
        )
        .expect("transcribe again");

        assert_eq!(
            texts(&e.versions),
            vec!["raw", "Clean.", "Clean, mine.", "new words", "New words."]
        );
        assert_eq!(
            e.versions[3].steps,
            vec![VersionStep::new(Transcription, Some(LATER))]
        );
        assert_eq!(e.versions[4].steps[0].prompt_name.as_deref(), Some("Again"));
        assert_eq!(e.transcription_text, "new words");
        assert_eq!(e.post_processed_text.as_deref(), Some("New words."));
        assert_eq!(e.post_process_prompt.as_deref(), Some("Fix it again"));
        assert_eq!(e.language.as_deref(), Some("de"));
        assert_eq!(e.language_source, Some(LanguageSource::Detected));
        assert!(e.post_process_requested);
        assert_eq!(get(&conn, id).versions, e.versions);
    }

    #[test]
    fn transcribing_again_without_post_processing_adds_only_the_transcription() {
        let conn = database();
        let id = insert(&conn, "raw", Some("Clean."));

        let e = add_transcription_with_conn(&conn, id, new_transcription("new", None), LATER)
            .expect("transcribe again");

        assert_eq!(texts(&e.versions), vec!["raw", "Clean.", "new"]);
        assert_eq!(e.transcription_text, "new");
        // The old post-processing is still there.
        assert_eq!(e.post_processed_text.as_deref(), Some("Clean."));
        assert!(!e.post_process_requested);
    }

    #[test]
    fn a_first_transcription_takes_the_place_of_the_empty_one() {
        let conn = database();
        let id = insert(&conn, "", None);
        let e = add_transcription_with_conn(&conn, id, new_transcription("words", None), 77)
            .expect("transcribe");
        assert_eq!(texts(&e.versions), vec!["words"]);
        assert_eq!(e.transcription_text, "words");
    }

    #[test]
    fn the_same_transcription_again_adds_nothing() {
        let conn = database();
        let id = insert(&conn, "raw", None);
        let e = add_transcription_with_conn(&conn, id, new_transcription("raw", None), 77)
            .expect("transcribe again");
        assert_eq!(texts(&e.versions), vec!["raw"]);
        assert_eq!(e.language.as_deref(), Some("de"));
    }

    #[test]
    fn the_redo_for_another_application_starts_the_stack_anew() {
        let conn = database();
        let id = insert(&conn, "raw", Some("Clean."));
        move_version_with_conn(&conn, id, 0, 1).expect("move");

        HistoryManager::update_transcription_with_conn(
            &conn,
            id,
            "new words".into(),
            Some("New words.".into()),
            None,
            danywhere_core::history_entry::TranscribedWith::default(),
            true,
        )
        .expect("transcribe again");

        let e = get(&conn, id);
        assert_eq!(texts(&e.versions), vec!["new words", "New words."]);
        assert_eq!(stored_column(&conn, id), None);
    }

    // DanyWhere: what a DanyWhere server had to do with a transcription
    // (`VersionStep::server`).
    #[test]
    fn transcribing_again_stores_what_the_server_had_to_do_with_it() {
        let conn = database();
        let id = insert(&conn, "raw", None);
        let part = StepServer::here(Some("trooper-frankfurt".into()), ServerPart::Failed, true);

        let e = add_transcription_with_conn(
            &conn,
            id,
            NewTranscription {
                server: Some(part.clone()),
                ..new_transcription("new words", None)
            },
            LATER,
        )
        .expect("transcribe again");

        assert_eq!(texts(&e.versions), vec!["raw", "new words"]);
        assert_eq!(e.versions[0].steps[0].server, None);
        assert_eq!(e.versions[1].steps[0].server, Some(part));
        assert_eq!(stored_stack(&conn, id), e.versions);
    }

    #[test]
    fn a_missing_entry_fails() {
        let conn = database();
        assert!(save_version_with_conn(&conn, 42, 0, "x", SaveVersionMode::New, 1).is_err());
        assert!(delete_version_with_conn(&conn, 42, 0, None).is_err());
        assert!(move_version_with_conn(&conn, 42, 0, 1).is_err());
        assert!(
            store_post_processing_with_conn(&conn, 42, OnTop, PostProcessed::default(), 1).is_err()
        );
        assert!(add_transcription_with_conn(&conn, 42, new_transcription("x", None), 1).is_err());
    }
}

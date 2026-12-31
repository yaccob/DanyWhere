//! DanyWhere: what an entry keeps of its dictation's making and delivery
//! (`danywhere_core::dictation_record`, V6 of the sidecar note
//! `qa/2026-12-06_0515_verlauf-angaben-einheitlich.md`), its columns and
//! their reading and writing.
//!
//! Nullable TEXT columns added outside the migrations
//! (`history::ADDED_COLUMNS`), so released builds still open the database
//! and never see them: `dictation_profile` (JSON: id, name),
//! `dictation_end` (JSON: id, name, shortcut), `post_process_failure` (the
//! failure's notice detail), `delivered` (JSON: way, paste method, app,
//! text, "Append" text, time) and `failed_requests` (JSON: a list of the
//! post-processings' requests that gave no text, whom each was for and
//! whether it reached them, `danywhere_core::failed_request`; no text, key
//! or address), and `server_needed` (why the server didn't write the text
//! of a dictation whose model has no files here: the reason's id,
//! `danywhere_core::server_dictation::ServerNeeded::id`, never words; a
//! kind this build doesn't know reads as unknown; cleared once the entry
//! is transcribed), and `failed_step` (its last post-processing that gave
//! no text, `failed_step_history`), and `not_transcribed` ("1" while no
//! transcription of its recording has ended, else NULL, as for an entry from
//! before it was kept; cleared once one ended). The profile, the end, the failure, the reason and the
//! dictation's failed request are written with the entry; the delivery once the text
//! went ([`record_entry_delivered`]); a failed request of History's once
//! it ended ([`add_failed_request`]). An entry whose failure was kept
//! before `failed_requests` was reads as what the failure's reason tells
//! (`FailedRequest::inferred`). History's search looks into the profile
//! alone, by its id, for its choice "Profile" (`history_query`), and into
//! none of the others.

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

use crate::history::HistoryManager;
use danywhere_core::dictation_record::{DictationRecord, RecordedDelivery};
use danywhere_core::failed_request::FailedRequest;
use danywhere_core::server_dictation::ServerNeeded;

/// The column with the profile the dictation ended with.
pub const PROFILE_COLUMN: &str = "dictation_profile";
/// The column with the end it took.
pub const END_COLUMN: &str = "dictation_end";
/// The column with why its post-processing failed.
pub const FAILURE_COLUMN: &str = "post_process_failure";
/// The column with how and where its text went.
pub const DELIVERED_COLUMN: &str = "delivered";
/// The column with its post-processings' requests that gave no text.
pub const FAILED_REQUESTS_COLUMN: &str = "failed_requests";
/// The column with why the server didn't write its text: the reason's id
/// (`ServerNeeded::id`), until the entry is transcribed.
pub const SERVER_NEEDED_COLUMN: &str = "server_needed";

/// The column with whether no transcription of its recording has ended yet:
/// "1" or NULL.
pub const NOT_TRANSCRIBED_COLUMN: &str = "not_transcribed";

/// An entry's record from its row (`HistoryManager::map_history_entry`);
/// `None` when nothing is recorded. A part this build can't read is left
/// out, with a log line. `server_was_set`: the entry's steps name a server,
/// so one was set when it was made (`FailedRequest::inferred`).
pub fn record_from_row(
    row: &rusqlite::Row<'_>,
    server_was_set: bool,
) -> rusqlite::Result<Option<DictationRecord>> {
    fn part<T: serde::de::DeserializeOwned>(
        row: &rusqlite::Row<'_>,
        column: &str,
    ) -> rusqlite::Result<Option<T>> {
        let Some(json) = row.get::<_, Option<String>>(column)? else {
            return Ok(None);
        };
        match serde_json::from_str(&json) {
            Ok(value) => Ok(Some(value)),
            Err(e) => {
                log::warn!("Can't read an entry's {column} ({e}); leaving it out");
                Ok(None)
            }
        }
    }
    let post_process_failure: Option<String> = row.get(FAILURE_COLUMN)?;
    let failed_requests = match part(row, FAILED_REQUESTS_COLUMN)? {
        Some(requests) => requests,
        None => kept_before(
            post_process_failure.as_deref(),
            row.get("timestamp")?,
            server_was_set,
        ),
    };
    let record = DictationRecord {
        profile: part(row, PROFILE_COLUMN)?,
        end: part(row, END_COLUMN)?,
        post_process_failure,
        delivered: part(row, DELIVERED_COLUMN)?,
        failed_requests,
        server_needed: row
            .get::<_, Option<String>>(SERVER_NEEDED_COLUMN)?
            .as_deref()
            .map(ServerNeeded::from_id),
        failed_step: part(row, crate::failed_step_history::FAILED_STEP_COLUMN)?,
        not_transcribed: row
            .get::<_, Option<String>>(NOT_TRANSCRIBED_COLUMN)?
            .is_some(),
    };
    Ok((!record.is_empty()).then_some(record))
}

/// The failed request of an entry whose `failure` was kept before its
/// requests were (0.9.2 to 0.10.1), at the entry's `timestamp`: what the
/// failure's reason tells, over a server where `server_was_set`; none
/// without a failure.
fn kept_before(failure: Option<&str>, timestamp: i64, server_was_set: bool) -> Vec<FailedRequest> {
    failure
        .map(|detail| FailedRequest::inferred(detail, timestamp, server_was_set))
        .into_iter()
        .collect()
}

/// Adds `request`, a post-processing of entry `id` that gave no text, to
/// its failed requests, in one transaction that holds the database from
/// the read to the write, so two that end at once both stay. An entry from
/// before they were kept keeps what its failure tells first. A list this
/// build can't read (a later build's) is left as it is, without this one.
/// An entry a clearing hides now, its trash can too, says it once it is back.
pub fn add_failed_request(conn: &Connection, id: i64, request: &FailedRequest) -> Result<()> {
    let transaction =
        rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?;
    let table = crate::history_clear::table_of(&transaction, id)?;
    let stored: Option<String> = transaction
        .query_row(
            &format!("SELECT {FAILED_REQUESTS_COLUMN} FROM {table} WHERE id = ?1"),
            params![id],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    let mut requests = match stored.as_deref() {
        Some(json) => match serde_json::from_str::<Vec<FailedRequest>>(json) {
            Ok(requests) => requests,
            Err(e) => {
                log::warn!(
                    "Can't read an entry's {FAILED_REQUESTS_COLUMN} ({e}); leaving it as it is"
                );
                return Ok(());
            }
        },
        // What reading the entry tells of a failure kept before.
        None => HistoryManager::entry_in(&transaction, table, id)?
            .ok_or_else(|| crate::history::entry_gone(id))?
            .dictation
            .map(|record| record.failed_requests)
            .unwrap_or_default(),
    };
    requests.push(request.clone());
    transaction.execute(
        &format!("UPDATE {table} SET {FAILED_REQUESTS_COLUMN} = ?1 WHERE id = ?2"),
        params![serde_json::to_string(&requests)?, id],
    )?;
    transaction.commit()?;
    Ok(())
}

/// Stores `record` with entry `id`: each part it has, leaving the others as
/// they are.
pub fn record_entry_made(conn: &Connection, id: i64, record: &DictationRecord) -> Result<()> {
    let profile = record
        .profile
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    let end = record.end.as_ref().map(serde_json::to_string).transpose()?;
    let delivered = record
        .delivered
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    let failed_requests = (!record.failed_requests.is_empty())
        .then(|| serde_json::to_string(&record.failed_requests))
        .transpose()?;
    let failed_step = record
        .failed_step
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    let failed_step_column = crate::failed_step_history::FAILED_STEP_COLUMN;
    conn.execute(
        &format!(
            "UPDATE transcription_history SET \
             {PROFILE_COLUMN} = COALESCE(?1, {PROFILE_COLUMN}), \
             {END_COLUMN} = COALESCE(?2, {END_COLUMN}), \
             {FAILURE_COLUMN} = COALESCE(?3, {FAILURE_COLUMN}), \
             {DELIVERED_COLUMN} = COALESCE(?4, {DELIVERED_COLUMN}), \
             {FAILED_REQUESTS_COLUMN} = COALESCE(?5, {FAILED_REQUESTS_COLUMN}), \
             {SERVER_NEEDED_COLUMN} = COALESCE(?6, {SERVER_NEEDED_COLUMN}), \
             {failed_step_column} = COALESCE(?7, {failed_step_column}), \
             {NOT_TRANSCRIBED_COLUMN} = COALESCE(?8, {NOT_TRANSCRIBED_COLUMN}) \
             WHERE id = ?9"
        ),
        params![
            profile,
            end,
            record.post_process_failure,
            delivered,
            failed_requests,
            record.server_needed.map(|reason| reason.id()),
            failed_step,
            record.not_transcribed.then_some("1"),
            id
        ],
    )?;
    Ok(())
}

/// Forgets why entry `id` had no text, once it has one: why the server
/// didn't write it, and that no transcription of it had ended; part of the
/// caller's transaction where it has one.
pub fn forget_why_without_text(conn: &Connection, id: i64) -> Result<()> {
    conn.execute(
        &format!(
            "UPDATE transcription_history SET {SERVER_NEEDED_COLUMN} = NULL, \
             {NOT_TRANSCRIBED_COLUMN} = NULL WHERE id = ?1"
        ),
        params![id],
    )?;
    Ok(())
}

/// Keeps that a transcription of entry `id` was tried; whether that changed
/// what the entry says.
pub fn transcription_tried(conn: &Connection, id: i64) -> Result<bool> {
    let changed = conn.execute(
        &format!(
            "UPDATE transcription_history SET {NOT_TRANSCRIBED_COLUMN} = NULL \
             WHERE id = ?1 AND {NOT_TRANSCRIBED_COLUMN} IS NOT NULL"
        ),
        params![id],
    )?;
    Ok(changed > 0)
}

/// Keeps why the server didn't write entry `id`'s text as `reason` says,
/// in the place of what was kept before; `None` forgets it.
pub fn keep_server_needed(conn: &Connection, id: i64, reason: Option<ServerNeeded>) -> Result<()> {
    conn.execute(
        &format!("UPDATE transcription_history SET {SERVER_NEEDED_COLUMN} = ?1 WHERE id = ?2"),
        params![reason.map(|reason| reason.id()), id],
    )?;
    Ok(())
}

/// Stores how and where entry `id`'s text went.
pub fn record_entry_delivered(
    conn: &Connection,
    id: i64,
    delivered: &RecordedDelivery,
) -> Result<()> {
    conn.execute(
        &format!("UPDATE transcription_history SET {DELIVERED_COLUMN} = ?1 WHERE id = ?2"),
        params![serde_json::to_string(delivered)?, id],
    )?;
    Ok(())
}

impl HistoryManager {
    /// See [`add_failed_request`]; tells the frontend about the entry.
    pub fn add_failed_request(&self, id: i64, request: &FailedRequest) -> Result<()> {
        let entry = self.write(|conn| {
            add_failed_request(conn, id, request)?;
            Ok(HistoryManager::entry_if_there(conn, id)?)
        })?;
        if let Some(entry) = &entry {
            self.emit_entry(entry);
        }
        Ok(())
    }

    /// See [`keep_server_needed`]; tells the frontend about the entry.
    pub fn keep_server_needed(&self, id: i64, reason: Option<ServerNeeded>) -> Result<()> {
        let entry = self.write(|conn| {
            keep_server_needed(conn, id, reason)?;
            HistoryManager::entry_with_conn(conn, id)
        })?;
        self.emit_entry(&entry);
        Ok(())
    }

    /// See [`transcription_tried`]; tells the frontend about an entry that
    /// said otherwise.
    pub fn transcription_tried(&self, id: i64) -> Result<()> {
        let changed = self.write(|conn| {
            transcription_tried(conn, id)?
                .then(|| HistoryManager::entry_with_conn(conn, id))
                .transpose()
        })?;
        if let Some(entry) = changed {
            self.emit_entry(&entry);
        }
        Ok(())
    }

    /// See [`record_entry_delivered`]; tells the frontend about the entry.
    pub fn record_entry_delivered(&self, id: i64, delivered: &RecordedDelivery) -> Result<()> {
        let entry = self.write(|conn| {
            record_entry_delivered(conn, id, delivered)?;
            HistoryManager::entry_with_conn(conn, id)
        })?;
        self.emit_entry(&entry);
        Ok(())
    }

    /// [`record_entry_delivered`] without telling the frontend, for the
    /// dictation tests' fakes, whose events follow the flow's.
    #[cfg(any(test, feature = "test-support"))]
    pub fn record_entry_delivered_quietly(
        &self,
        id: i64,
        delivered: &RecordedDelivery,
    ) -> Result<()> {
        self.write(|conn| record_entry_delivered(conn, id, delivered))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::dictation_record::{DeliveryWay, RecordedEnd};
    use danywhere_core::failed_request::{ProviderReached, Reached, ServerReached};
    use danywhere_core::history_versions::StepProfile;
    use danywhere_core::server_dictation::ServerNeeded;
    use danywhere_core::settings::PasteMethod;

    fn database() -> Connection {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        HistoryManager::apply_migrations(&mut conn).expect("migrate");
        conn
    }

    fn insert(conn: &Connection, text: &str) -> i64 {
        conn.execute(
            "INSERT INTO transcription_history (
                file_name, timestamp, saved, title, transcription_text
            ) VALUES ('a.opus', 1, 0, 't', ?1)",
            params![text],
        )
        .expect("insert entry");
        conn.last_insert_rowid()
    }

    fn made() -> DictationRecord {
        DictationRecord {
            profile: Some(StepProfile {
                id: "profile_1795300000001".to_string(),
                name: "Arbeit".to_string(),
            }),
            end: Some(RecordedEnd {
                id: "end_1795307930035".to_string(),
                name: String::new(),
                shortcut: "ctrl+space".to_string(),
                prompt_id: String::new(),
                ended_through: None,
            }),
            post_process_failure: Some(r#"{"reason":"timeout","seconds":30}"#.to_string()),
            delivered: None,
            failed_requests: vec![FailedRequest {
                provider: Some(ProviderReached {
                    id: "anthropic".to_string(),
                    model: Some("claude-fable-5-2".to_string()),
                    reached: Reached::Maybe,
                    through_server: false,
                }),
                ..FailedRequest::new(1_795_300_030)
            }],
            server_needed: None,
            failed_step: None,
            not_transcribed: false,
        }
    }

    fn pasted() -> RecordedDelivery {
        RecordedDelivery {
            way: DeliveryWay::Pasted,
            paste_method: Some(PasteMethod::CtrlV),
            app_name: Some("iTerm2".to_string()),
            text: "Übergib das Nachsehen bitte an die Koordinatorin".to_string(),
            append_text: "{enter}".to_string(),
            at: 1_795_300_035,
        }
    }

    #[test]
    fn an_old_database_gets_the_columns_and_its_entries_have_no_record() {
        let conn = database();
        for column in [
            PROFILE_COLUMN,
            END_COLUMN,
            FAILURE_COLUMN,
            DELIVERED_COLUMN,
            FAILED_REQUESTS_COLUMN,
            NOT_TRANSCRIBED_COLUMN,
        ] {
            let found: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('transcription_history') WHERE name = ?1",
                    [column],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(found, "{column}");
        }
        let id = insert(&conn, "eins");
        let entry = HistoryManager::entry_with_conn(&conn, id).expect("entry");
        assert_eq!(entry.dictation, None);
    }

    #[test]
    fn an_entry_reads_its_record_back_part_by_part() {
        let conn = database();
        let id = insert(&conn, "Übergib das Nachsehen bitte an die Koordinatorin");
        record_entry_made(&conn, id, &made()).expect("record");
        let entry = HistoryManager::entry_with_conn(&conn, id).expect("entry");
        assert_eq!(entry.dictation, Some(made()));
        // The delivery comes later and keeps the rest.
        record_entry_delivered(&conn, id, &pasted()).expect("delivered");
        let entry = HistoryManager::entry_with_conn(&conn, id).expect("entry");
        assert_eq!(
            entry.dictation,
            Some(DictationRecord {
                delivered: Some(pasted()),
                ..made()
            })
        );
        // A record without a part leaves that part as it is.
        record_entry_made(&conn, id, &DictationRecord::default()).expect("record");
        let entry = HistoryManager::entry_with_conn(&conn, id).expect("entry");
        assert_eq!(entry.dictation.unwrap().delivered, Some(pasted()));
    }

    #[test]
    fn a_part_this_build_cannot_read_is_left_out() {
        let conn = database();
        let id = insert(&conn, "zwei");
        record_entry_delivered(&conn, id, &pasted()).expect("delivered");
        conn.execute(
            &format!("UPDATE transcription_history SET {END_COLUMN} = 'not json' WHERE id = ?1"),
            [id],
        )
        .unwrap();
        let entry = HistoryManager::entry_with_conn(&conn, id).expect("entry");
        let record = entry.dictation.expect("the delivery is still there");
        assert_eq!(record.end, None);
        assert_eq!(record.delivered, Some(pasted()));
    }

    #[test]
    fn the_search_does_not_find_the_inserted_text() {
        let conn = database();
        let id = insert(&conn, "ja Donnerstag passt mir");
        record_entry_delivered(
            &conn,
            id,
            &RecordedDelivery {
                text: "Hättest du Freitag Zeit?".to_string(),
                ..pasted()
            },
        )
        .unwrap();
        let search = |text: &str| {
            let query = danywhere_core::history_search::HistorySearchQuery {
                text: text.to_string(),
                ..Default::default()
            };
            let search = danywhere_core::history_search::Search::new(&query).expect("compiles");
            crate::history_query::search_entries(&conn, &search, None, 30)
                .expect("search")
                .entries
                .iter()
                .map(|entry| entry.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(search("Donnerstag"), vec![id]);
        assert!(search("Freitag").is_empty());
    }
    /// What 0.9.1 reads of an entry: a database this build opened must
    /// still answer it, so going back to 0.9.1 keeps History.
    const COLUMNS_OF_0_9_1: &str = "id, file_name, timestamp, saved, title, transcription_text, \
        post_processed_text, post_process_prompt, post_process_requested, source_name, language, \
        language_source, recording_removed, transcription_correction, post_processed_correction, \
        post_processed_from_correction, window_app_id, window_app_name, window_title, \
        context_entry_ids, sent_as_context, word_replacements, versions, transcription_model, \
        spoken_instruction, spoken_instruction_file, selected_text, selected_text_sent";

    struct Quiet;
    impl danywhere_core::events::EventSink for Quiet {
        fn send(&self, _event: danywhere_core::events::CoreEvent) {}
    }

    fn column_names(conn: &Connection) -> Vec<String> {
        let mut statement = conn
            .prepare("SELECT name FROM pragma_table_info('transcription_history') ORDER BY cid")
            .unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn rows(conn: &Connection, columns: &[String]) -> Vec<Vec<rusqlite::types::Value>> {
        let mut statement = conn
            .prepare(&format!(
                "SELECT {} FROM transcription_history ORDER BY id",
                columns.join(", ")
            ))
            .unwrap();
        statement
            .query_map([], |row| {
                (0..columns.len())
                    .map(|index| row.get::<_, rusqlite::types::Value>(index))
                    .collect()
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// The migration on copies of real History databases of earlier
    /// versions, each `<name>.db` in the folder `DANYWHERE_OLD_HISTORY_DBS`
    /// (they hold dictations, so they stay out of the repository). Run by
    /// hand: `DANYWHERE_OLD_HISTORY_DBS=<folder> cargo test -p
    /// danywhere-storage --lib -- --ignored real_old_databases`.
    ///
    /// Each copy opens as the app opens it; its version stays, every value
    /// it held stays as it was, it gains the four columns empty, every
    /// entry reads without a record, the newest takes one and reads it
    /// back, and 0.9.1's query still answers.
    #[test]
    #[ignore = "needs copies of real databases in DANYWHERE_OLD_HISTORY_DBS"]
    fn real_old_databases_keep_every_entry_and_take_a_record() {
        let folder = std::env::var_os("DANYWHERE_OLD_HISTORY_DBS")
            .expect("DANYWHERE_OLD_HISTORY_DBS names the folder of copies");
        let mut copies: Vec<_> = std::fs::read_dir(&folder)
            .expect("the folder")
            .map(|file| file.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "db"))
            .collect();
        copies.sort();
        assert!(!copies.is_empty(), "no copies in {folder:?}");
        for copy in &copies {
            let name = copy.file_name().unwrap().to_string_lossy().to_string();
            let dir = tempfile::tempdir().unwrap();
            let db = dir.path().join("history.db");
            std::fs::copy(copy, &db).unwrap();
            let (version_before, columns_before, rows_before) = {
                let conn = Connection::open(&db).unwrap();
                let version: i32 = conn
                    .pragma_query_value(None, "user_version", |row| row.get(0))
                    .unwrap();
                let columns = column_names(&conn);
                let rows = rows(&conn, &columns);
                (version, columns, rows)
            };

            let history = HistoryManager::open(
                dir.path(),
                std::sync::Arc::new(Quiet),
                std::sync::Arc::new(|| danywhere_core::settings::RecordingStorageLimit::Unlimited),
            )
            .unwrap_or_else(|e| panic!("{name}: {e}"));
            let conn = history.get_connection().unwrap();
            let version_after: i32 = conn
                .pragma_query_value(None, "user_version", |row| row.get(0))
                .unwrap();
            // A database of before the migrations' end gets them; none goes
            // past them.
            assert!(version_after >= version_before, "{name}");
            assert!(version_after <= 4, "{name}: {version_after}");
            assert_eq!(rows(&conn, &columns_before), rows_before, "{name}");
            let columns_after = column_names(&conn);
            for column in [PROFILE_COLUMN, END_COLUMN, FAILURE_COLUMN, DELIVERED_COLUMN] {
                assert!(
                    columns_after.iter().any(|c| c == column),
                    "{name}: {column}"
                );
                let filled: i64 = conn
                    .query_row(
                        &format!(
                            "SELECT COUNT(*) FROM transcription_history WHERE {column} IS NOT NULL"
                        ),
                        [],
                        |row| row.get(0),
                    )
                    .unwrap();
                assert_eq!(filled, 0, "{name}: {column}");
            }
            let ids: Vec<i64> = {
                let mut statement = conn
                    .prepare("SELECT id FROM transcription_history ORDER BY id")
                    .unwrap();
                statement
                    .query_map([], |row| row.get(0))
                    .unwrap()
                    .collect::<rusqlite::Result<_>>()
                    .unwrap()
            };
            for id in &ids {
                let entry = HistoryManager::entry_with_conn(&conn, *id)
                    .unwrap_or_else(|e| panic!("{name}: entry {id}: {e}"));
                assert_eq!(entry.dictation, None, "{name}: entry {id}");
            }
            // The newest takes a record and reads it back.
            if let Some(newest) = ids.last() {
                record_entry_made(&conn, *newest, &made()).unwrap();
                record_entry_delivered(&conn, *newest, &pasted()).unwrap();
                let entry = HistoryManager::entry_with_conn(&conn, *newest).unwrap();
                assert_eq!(
                    entry.dictation,
                    Some(DictationRecord {
                        delivered: Some(pasted()),
                        ..made()
                    }),
                    "{name}"
                );
            }
            // 0.9.1 still reads every entry of it.
            let read_by_0_9_1: i64 = conn
                .query_row(
                    &format!("SELECT COUNT(*) FROM (SELECT {COLUMNS_OF_0_9_1} FROM transcription_history)"),
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(read_by_0_9_1, ids.len() as i64, "{name}");
            println!(
                "{name}: {} entries, user_version {version_before} -> {version_after}, {} -> {} columns",
                ids.len(),
                columns_before.len(),
                columns_after.len()
            );
        }
        println!("{} copies checked", copies.len());
    }

    /// What 0.10.0 and 0.10.1 read of an entry: a database this build
    /// wrote failed requests into must still answer it.
    const COLUMNS_OF_0_10_1: &str = "id, file_name, timestamp, saved, title, transcription_text, \
        post_processed_text, post_process_prompt, post_process_requested, source_name, language, \
        language_source, recording_removed, transcription_correction, post_processed_correction, \
        post_processed_from_correction, window_app_id, window_app_name, window_title, \
        context_entry_ids, sent_as_context, word_replacements, versions, transcription_model, \
        spoken_instruction, spoken_instruction_file, selected_text, selected_text_sent, \
        dictation_profile, dictation_end, post_process_failure, delivered, context_outcome";

    /// An entry as 0.10.0 and 0.10.1 wrote a dictation whose
    /// post-processing failed with the notice's `detail`: its record has
    /// the failure, and nothing of whom its request was for.
    fn as_0_10_wrote_it(conn: &Connection, detail: &str) -> i64 {
        conn.execute(
            "INSERT INTO transcription_history (
                file_name, timestamp, saved, title, transcription_text,
                post_process_requested, dictation_profile, dictation_end,
                post_process_failure, context_outcome
            ) VALUES ('handy-1795300000.opus', 1795300000, 0, 't', 'eins', 1,
                '{\"id\":\"default\",\"name\":\"\"}',
                '{\"id\":\"end_1795307930035\",\"name\":\"\",\"shortcut\":\"ctrl+space\"}',
                ?1, NULL)",
            params![detail],
        )
        .expect("insert entry");
        conn.last_insert_rowid()
    }

    fn failed_requests(conn: &Connection, id: i64) -> Vec<FailedRequest> {
        HistoryManager::entry_with_conn(conn, id)
            .expect("entry")
            .dictation
            .map(|record| record.failed_requests)
            .unwrap_or_default()
    }

    #[test]
    fn an_entry_of_0_9_0_has_no_record_and_no_failed_request() {
        // 0.9.0 kept no record: an entry with post-processing asked for
        // and no version of it says nothing of its request.
        let conn = database();
        conn.execute(
            "INSERT INTO transcription_history (
                file_name, timestamp, saved, title, transcription_text,
                post_process_requested
            ) VALUES ('handy-1795300000.opus', 1795300000, 0, 't', 'eins', 1)",
            [],
        )
        .unwrap();
        let id = conn.last_insert_rowid();
        let entry = HistoryManager::entry_with_conn(&conn, id).expect("entry");
        assert!(entry.post_process_requested);
        assert_eq!(entry.dictation, None);
    }

    #[test]
    fn an_entry_of_0_10_says_what_its_failure_tells() {
        let conn = database();
        // Refused: the provider had the dictation.
        let refused = as_0_10_wrote_it(
            &conn,
            r#"{"reason":"key-refused","providerId":"anthropic","provider":"Anthropic","model":"claude-fable-5-2"}"#,
        );
        let read = failed_requests(&conn, refused);
        assert_eq!(read.len(), 1, "{read:?}");
        assert!(read[0].inferred);
        assert_eq!(read[0].at, 1_795_300_000);
        assert_eq!(
            read[0].provider,
            Some(ProviderReached {
                id: "anthropic".to_string(),
                model: Some("claude-fable-5-2".to_string()),
                reached: Reached::Yes,
                through_server: false,
            })
        );
        // A timeout may have reached it.
        let timeout = as_0_10_wrote_it(
            &conn,
            r#"{"reason":"timeout","providerId":"openai","provider":"OpenAI","seconds":30}"#,
        );
        assert_eq!(
            failed_requests(&conn, timeout)[0]
                .provider
                .as_ref()
                .unwrap()
                .reached,
            Reached::Maybe
        );
        // A missing key: found before the request, or a 401 to one
        // without a key; it can't tell, so it may have gone.
        let no_key = as_0_10_wrote_it(
            &conn,
            r#"{"reason":"no-api-key","providerId":"openai","provider":"OpenAI","model":"gpt-x"}"#,
        );
        assert_eq!(
            failed_requests(&conn, no_key)[0]
                .provider
                .as_ref()
                .unwrap()
                .reached,
            Reached::Maybe
        );
        // No connection: nothing went.
        let unreachable = as_0_10_wrote_it(
            &conn,
            r#"{"reason":"unreachable","providerId":"openai","provider":"OpenAI"}"#,
        );
        assert!(!failed_requests(&conn, unreachable)[0].left_this_computer());
        // A reason not known: it may have.
        let unknown = as_0_10_wrote_it(&conn, "{}");
        let read = failed_requests(&conn, unknown);
        assert_eq!(read[0].provider.as_ref().unwrap().reached, Reached::Maybe);
        // A server that didn't post-process may have got it.
        let server = as_0_10_wrote_it(&conn, r#"{"reason":"server-did-not-post-process"}"#);
        let read = failed_requests(&conn, server);
        assert_eq!(read[0].server.as_ref().unwrap().reached, Reached::Maybe);
        // Reading changes nothing stored.
        let stored: Option<String> = conn
            .query_row(
                &format!(
                    "SELECT {FAILED_REQUESTS_COLUMN} FROM transcription_history WHERE id = ?1"
                ),
                [refused],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, None);
    }

    fn sent_again(at: i64) -> FailedRequest {
        FailedRequest {
            from_history: true,
            server: Some(ServerReached {
                name: Some("Büro".to_string()),
                reached: Reached::Yes,
                with_key: false,
            }),
            ..FailedRequest::new(at)
        }
    }

    #[test]
    fn a_failed_request_of_history_goes_after_those_before_it() {
        let conn = database();
        // An entry of 0.10 keeps what its failure tells first.
        let id = as_0_10_wrote_it(
            &conn,
            r#"{"reason":"status","providerId":"groq","provider":"Groq","status":503}"#,
        );
        add_failed_request(&conn, id, &sent_again(1_795_300_100)).expect("added");
        let read = failed_requests(&conn, id);
        assert_eq!(read.len(), 2, "{read:?}");
        assert_eq!(read[0].provider.as_ref().unwrap().id, "groq");
        assert_eq!(read[0].provider.as_ref().unwrap().reached, Reached::Yes);
        assert_eq!(read[1], sent_again(1_795_300_100));
        // A new entry takes its dictation's, then History's.
        let new = insert(&conn, "zwei");
        record_entry_made(&conn, new, &made()).expect("record");
        add_failed_request(&conn, new, &sent_again(1_795_300_200)).expect("added");
        let read = failed_requests(&conn, new);
        assert_eq!(read[..1], made().failed_requests[..]);
        assert_eq!(read[1], sent_again(1_795_300_200));
        // An entry without a record takes one with the request alone.
        let bare = insert(&conn, "drei");
        add_failed_request(&conn, bare, &sent_again(1_795_300_300)).expect("added");
        assert_eq!(
            failed_requests(&conn, bare),
            vec![sent_again(1_795_300_300)]
        );
    }

    #[test]
    fn an_entry_of_0_10_made_with_a_server_set_may_have_sent_what_found_no_connection() {
        use danywhere_core::history_versions::StepServer;
        // A server was set when it was made: its transcription step names
        // it. A job the server got and whose provider it couldn't reach was
        // kept as "unreachable" too.
        let conn = database();
        let id = as_0_10_wrote_it(
            &conn,
            r#"{"reason":"unreachable","providerId":"openai","provider":"OpenAI","model":"gpt-x"}"#,
        );
        let mut versions = danywhere_core::history_versions::versions_of_new_entry(
            "eins",
            None,
            Some(1_795_300_000_000),
            None,
        );
        danywhere_core::history_versions::note_the_server(
            &mut versions,
            Some(&StepServer::ran(Some("Büro".to_string()))),
        );
        conn.execute(
            "UPDATE transcription_history SET versions = ?1 WHERE id = ?2",
            params![serde_json::to_string(&versions).unwrap(), id],
        )
        .unwrap();
        let read = failed_requests(&conn, id);
        assert_eq!(read[0].provider.as_ref().unwrap().reached, Reached::Maybe);
        // History's try appended later keeps that reading.
        add_failed_request(&conn, id, &sent_again(1_795_300_100)).expect("added");
        let read = failed_requests(&conn, id);
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].provider.as_ref().unwrap().reached, Reached::Maybe);
        // Without a server in its steps, nothing went.
        let here = as_0_10_wrote_it(
            &conn,
            r#"{"reason":"unreachable","providerId":"openai","provider":"OpenAI"}"#,
        );
        assert!(!failed_requests(&conn, here)[0].left_this_computer());
    }

    #[test]
    fn a_list_this_build_cannot_read_is_left_as_it_is() {
        let conn = database();
        let id = insert(&conn, "vier");
        conn.execute(
            &format!(
                "UPDATE transcription_history SET {FAILED_REQUESTS_COLUMN} = '[{{\"from a later build\"' WHERE id = ?1"
            ),
            [id],
        )
        .unwrap();
        let _ = add_failed_request(&conn, id, &sent_again(1_795_300_100));
        let stored: Option<String> = conn
            .query_row(
                &format!(
                    "SELECT {FAILED_REQUESTS_COLUMN} FROM transcription_history WHERE id = ?1"
                ),
                [id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored.as_deref(), Some(r#"[{"from a later build""#));
    }

    #[test]
    fn requests_added_at_the_same_time_are_all_kept() {
        // A job from History and a redo for another profile end at the same
        // time, each on a connection of its own.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        let id = {
            let mut conn = Connection::open(&path).unwrap();
            HistoryManager::apply_migrations(&mut conn).expect("migrate");
            insert(&conn, "fünf")
        };
        const EACH: i64 = 25;
        let threads: Vec<_> = (0..2)
            .map(|thread| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let conn = Connection::open(&path).unwrap();
                    for n in 0..EACH {
                        add_failed_request(&conn, id, &sent_again(thread * 1_000 + n))
                            .expect("added");
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        let conn = Connection::open(&path).unwrap();
        assert_eq!(failed_requests(&conn, id).len() as i64, 2 * EACH);
    }

    #[test]
    fn what_is_stored_holds_no_text_and_0_10_1_still_reads_the_entry() {
        let conn = database();
        let id = insert(&conn, "Übergib das Nachsehen bitte an die Koordinatorin");
        record_entry_made(&conn, id, &made()).expect("record");
        add_failed_request(&conn, id, &sent_again(1_795_300_100)).expect("added");
        let stored: String = conn
            .query_row(
                &format!(
                    "SELECT {FAILED_REQUESTS_COLUMN} FROM transcription_history WHERE id = ?1"
                ),
                [id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!stored.contains("Koordinatorin"), "{stored}");
        assert!(!stored.contains("http"), "{stored}");
        // Every column 0.10.1 reads keeps its meaning: the failure is its
        // notice's detail as before.
        let (count, failure): (i64, Option<String>) = conn
            .query_row(
                &format!(
                    "SELECT COUNT(*), MAX(post_process_failure) FROM (SELECT {COLUMNS_OF_0_10_1} FROM transcription_history)"
                ),
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(count, 1);
        assert_eq!(failure, made().post_process_failure);
    }

    // ---- why the server didn't write it -------------------------------------

    /// An entry a dictation without the model's files left, without text,
    /// as the dictation's end saves it: its record says why the server
    /// didn't write it.
    fn not_written(conn: &Connection, reason: ServerNeeded) -> i64 {
        let id = insert(conn, "");
        record_entry_made(
            conn,
            id,
            &DictationRecord {
                server_needed: Some(reason),
                ..made()
            },
        )
        .expect("record");
        id
    }

    fn reason_of(conn: &Connection, id: i64) -> Option<ServerNeeded> {
        HistoryManager::entry_with_conn(conn, id)
            .expect("entry")
            .dictation
            .and_then(|record| record.server_needed)
    }

    fn stored_reason(conn: &Connection, id: i64) -> Option<String> {
        conn.query_row(
            "SELECT server_needed FROM transcription_history WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .unwrap()
    }

    #[test]
    fn each_reason_is_kept_with_its_entry_by_its_id() {
        let conn = database();
        for reason in ServerNeeded::ALL {
            let id = not_written(&conn, reason);
            assert_eq!(reason_of(&conn, id), Some(reason), "{reason:?}");
            // Its id, as the notice's detail names it, and no words.
            assert_eq!(
                stored_reason(&conn, id).as_deref(),
                Some(reason.id()),
                "{reason:?}"
            );
        }
    }

    #[test]
    fn a_reason_this_build_does_not_know_reads_as_not_known() {
        let conn = database();
        let id = not_written(&conn, ServerNeeded::Busy);
        conn.execute(
            "UPDATE transcription_history SET server_needed = 'quota_used_up' WHERE id = ?1",
            [id],
        )
        .unwrap();
        assert_eq!(reason_of(&conn, id), Some(ServerNeeded::Unknown));
    }

    #[test]
    fn an_entry_from_before_has_no_reason_and_0_10_1_still_reads_one_with_it() {
        let conn = database();
        let before = as_0_10_wrote_it(&conn, r#"{"reason":"timeout","seconds":30}"#);
        conn.execute(
            "UPDATE transcription_history SET transcription_text = '' WHERE id = ?1",
            [before],
        )
        .unwrap();
        assert_eq!(reason_of(&conn, before), None);
        not_written(&conn, ServerNeeded::NotSignedIn);
        let count: i64 = conn
            .query_row(
                &format!(
                    "SELECT COUNT(*) FROM (SELECT {COLUMNS_OF_0_10_1} FROM transcription_history)"
                ),
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn a_record_without_a_reason_leaves_the_reason_as_it_is() {
        let conn = database();
        let id = not_written(&conn, ServerNeeded::Unreachable);
        record_entry_delivered(&conn, id, &pasted()).expect("delivered");
        record_entry_made(&conn, id, &DictationRecord::default()).expect("record");
        assert_eq!(reason_of(&conn, id), Some(ServerNeeded::Unreachable));
    }

    #[test]
    fn transcribed_again_the_entry_loses_its_reason() {
        let conn = database();
        let id = not_written(&conn, ServerNeeded::NotUnlocked);
        let new = danywhere_core::history_versions::NewTranscription {
            text: "Übergib das Nachsehen bitte".to_string(),
            ..Default::default()
        };
        crate::history_stack::add_transcription_with_conn(&conn, id, new, 1_795_300_100)
            .expect("transcribe again");
        assert_eq!(reason_of(&conn, id), None);
        assert_eq!(stored_reason(&conn, id), None);
        // The rest of the record stays.
        let record = HistoryManager::entry_with_conn(&conn, id)
            .expect("entry")
            .dictation
            .expect("record");
        assert_eq!(record.end, made().end);
    }

    fn never_transcribed(conn: &Connection, id: i64) -> bool {
        HistoryManager::entry_with_conn(conn, id)
            .expect("entry")
            .dictation
            .is_some_and(|record| record.not_transcribed)
    }

    /// An entry whose recording was never transcribed, as a start makes it.
    fn cut_short(conn: &Connection) -> i64 {
        let id = insert(conn, "");
        let record = DictationRecord {
            not_transcribed: true,
            ..Default::default()
        };
        record_entry_made(conn, id, &record).expect("record");
        id
    }

    #[test]
    fn an_entry_says_that_it_was_never_transcribed_until_a_transcription_was_tried() {
        let conn = database();
        assert!(!never_transcribed(&conn, insert(&conn, "")), "from before");
        let id = cut_short(&conn);
        assert!(never_transcribed(&conn, id));
        // Another part of its record doesn't change it.
        record_entry_made(&conn, id, &made()).expect("record");
        assert!(never_transcribed(&conn, id));
        assert!(transcription_tried(&conn, id).expect("tried"));
        assert!(!never_transcribed(&conn, id));
        assert!(!transcription_tried(&conn, id).expect("again"), "no news");
        assert_eq!(
            HistoryManager::entry_with_conn(&conn, id)
                .expect("entry")
                .dictation,
            Some(made()),
            "the rest of the record stays"
        );
    }

    #[test]
    fn a_text_ends_that_it_was_never_transcribed() {
        let conn = database();
        let id = cut_short(&conn);
        let new = danywhere_core::history_versions::NewTranscription {
            text: "Übergib das Nachsehen bitte".to_string(),
            ..Default::default()
        };
        crate::history_stack::add_transcription_with_conn(&conn, id, new, 1_795_300_100)
            .expect("transcribe again");
        assert!(!never_transcribed(&conn, id));
        let redone = cut_short(&conn);
        HistoryManager::update_transcription_with_conn(
            &conn,
            redone,
            "Übergib das Nachsehen bitte".to_string(),
            None,
            None,
            Default::default(),
            false,
        )
        .expect("redo");
        assert!(!never_transcribed(&conn, redone));
    }

    #[test]
    fn redone_with_a_text_the_entry_loses_its_reason_and_without_one_keeps_it() {
        let conn = database();
        let id = not_written(&conn, ServerNeeded::Busy);
        HistoryManager::update_transcription_with_conn(
            &conn,
            id,
            "  ".to_string(),
            None,
            None,
            Default::default(),
            false,
        )
        .expect("redo");
        assert_eq!(reason_of(&conn, id), Some(ServerNeeded::Busy));
        HistoryManager::update_transcription_with_conn(
            &conn,
            id,
            "Übergib das Nachsehen bitte".to_string(),
            None,
            None,
            Default::default(),
            false,
        )
        .expect("redo");
        assert_eq!(reason_of(&conn, id), None);
    }
}

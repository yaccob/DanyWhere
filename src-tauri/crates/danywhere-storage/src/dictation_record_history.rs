//! DanyWhere: what an entry keeps of its dictation's making and delivery
//! (`danywhere_core::dictation_record`, V6 of the sidecar note
//! `qa/2026-12-06_0515_verlauf-angaben-einheitlich.md`), its columns and
//! their reading and writing.
//!
//! Four nullable TEXT columns added outside the migrations
//! (`history::ADDED_COLUMNS`), so released builds still open the database
//! and never see them: `dictation_profile` (JSON: id, name),
//! `dictation_end` (JSON: id, name, shortcut), `post_process_failure` (the
//! failure's notice detail) and `delivered` (JSON: way, paste method, app,
//! text, "Append" text, time). The profile, the end and the failure are
//! written with the entry; the delivery once the text went
//! ([`record_entry_delivered`]). History's search doesn't look into them.

use anyhow::Result;
use rusqlite::{params, Connection};

use crate::history::HistoryManager;
use danywhere_core::dictation_record::{DictationRecord, RecordedDelivery};

/// The column with the profile the dictation ended with.
pub const PROFILE_COLUMN: &str = "dictation_profile";
/// The column with the end it took.
pub const END_COLUMN: &str = "dictation_end";
/// The column with why its post-processing failed.
pub const FAILURE_COLUMN: &str = "post_process_failure";
/// The column with how and where its text went.
pub const DELIVERED_COLUMN: &str = "delivered";

/// An entry's record from its row (`HistoryManager::map_history_entry`);
/// `None` when nothing is recorded. A part this build can't read is left
/// out, with a log line.
pub fn record_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<DictationRecord>> {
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
    let record = DictationRecord {
        profile: part(row, PROFILE_COLUMN)?,
        end: part(row, END_COLUMN)?,
        post_process_failure: row.get(FAILURE_COLUMN)?,
        delivered: part(row, DELIVERED_COLUMN)?,
    };
    Ok((!record.is_empty()).then_some(record))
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
    conn.execute(
        &format!(
            "UPDATE transcription_history SET \
             {PROFILE_COLUMN} = COALESCE(?1, {PROFILE_COLUMN}), \
             {END_COLUMN} = COALESCE(?2, {END_COLUMN}), \
             {FAILURE_COLUMN} = COALESCE(?3, {FAILURE_COLUMN}), \
             {DELIVERED_COLUMN} = COALESCE(?4, {DELIVERED_COLUMN}) \
             WHERE id = ?5"
        ),
        params![profile, end, record.post_process_failure, delivered, id],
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
    /// See [`record_entry_delivered`]; tells the frontend about the entry.
    pub fn record_entry_delivered(&self, id: i64, delivered: &RecordedDelivery) -> Result<()> {
        let conn = self.get_connection()?;
        record_entry_delivered(&conn, id, delivered)?;
        let entry = HistoryManager::entry_with_conn(&conn, id)?;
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
        record_entry_delivered(&self.get_connection()?, id, delivered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::dictation_record::{DeliveryWay, RecordedEnd};
    use danywhere_core::history_versions::StepProfile;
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
            }),
            post_process_failure: Some(r#"{"reason":"timeout","seconds":30}"#.to_string()),
            delivered: None,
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
        for column in [PROFILE_COLUMN, END_COLUMN, FAILURE_COLUMN, DELIVERED_COLUMN] {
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
}

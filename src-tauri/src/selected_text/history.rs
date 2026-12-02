//! DanyWhere: a selection in History, its columns and their reading and
//! writing (the flow package, WP-B), and what a redo of an entry sends of it.
//!
//! An entry keeps the selection that went along with its dictation, or was
//! to go along (sidecar note `2026-11-29_2350_markierung-als-kontext-umsetzung`,
//! "4. Verlauf"): `selected_text` holds it as JSON without the time,
//! `selected_text_sent` the time it left the computer (Unix seconds as
//! text, as `sent_as_context`). Both are nullable TEXT columns added outside
//! the migrations (`managers::history::ADDED_COLUMNS`), so released builds
//! still open the database. A selection only read, without "Send Context",
//! is never kept. History's search doesn't look into it.

use anyhow::Result;
use rusqlite::{params, Connection};

use super::EntrySelection;
use crate::dictation_context::{ContextQuery, PromptSelection, WordReplacement};
use crate::managers::history::{HistoryEntry, HistoryManager};

/// The column with the selection as JSON, without the time it was sent.
pub(crate) const TEXT_COLUMN: &str = "selected_text";
/// The column with the time it was sent.
pub(crate) const SENT_COLUMN: &str = "selected_text_sent";

/// An entry's selection from its row (`HistoryManager::map_history_entry`);
/// `None` without one, or with one this build can't read.
pub(crate) fn selection_from_row(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<Option<EntrySelection>> {
    let Some(json) = row.get::<_, Option<String>>(TEXT_COLUMN)? else {
        return Ok(None);
    };
    let Ok(stored) = serde_json::from_str::<Stored>(&json) else {
        log::warn!("Can't read an entry's selected text; leaving it out");
        return Ok(None);
    };
    Ok(Some(EntrySelection {
        text: stored.text,
        chars: stored.chars,
        truncated: stored.truncated,
        app_name: stored.app_name,
        sent_at: row
            .get::<_, Option<String>>(SENT_COLUMN)?
            .and_then(|at| at.parse().ok()),
    }))
}

/// The selection as [`TEXT_COLUMN`] holds it: without the time it was sent.
#[derive(serde::Serialize, serde::Deserialize)]
struct Stored {
    text: String,
    chars: u32,
    truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    app_name: Option<String>,
}

/// Stores `selection` with entry `id`, and when it was sent.
pub(crate) fn record_entry_selection(
    conn: &Connection,
    id: i64,
    selection: &EntrySelection,
) -> Result<()> {
    let stored = serde_json::to_string(&Stored {
        text: selection.text.clone(),
        chars: selection.chars,
        truncated: selection.truncated,
        app_name: selection.app_name.clone(),
    })?;
    conn.execute(
        &format!(
            "UPDATE transcription_history SET {TEXT_COLUMN} = ?1, {SENT_COLUMN} = ?2 WHERE id = ?3"
        ),
        params![stored, selection.sent_at.map(|at| at.to_string()), id],
    )?;
    Ok(())
}

/// Marks the selection of entry `id` as sent at `now`; whether it has one.
pub(crate) fn mark_selection_sent(conn: &Connection, id: i64, now: i64) -> Result<bool> {
    let updated = conn.execute(
        &format!(
            "UPDATE transcription_history SET {SENT_COLUMN} = ?1 WHERE id = ?2 AND {TEXT_COLUMN} IS NOT NULL"
        ),
        params![now.to_string(), id],
    )?;
    Ok(updated > 0)
}

impl HistoryManager {
    /// See [`record_entry_selection`]; tells the frontend about the entry.
    pub fn record_entry_selection(&self, id: i64, selection: &EntrySelection) -> Result<()> {
        let conn = self.get_connection()?;
        record_entry_selection(&conn, id, selection)?;
        let entry = HistoryManager::entry_with_conn(&conn, id)?;
        self.emit_entry(&entry);
        Ok(())
    }

    /// See [`mark_selection_sent`], now; tells the frontend when it changed.
    pub fn mark_selection_sent(&self, id: i64) -> Result<()> {
        let conn = self.get_connection()?;
        if mark_selection_sent(&conn, id, chrono::Utc::now().timestamp())? {
            let entry = HistoryManager::entry_with_conn(&conn, id)?;
            self.emit_entry(&entry);
        }
        Ok(())
    }
}

/// The query a redo of `entry` post-processes `transcript` with (History's
/// wand, "Transcribe Again", the redo for another application's profile):
/// its own window and, as its dictation did, its selection, when the redo
/// sends context (`with_context`); used as context, or reworked when
/// `transcript` is empty and a spoken `instruction` came
/// (`text_selection::selection_use`). Without context, neither.
pub(crate) fn redo_query(
    entry: &HistoryEntry,
    replacements: Vec<WordReplacement>,
    with_context: bool,
    transcript: &str,
    instruction: Option<&str>,
) -> ContextQuery {
    let query = ContextQuery::for_entry(entry, replacements);
    if !with_context {
        return query.without_context();
    }
    let selection = entry.selection.as_ref().map(|selection| {
        PromptSelection::for_run(
            &selection.text,
            selection.truncated,
            transcript,
            instruction,
        )
    });
    query.with_selection(selection)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selected_text::SelectionUse;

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

    fn coffee(sent_at: Option<i64>) -> EntrySelection {
        EntrySelection {
            text: "Hättest du Donnerstag Zeit? Liebe Grüße, Ortrun".to_string(),
            chars: 47,
            truncated: false,
            app_name: Some("Mail".to_string()),
            sent_at,
        }
    }

    #[test]
    fn an_old_database_gets_the_selection_columns() {
        let conn = database();
        for column in [TEXT_COLUMN, SENT_COLUMN] {
            let found: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('transcription_history') WHERE name = ?1",
                    [column],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(found, "{column}");
        }
        // An entry from before has none.
        let id = insert(&conn, "eins");
        let entry = HistoryManager::entry_with_conn(&conn, id).expect("entry");
        assert_eq!(entry.selection, None);
    }

    #[test]
    fn an_entry_reads_its_selection_back() {
        let conn = database();
        let id = insert(&conn, "ja Donnerstag passt mir");
        record_entry_selection(&conn, id, &coffee(None)).expect("record");
        let entry = HistoryManager::entry_with_conn(&conn, id).expect("entry");
        assert_eq!(entry.selection, Some(coffee(None)));
        // The time is its own column, not in the JSON.
        let json: String = conn
            .query_row(
                &format!("SELECT {TEXT_COLUMN} FROM transcription_history WHERE id = ?1"),
                [id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!json.contains("sent_at"), "{json}");
        // Sent later, by a redo.
        assert!(mark_selection_sent(&conn, id, 1_795_300_000).expect("mark"));
        let entry = HistoryManager::entry_with_conn(&conn, id).expect("entry");
        assert_eq!(entry.selection, Some(coffee(Some(1_795_300_000))));
        // Recorded as sent at once.
        let other = insert(&conn, "zwei");
        record_entry_selection(&conn, other, &coffee(Some(42))).expect("record");
        assert_eq!(
            HistoryManager::entry_with_conn(&conn, other)
                .unwrap()
                .selection,
            Some(coffee(Some(42)))
        );
        // An entry without one isn't marked.
        let plain = insert(&conn, "drei");
        assert!(!mark_selection_sent(&conn, plain, 7).expect("mark"));
        assert_eq!(
            HistoryManager::entry_with_conn(&conn, plain)
                .unwrap()
                .selection,
            None
        );
    }

    #[test]
    fn the_search_does_not_find_the_selection() {
        let conn = database();
        let id = insert(&conn, "ja Donnerstag passt mir");
        record_entry_selection(&conn, id, &coffee(Some(5))).expect("record");
        let search = |text: &str| {
            let query = crate::history_search::HistorySearchQuery {
                text: text.to_string(),
                ..Default::default()
            };
            let search = crate::history_search::Search::new(&query).expect("compiles");
            crate::managers::history_query::search_entries(&conn, &search, None, 30)
                .expect("search")
                .entries
                .iter()
                .map(|entry| entry.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(search("Donnerstag"), vec![id]);
        assert!(search("Ortrun").is_empty());
        // The entries a search finds carry it.
        let query = crate::history_search::HistorySearchQuery {
            text: "passt".to_string(),
            ..Default::default()
        };
        let search = crate::history_search::Search::new(&query).unwrap();
        let page =
            crate::managers::history_query::search_entries(&conn, &search, None, 30).unwrap();
        assert_eq!(page.entries[0].selection, Some(coffee(Some(5))));
    }

    // ---- What a redo sends ----------------------------------------------

    /// An entry dictated with context and `selection`, from `transcript`.
    fn dictated_with(transcript: &str, selection: Option<EntrySelection>) -> HistoryEntry {
        let mut entry = crate::history_versions::test_entry(vec![
            crate::history_versions::HistoryVersion::transcribed(transcript, None),
        ]);
        entry.window_context.window_app_id = Some("com.apple.mail".to_string());
        entry.window_context.window_app_name = Some("Mail".to_string());
        entry.window_context.window_title = Some("Kaffee".to_string());
        entry.window_context.context_requested = true;
        entry.selection = selection;
        entry
    }

    #[test]
    fn a_redo_with_context_sends_the_selection_its_dictation_had() {
        let entry = dictated_with("ja Donnerstag passt mir", Some(coffee(Some(5))));
        let query = redo_query(&entry, Vec::new(), true, "ja Donnerstag passt mir", None);
        assert!(query.window.is_some());
        let selection = query.selection.expect("the selection");
        assert_eq!(selection.text, coffee(None).text);
        assert_eq!(selection.used, SelectionUse::Context);
        assert!(!selection.truncated);
        // Without context, neither the window nor the selection.
        let query = redo_query(&entry, Vec::new(), false, "ja Donnerstag passt mir", None);
        assert_eq!(query.window, None);
        assert_eq!(query.selection, None);
        // An entry without one sends none.
        let plain = dictated_with("ja", None);
        assert_eq!(
            redo_query(&plain, Vec::new(), true, "ja", None).selection,
            None
        );
    }

    #[test]
    fn a_redo_of_a_rework_reworks_again_and_a_cut_selection_stays_cut() {
        let mut cut = coffee(Some(5));
        cut.truncated = true;
        let entry = dictated_with("", Some(cut));
        let query = redo_query(&entry, Vec::new(), true, "", Some("mach das höflicher"));
        let selection = query.selection.expect("the selection");
        assert_eq!(selection.used, SelectionUse::Rework);
        assert!(selection.truncated);
        // With a dictation after all (transcribed again), as context.
        let query = redo_query(
            &entry,
            Vec::new(),
            true,
            "doch noch was",
            Some("mach das höflicher"),
        );
        assert_eq!(query.selection.unwrap().used, SelectionUse::Context);
    }
}

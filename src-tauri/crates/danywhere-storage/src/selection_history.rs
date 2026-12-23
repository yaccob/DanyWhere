//! DanyWhere: a selection in History, its columns and their reading and
//! writing (the flow package, WP-B), and what a redo of an entry sends of it.
//!
//! An entry keeps the selection that went along with its dictation, or was
//! to go along (sidecar note `2026-11-29_2350_markierung-als-kontext-umsetzung`,
//! "4. Verlauf"): `selected_text` holds it as JSON without the time,
//! `selected_text_sent` the time it left the computer (Unix seconds as
//! text, as `sent_as_context`). Both are nullable TEXT columns added outside
//! the migrations (`managers::history::ADDED_COLUMNS`), so released builds
//! still open the database. Only an entry from a build that sent the
//! selection along has one: a dictation no longer reads what is selected,
//! so nothing writes these columns any more but the tests, which make such
//! an entry ([`record_entry_selection`]). History's search doesn't look
//! into it.

use anyhow::Result;
use rusqlite::{params, Connection};

use crate::history::HistoryManager;
use danywhere_core::history_entry::EntrySelection;

/// The column with the selection as JSON, without the time it was sent.
pub const TEXT_COLUMN: &str = "selected_text";
/// The column with the time it was sent.
pub const SENT_COLUMN: &str = "selected_text_sent";

/// An entry's selection from its row (`HistoryManager::map_history_entry`);
/// `None` without one, or with one this build can't read.
pub fn selection_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<EntrySelection>> {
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

/// Stores `selection` with entry `id`, and when it was sent, as a build
/// that sent the selection along did: for tests of an entry from before.
#[cfg(any(test, feature = "test-support"))]
pub fn record_entry_selection(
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
pub fn mark_selection_sent(conn: &Connection, id: i64, now: i64) -> Result<bool> {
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
    #[cfg(any(test, feature = "test-support"))]
    pub fn record_entry_selection(&self, id: i64, selection: &EntrySelection) -> Result<()> {
        let entry = self.write(|conn| {
            record_entry_selection(conn, id, selection)?;
            HistoryManager::entry_with_conn(conn, id)
        })?;
        self.emit_entry(&entry);
        Ok(())
    }

    /// See [`mark_selection_sent`], now; tells the frontend when it changed.
    pub fn mark_selection_sent(&self, id: i64) -> Result<()> {
        let entry = self.write(|conn| {
            mark_selection_sent(conn, id, chrono::Utc::now().timestamp())?
                .then(|| HistoryManager::entry_with_conn(conn, id))
                .transpose()
        })?;
        if let Some(entry) = entry {
            self.emit_entry(&entry);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(search("Ortrun").is_empty());
        // The entries a search finds carry it.
        let query = danywhere_core::history_search::HistorySearchQuery {
            text: "passt".to_string(),
            ..Default::default()
        };
        let search = danywhere_core::history_search::Search::new(&query).unwrap();
        let page = crate::history_query::search_entries(&conn, &search, None, 30).unwrap();
        assert_eq!(page.entries[0].selection, Some(coffee(Some(5))));
    }
}

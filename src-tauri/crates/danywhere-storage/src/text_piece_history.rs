//! DanyWhere: the text pieces an entry's dictation put in with what was
//! spoken (`danywhere_core::context_collection::text`), kept in History as
//! part of the entry's input, apart from its transcript: so that
//! post-processing it again, transcribing it again and redoing it for
//! another application's profile put them in again, in the order the
//! dictation had.
//!
//! Each piece keeps its id in the collection, so that putting the entry's
//! text in later uses it up there, and where it stands in the recording
//! and in the transcript (`EntryTextPiece`). One table beside the entries, made where it
//! is missing when History opens (and given the columns an earlier build of
//! it lacked), without a migration of the entries and without raising the
//! database's `user_version`, so a released build that doesn't know it
//! still opens the database and reads every entry as it was. A trigger
//! takes an entry's pieces with it, on every way an entry goes. History's
//! search doesn't look into them.

use anyhow::Result;
use rusqlite::{params, Connection};

use crate::history::HistoryManager;
use danywhere_core::history_entry::{EntryTextPiece, EntryTextPieces, HistoryEntry};

/// The table and the trigger that keeps it in step.
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS entry_text_pieces (
    entry_id INTEGER NOT NULL,
    position INTEGER NOT NULL,
    text TEXT NOT NULL,
    app TEXT,
    taken_at_ms INTEGER NOT NULL,
    spoken_from_ms INTEGER NOT NULL,
    piece_id TEXT,
    recording_place INTEGER,
    text_place INTEGER,
    text_checksum INTEGER,
    last_text INTEGER,
    text_after TEXT,
    PRIMARY KEY (entry_id, position)
);
CREATE TRIGGER IF NOT EXISTS entry_text_pieces_go_with_their_entry
AFTER DELETE ON transcription_history
BEGIN
    DELETE FROM entry_text_pieces WHERE entry_id = OLD.id;
END;
";

/// The columns a table made by an earlier build of this one lacks, with
/// their types: added where missing, read as `NULL` in its rows.
const LATER_COLUMNS: [(&str, &str); 6] = [
    ("piece_id", "TEXT"),
    ("recording_place", "INTEGER"),
    ("text_place", "INTEGER"),
    ("text_checksum", "INTEGER"),
    // Whether the pieces went as the text worked on last
    // (`EntryTextPieces::last_text`); `NULL`: not, as before it was known.
    ("last_text", "INTEGER"),
    // What becomes of them once the entry's text goes in later, the text
    // rule of the exit its dictation took (`EntryTextPieces::after`, by
    // `workflow::After::name`); `NULL`: disabled, as before it was known.
    ("text_after", "TEXT"),
];

/// Creates the table and its trigger where they are missing, and adds the
/// columns a table from before lacks.
pub fn create_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA)?;
    let mut stmt = conn.prepare("SELECT name FROM pragma_table_info('entry_text_pieces')")?;
    let there = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (column, kind) in LATER_COLUMNS {
        if !there.iter().any(|name| name == column) {
            conn.execute_batch(&format!(
                "ALTER TABLE entry_text_pieces ADD COLUMN {column} {kind}"
            ))?;
        }
    }
    Ok(())
}

/// Stores `pieces` with entry `id`, in their order, in place of what it
/// kept; nothing for an entry that is gone.
pub fn record_entry_text_pieces(
    conn: &mut Connection,
    id: i64,
    pieces: &EntryTextPieces,
) -> Result<()> {
    let tx = conn.transaction()?;
    put_entry_text_pieces(&tx, id, pieces)?;
    tx.commit()?;
    Ok(())
}

/// [`record_entry_text_pieces`] within the caller's transaction.
pub(crate) fn put_entry_text_pieces(
    conn: &Connection,
    id: i64,
    pieces: &EntryTextPieces,
) -> Result<()> {
    conn.execute("DELETE FROM entry_text_pieces WHERE entry_id = ?1", [id])?;
    let there: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM transcription_history WHERE id = ?1)",
        [id],
        |row| row.get(0),
    )?;
    if there {
        for (position, piece) in pieces.pieces.iter().enumerate() {
            conn.execute(
                "INSERT INTO entry_text_pieces
                     (entry_id, position, text, app, taken_at_ms, spoken_from_ms,
                      piece_id, recording_place, text_place, text_checksum, last_text,
                      text_after)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    id,
                    position as i64,
                    piece.text,
                    piece.app,
                    piece.taken_at_ms,
                    pieces.spoken_from_ms,
                    piece.piece_id,
                    piece.recording_place,
                    piece.text_place,
                    piece.text_checksum,
                    pieces.last_text.then_some(1_i64),
                    pieces.after.as_ref().map(|after| after.name().to_string())
                ],
            )?;
        }
    }
    Ok(())
}

/// The text pieces entry `id` keeps, in their order.
pub fn entry_text_pieces(conn: &Connection, id: i64) -> Result<EntryTextPieces> {
    let mut stmt = conn.prepare(
        "SELECT text, app, taken_at_ms, spoken_from_ms, piece_id, recording_place, text_place,
                text_checksum, last_text, text_after
         FROM entry_text_pieces WHERE entry_id = ?1 ORDER BY position",
    )?;
    let mut spoken_from_ms = 0;
    let mut last_text = false;
    let mut after: Option<danywhere_core::workflow::After> = None;
    let pieces = stmt
        .query_map([id], |row| {
            Ok((
                EntryTextPiece {
                    text: row.get(0)?,
                    app: row.get(1)?,
                    taken_at_ms: row.get(2)?,
                    piece_id: row.get(4)?,
                    recording_place: row.get(5)?,
                    text_place: row.get(6)?,
                    text_checksum: row.get(7)?,
                },
                row.get::<_, i64>(3)?,
                row.get::<_, Option<i64>>(8)?
                    .is_some_and(|value| value != 0),
                row.get::<_, Option<String>>(9)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .map(|(piece, from, last, text_after)| {
            spoken_from_ms = from;
            last_text |= last;
            if let Some(name) = text_after {
                after = Some(danywhere_core::workflow::After::from(name));
            }
            piece
        })
        .collect();
    Ok(EntryTextPieces {
        pieces,
        spoken_from_ms,
        last_text,
        after,
    })
}

/// Fills each of `entries` with the parts of its text, where its dictation
/// had text pieces (`HistoryEntry::text_parts`), for the window. One that
/// can't be read shows none; the log says why, without a text.
pub fn show_text_parts(conn: &Connection, entries: &mut [HistoryEntry]) {
    for entry in entries.iter_mut() {
        match entry_text_pieces(conn, entry.id) {
            Ok(pieces) => entry.text_parts = pieces.shown_parts(&entry.transcription_text),
            Err(error) => log::warn!(
                "Can't read the text pieces of history entry {}: {error}",
                entry.id
            ),
        }
    }
}

impl HistoryManager {
    /// See [`record_entry_text_pieces`], and tells the window of the entry
    /// with its parts; none keeps nothing and asks nothing of the database.
    pub fn record_entry_text_pieces(&self, id: i64, pieces: &EntryTextPieces) -> Result<()> {
        if pieces.is_empty() {
            return Ok(());
        }
        let entry = self.write(|conn| {
            record_entry_text_pieces(conn, id, pieces)?;
            Ok(HistoryManager::entry_with_conn(conn, id))
        })?;
        // The window shows the entry's parts once they are there.
        match entry {
            Ok(entry) => self.emit_entry(&entry),
            Err(e) => log::warn!("Failed to read history entry {id} after its text pieces: {e}"),
        }
        Ok(())
    }

    /// See [`entry_text_pieces`].
    pub fn entry_text_pieces(&self, id: i64) -> Result<EntryTextPieces> {
        let conn = self.get_connection()?;
        entry_text_pieces(&conn, id)
    }

    /// DanyWhere: entry `id`'s top version, where post-processing made it,
    /// says that its request carried `count` text pieces
    /// (`VersionStep::text_pieces`), for History's line "Sent": the
    /// redo's transcription again stores its result through
    /// `update_transcription`, which derives the stack from the columns
    /// alone. A top without an AI step stays as it is. Tells the frontend.
    pub fn count_text_pieces_on_top(&self, id: i64, count: usize) -> Result<HistoryEntry> {
        let (entry, counted) = self.write(|conn| {
            let mut entry = Self::entry_with_conn(conn, id)?;
            let step = entry.versions.last_mut().and_then(|top| {
                top.steps
                    .iter_mut()
                    .rev()
                    .find(|step| step.by == danywhere_core::history_versions::VersionAuthor::Ai)
            });
            let Some(step) = step else {
                return Ok((entry, false));
            };
            step.text_pieces = u32::try_from(count).unwrap_or(u32::MAX);
            conn.execute(
                "UPDATE transcription_history SET versions = ?1 WHERE id = ?2",
                params![
                    danywhere_core::history_versions::stored_json(&entry.versions)?,
                    id
                ],
            )?;
            Ok((entry, true))
        })?;
        if counted {
            self.emit_entry(&entry);
        }
        Ok(entry)
    }

    /// [`Self::entry_text_pieces`], or none when they can't be read; the
    /// log says why, without a text.
    pub fn entry_text_pieces_or_none(&self, id: i64) -> EntryTextPieces {
        self.entry_text_pieces(id).unwrap_or_else(|error| {
            log::warn!("Can't read the text pieces of history entry {id}: {error}");
            EntryTextPieces::default()
        })
    }
}

#[cfg(test)]
mod tests;

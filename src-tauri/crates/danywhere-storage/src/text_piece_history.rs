//! DanyWhere: the text pieces an entry's dictation put in with what was
//! spoken (`danywhere_core::context_collection::text`), kept in History as
//! part of the entry's input, apart from its transcript: so that
//! post-processing it again, transcribing it again and redoing it for
//! another application's profile put them in again, in the order the
//! dictation had.
//!
//! Each piece keeps its id in the collection, so that putting the entry's
//! text in later uses it up there, and where in the recording its key was
//! pressed (`EntryTextPiece`), and what was spoken in the parts the
//! dictation cut its recording into for them. Two tables beside the
//! entries, made where they are missing when History opens (and given the
//! columns an earlier build lacked), without a migration of the entries
//! and without raising the database's `user_version`, so a released build
//! that doesn't know them still opens the database and reads every entry
//! as it was. Two triggers take an entry's pieces and parts with it, on
//! every way an entry goes. History's
//! search doesn't look into them.

use anyhow::Result;
use rusqlite::{params, Connection};

use crate::history::HistoryManager;
use danywhere_core::context_collection::SpokenPart;
use danywhere_core::history_entry::{EntryTextPiece, EntryTextPieces, HistoryEntry};

/// The tables and the triggers that keep them in step: the pieces, and
/// what was spoken in the parts the dictation cut its recording into for
/// them (`EntryTextPieces::spoken_parts`), where it cut it.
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
    PRIMARY KEY (entry_id, position)
);
CREATE TRIGGER IF NOT EXISTS entry_text_pieces_go_with_their_entry
AFTER DELETE ON transcription_history
BEGIN
    DELETE FROM entry_text_pieces WHERE entry_id = OLD.id;
END;
CREATE TABLE IF NOT EXISTS entry_spoken_parts (
    entry_id INTEGER NOT NULL,
    position INTEGER NOT NULL,
    text TEXT NOT NULL,
    from_ms INTEGER NOT NULL,
    PRIMARY KEY (entry_id, position)
);
CREATE TRIGGER IF NOT EXISTS entry_spoken_parts_go_with_their_entry
AFTER DELETE ON transcription_history
BEGIN
    DELETE FROM entry_spoken_parts WHERE entry_id = OLD.id;
END;
";

/// The columns a table made by an earlier build of this one lacks, with
/// their types: added where missing, read as `NULL` in its rows.
const LATER_COLUMNS: [(&str, &str); 2] = [("piece_id", "TEXT"), ("recording_place", "INTEGER")];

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
    tx.execute("DELETE FROM entry_text_pieces WHERE entry_id = ?1", [id])?;
    tx.execute("DELETE FROM entry_spoken_parts WHERE entry_id = ?1", [id])?;
    let there: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM transcription_history WHERE id = ?1)",
        [id],
        |row| row.get(0),
    )?;
    if there {
        for (position, piece) in pieces.pieces.iter().enumerate() {
            tx.execute(
                "INSERT INTO entry_text_pieces
                     (entry_id, position, text, app, taken_at_ms, spoken_from_ms,
                      piece_id, recording_place)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    id,
                    position as i64,
                    piece.text,
                    piece.app,
                    piece.taken_at_ms,
                    pieces.spoken_from_ms,
                    piece.piece_id,
                    piece.recording_place
                ],
            )?;
        }
        for (position, part) in pieces.spoken_parts.iter().enumerate() {
            tx.execute(
                "INSERT INTO entry_spoken_parts (entry_id, position, text, from_ms)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, position as i64, part.text, part.from_ms],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// The text pieces entry `id` keeps, in their order.
pub fn entry_text_pieces(conn: &Connection, id: i64) -> Result<EntryTextPieces> {
    let mut stmt = conn.prepare(
        "SELECT text, app, taken_at_ms, spoken_from_ms, piece_id, recording_place
         FROM entry_text_pieces WHERE entry_id = ?1 ORDER BY position",
    )?;
    let mut spoken_from_ms = 0;
    let pieces = stmt
        .query_map([id], |row| {
            Ok((
                EntryTextPiece {
                    text: row.get(0)?,
                    app: row.get(1)?,
                    taken_at_ms: row.get(2)?,
                    piece_id: row.get(4)?,
                    recording_place: row.get(5)?,
                },
                row.get::<_, i64>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .map(|(piece, from)| {
            spoken_from_ms = from;
            piece
        })
        .collect();
    let mut stmt = conn.prepare(
        "SELECT text, from_ms FROM entry_spoken_parts WHERE entry_id = ?1 ORDER BY position",
    )?;
    let spoken_parts = stmt
        .query_map([id], |row| {
            Ok(SpokenPart {
                text: row.get(0)?,
                from_ms: row.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(EntryTextPieces {
        pieces,
        spoken_from_ms,
        spoken_parts,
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
        let mut conn = self.get_connection()?;
        record_entry_text_pieces(&mut conn, id, pieces)?;
        // The window shows the entry's parts once they are there.
        match HistoryManager::entry_with_conn(&conn, id) {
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

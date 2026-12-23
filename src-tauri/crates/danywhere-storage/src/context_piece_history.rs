//! DanyWhere: the collected context's pieces that went along with an
//! entry's post-processing, kept in History, so that post-processing the
//! entry again sends the same (`collected_context`).
//!
//! Two tables beside the entries, made where they are missing when History
//! opens, without a migration of the entries and without raising the
//! database's `user_version`, so a released build that doesn't know them
//! still opens it:
//!
//! - `context_piece_texts`: each text once, however many entries name it
//!   (the same piece often goes along with many dictations), found by its
//!   length and hash and then compared whole;
//! - `entry_context_pieces`: which texts an entry names, in their order,
//!   each with the application it came from.
//!
//! Two triggers keep them in step with the entries on every way an entry
//! goes, by hand, all at once or by a build that doesn't know them: an
//! entry's pieces go with it, and a text goes with the last entry that
//! names it. History's search doesn't look into them, and an entry as the
//! window reads it doesn't carry them.

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

use crate::history::HistoryManager;
use danywhere_core::collected_context::ContextPiece;

/// The tables, their indexes and the triggers that keep them in step.
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS context_piece_texts (
    id INTEGER PRIMARY KEY,
    digest TEXT NOT NULL,
    text TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS context_piece_texts_by_digest
    ON context_piece_texts (digest);
CREATE TABLE IF NOT EXISTS entry_context_pieces (
    entry_id INTEGER NOT NULL,
    position INTEGER NOT NULL,
    text_id INTEGER NOT NULL,
    app TEXT,
    PRIMARY KEY (entry_id, position)
);
CREATE INDEX IF NOT EXISTS entry_context_pieces_by_text
    ON entry_context_pieces (text_id);
CREATE TRIGGER IF NOT EXISTS entry_context_pieces_go_with_their_entry
AFTER DELETE ON transcription_history
BEGIN
    DELETE FROM entry_context_pieces WHERE entry_id = OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS context_piece_text_goes_with_its_last_entry
AFTER DELETE ON entry_context_pieces
WHEN NOT EXISTS (SELECT 1 FROM entry_context_pieces WHERE text_id = OLD.text_id)
BEGIN
    DELETE FROM context_piece_texts WHERE id = OLD.text_id;
END;
";

/// Creates the tables, their indexes and triggers where they are missing.
pub fn create_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(SCHEMA)?;
    Ok(())
}

/// A text's length and its FNV-1a hash, to find it among the kept texts; a
/// match is compared whole, so a collision costs a second copy, never a
/// wrong text.
fn digest_of(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("{}:{hash:016x}", text.len())
}

/// The id of `text` among the kept texts, kept now if it wasn't.
fn text_id(conn: &Connection, text: &str) -> Result<i64> {
    let digest = digest_of(text);
    let mut same = conn.prepare_cached(
        "SELECT id FROM context_piece_texts WHERE digest = ?1 AND text = ?2 LIMIT 1",
    )?;
    if let Some(id) = same
        .query_row(params![digest, text], |row| row.get(0))
        .optional()?
    {
        return Ok(id);
    }
    conn.execute(
        "INSERT INTO context_piece_texts (digest, text) VALUES (?1, ?2)",
        params![digest, text],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Stores `pieces` with entry `id`, in their order, in place of what it
/// kept; nothing for an entry that is gone.
pub fn record_entry_pieces(conn: &mut Connection, id: i64, pieces: &[ContextPiece]) -> Result<()> {
    let tx = conn.transaction()?;
    put_entry_pieces(&tx, id, pieces)?;
    tx.commit()?;
    Ok(())
}

/// [`record_entry_pieces`] within the caller's transaction.
pub(crate) fn put_entry_pieces(conn: &Connection, id: i64, pieces: &[ContextPiece]) -> Result<()> {
    conn.execute("DELETE FROM entry_context_pieces WHERE entry_id = ?1", [id])?;
    let there: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM transcription_history WHERE id = ?1)",
        [id],
        |row| row.get(0),
    )?;
    if there {
        for (position, piece) in pieces.iter().enumerate() {
            let text_id = text_id(conn, &piece.text)?;
            conn.execute(
                "INSERT INTO entry_context_pieces (entry_id, position, text_id, app)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, position as i64, text_id, piece.app],
            )?;
        }
    }
    Ok(())
}

/// The pieces entry `id` keeps, in their order.
pub fn entry_pieces(conn: &Connection, id: i64) -> Result<Vec<ContextPiece>> {
    let mut stmt = conn.prepare(
        "SELECT texts.text, pieces.app
         FROM entry_context_pieces AS pieces
         JOIN context_piece_texts AS texts ON texts.id = pieces.text_id
         WHERE pieces.entry_id = ?1
         ORDER BY pieces.position",
    )?;
    let pieces = stmt
        .query_map([id], |row| {
            Ok(ContextPiece {
                text: row.get(0)?,
                app: row.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(pieces)
}

impl HistoryManager {
    /// See [`record_entry_pieces`]; an empty list keeps nothing and asks
    /// nothing of the database.
    pub fn record_entry_pieces(&self, id: i64, pieces: &[ContextPiece]) -> Result<()> {
        if pieces.is_empty() {
            return Ok(());
        }
        let mut conn = self.get_connection()?;
        let _turn = self.write_turn.wait();
        record_entry_pieces(&mut conn, id, pieces)
    }

    /// See [`entry_pieces`].
    pub fn entry_pieces(&self, id: i64) -> Result<Vec<ContextPiece>> {
        let conn = self.get_connection()?;
        entry_pieces(&conn, id)
    }

    /// [`Self::entry_pieces`], or none when they can't be read; the log
    /// says why, without a text.
    pub fn entry_pieces_or_none(&self, id: i64) -> Vec<ContextPiece> {
        self.entry_pieces(id).unwrap_or_else(|error| {
            log::warn!("Can't read the collected context of history entry {id}: {error}");
            Vec::new()
        })
    }
}

#[cfg(test)]
mod tests;

//! DanyWhere: an entry's last post-processing that gave no text, kept in
//! the column `failed_step` (JSON: `danywhere_core::failed_step::FailedStep`),
//! one of `history::ADDED_COLUMNS`, so an older build still opens the
//! database and never sees it. The dictation's is written with its entry
//! (`dictation_record_history::record_entry_made`), History's once its job
//! ended ([`keep_failed_step`]). Only the last is kept: a later failure
//! replaces it, a later success leaves it (the user, 2026-12-16). It goes
//! with the entry's row. History's search doesn't look into it.

use anyhow::Result;
use rusqlite::{params, Connection};

use danywhere_core::failed_step::FailedStep;

use crate::history::HistoryManager;

/// The column, one of `history::ADDED_COLUMNS`.
pub const FAILED_STEP_COLUMN: &str = "failed_step";

/// Keeps `step` as entry `id`'s last failed post-processing, in the place
/// of the one it kept.
pub fn keep_failed_step(conn: &Connection, id: i64, step: &FailedStep) -> Result<()> {
    conn.execute(
        &format!("UPDATE transcription_history SET {FAILED_STEP_COLUMN} = ?1 WHERE id = ?2"),
        params![serde_json::to_string(step)?, id],
    )?;
    Ok(())
}

impl HistoryManager {
    /// See [`keep_failed_step`]; tells the frontend about the entry.
    pub fn keep_failed_step(&self, id: i64, step: &FailedStep) -> Result<()> {
        let entry = self.write(|conn| {
            keep_failed_step(conn, id, step)?;
            HistoryManager::entry_with_conn(conn, id)
        })?;
        self.emit_entry(&entry);
        Ok(())
    }
}

#[cfg(test)]
mod tests;

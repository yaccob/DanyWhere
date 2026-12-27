//! The recordings' storage limit, applied to History and counted before it
//! is chosen: both ask [`HistoryManager::over_limit`], so the question names
//! exactly what goes. Which recordings go is `history::recordings_to_remove`.

use crate::history::{recordings_to_remove, HistoryManager};
use anyhow::Result;
use chrono::Utc;
use danywhere_core::settings::RecordingStorageLimit;
use log::info;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use specta::Type;

/// What a storage limit would delete now, for the question before it is
/// chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RecordingsOverLimit {
    /// How many recordings go; each entry has one, and the audio of its
    /// spoken instruction goes with it.
    pub recordings: u32,
    /// When the oldest of them was made (Unix seconds); `None`: none goes.
    pub oldest: Option<i64>,
}

impl HistoryManager {
    /// What the storage limit `limit` would delete now; touches nothing.
    pub fn count_over_limit(&self, limit: RecordingStorageLimit) -> Result<RecordingsOverLimit> {
        let conn = self.get_connection()?;
        let (ids, oldest) = self.over_limit(&conn, limit)?;
        Ok(RecordingsOverLimit {
            recordings: u32::try_from(ids.len()).unwrap_or(u32::MAX),
            oldest,
        })
    }

    /// The entries whose recordings `limit` deletes, the oldest first, and
    /// when the oldest was made.
    fn over_limit(
        &self,
        conn: &Connection,
        limit: RecordingStorageLimit,
    ) -> Result<(Vec<i64>, Option<i64>)> {
        let recordings = Self::stored_recordings_with_conn(conn, self.recordings_dir())?;
        let ids = recordings_to_remove(&recordings, limit.bytes());
        let oldest = ids
            .first()
            .and_then(|first| recordings.iter().find(|recording| recording.id == *first))
            .map(|recording| recording.timestamp);
        Ok((ids, oldest))
    }

    /// Keep the recordings within the storage limit: the oldest that are
    /// neither starred nor transcribed files go first. Their entries and
    /// transcripts stay; the entries say the recording was removed.
    pub fn apply_storage_limit(&self) -> Result<()> {
        let limit = (self.storage_limit)();
        let mut conn = self.get_connection()?;
        let remove = self.write_on(&mut conn, |conn| {
            let (remove, _) = self.over_limit(conn, limit)?;
            let now = Utc::now().timestamp();
            Self::remove_recordings_with_conn(conn, self.recordings_dir(), &remove, now)?;
            Ok(remove)
        })?;
        if remove.is_empty() {
            return Ok(());
        }
        info!(
            "Removed {} recording(s) to stay within the storage limit",
            remove.len()
        );
        for id in remove {
            self.emit_updated(&conn, id);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

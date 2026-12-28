//! The recordings' storage limit, applied to History and counted before it
//! is chosen: both by [`over_limit`], whose rule is
//! `history::recordings_to_remove`. The count also takes the recordings a
//! clearing hides until its "Undo" is over, since the next dictation applies
//! the limit without a question to what came back: nothing goes that the
//! question didn't count, and exactly that goes where nothing is hidden.

use crate::history::{recordings_to_remove, HistoryManager, StoredRecording};
use anyhow::Result;
use chrono::Utc;
use danywhere_core::settings::RecordingStorageLimit;
use log::{debug, info};
use serde::{Deserialize, Serialize};
use specta::Type;

/// What a storage limit would delete now if every clearing under way were
/// taken back, for the question before it is chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RecordingsOverLimit {
    /// How many recordings go; each entry has one, and the audio of its
    /// spoken instruction goes with it.
    pub recordings: u32,
    /// When the oldest of them was made (Unix seconds); `None`: none goes.
    pub oldest: Option<i64>,
}

impl HistoryManager {
    /// What the storage limit `limit` would delete now, the recordings a
    /// clearing hides counted as if they were back; touches nothing.
    pub fn count_over_limit(&self, limit: RecordingStorageLimit) -> Result<RecordingsOverLimit> {
        let conn = self.get_connection()?;
        let recordings =
            Self::stored_and_hidden_recordings_with_conn(&conn, self.recordings_dir())?;
        let (ids, oldest) = over_limit(&recordings, limit);
        Ok(RecordingsOverLimit {
            recordings: u32::try_from(ids.len()).unwrap_or(u32::MAX),
            oldest,
        })
    }

    /// Keep the recordings within the storage limit: the oldest that are
    /// neither starred nor transcribed files go first. Their entries and
    /// transcripts stay; the entries say the recording was removed. While
    /// the start has yet to convert the WAV recordings, nothing goes: the
    /// conversion's end applies the limit.
    pub fn apply_storage_limit(&self) -> Result<()> {
        if self
            .conversion_waits
            .load(std::sync::atomic::Ordering::Acquire)
        {
            debug!("The storage limit waits until the WAV recordings are converted");
            return Ok(());
        }
        let limit = (self.storage_limit)();
        let mut conn = self.get_connection()?;
        let remove = self.write_on(&mut conn, |conn| {
            let recordings = Self::stored_recordings_with_conn(conn, self.recordings_dir())?;
            let (remove, _) = over_limit(&recordings, limit);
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

/// The entries of `recordings` whose recordings `limit` deletes, the oldest
/// first, and when the oldest was made.
fn over_limit(
    recordings: &[StoredRecording],
    limit: RecordingStorageLimit,
) -> (Vec<i64>, Option<i64>) {
    let ids = recordings_to_remove(recordings, limit.bytes());
    let oldest = ids
        .first()
        .and_then(|first| recordings.iter().find(|recording| recording.id == *first))
        .map(|recording| recording.timestamp);
    (ids, oldest)
}

#[cfg(test)]
mod missing_tests;
#[cfg(test)]
mod order_tests;
#[cfg(test)]
mod sequence_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod unreadable_tests;

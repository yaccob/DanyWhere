//! The texts of the entries deleted for good in the last moments. A version
//! deleted before that may still come back with "Undo", out of the window's
//! hands (`history_versions::deleted`), and the request it keeps may hold the
//! text of such an entry: it comes back without it, as the requests in the
//! database lost it when the entry went (`scrub_kept_requests`).

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use danywhere_core::history_clear::{scrub_deleted_context, UNDO_SECONDS};
use danywhere_core::history_versions::HistoryVersion;

/// How long a version deleted before may take to come back: its own time, and
/// the one it is offered again for after an "Undo" that failed, with room.
const KEPT_FOR: Duration = Duration::from_secs(3 * UNDO_SECONDS);

type Texts = HashMap<i64, Vec<String>>;

/// Kept in memory only, and no longer than [`KEPT_FOR`] once anything is
/// added or asked for.
#[derive(Default)]
pub(crate) struct DeletedLately(Mutex<Vec<(Instant, Texts)>>);

impl DeletedLately {
    pub(crate) fn add(&self, deleted: Texts) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(at, _)| at.elapsed() < KEPT_FOR);
        if !deleted.is_empty() {
            kept.push((Instant::now(), deleted));
        }
    }

    /// `versions` without the texts of those entries in their requests.
    pub(crate) fn taken_out_of(&self, versions: &[HistoryVersion]) -> Vec<HistoryVersion> {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(at, _)| at.elapsed() < KEPT_FOR);
        let mut versions = versions.to_vec();
        for (_, deleted) in kept.iter() {
            let scrubbed = serde_json::to_string(&versions)
                .ok()
                .and_then(|stored| scrub_deleted_context(&stored, deleted))
                .and_then(|scrubbed| serde_json::from_str(&scrubbed).ok());
            versions = scrubbed.unwrap_or(versions);
        }
        versions
    }
}

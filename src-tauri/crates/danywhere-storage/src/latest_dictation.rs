//! DanyWhere: the most recent dictation, as "Paste Last Transcript", "Copy
//! Last Transcript" and the "Insert Last Dictation" service deliver it, from
//! the History (moved from `delivery` in strand W4c, 2026-12-02, which is
//! core code now; into danywhere-storage in strand A1). The app's
//! `last_dictation` finds the History in its state and asks here.

use log::{error, warn};

use crate::history::HistoryManager;
use danywhere_core::history_entry::HistoryEntry;

/// The most recent completed dictation in `history` and its text (the
/// post-processed text if there is one), or `None` when there is none or it
/// is empty: what "Paste Last Transcript", "Copy Last Transcript" and the
/// "Insert Last Dictation" service deliver.
pub fn latest_entry_and_text_in(history: &HistoryManager) -> Option<(HistoryEntry, String)> {
    let entry = match history.get_latest_completed_entry() {
        Ok(Some(entry)) => entry,
        Ok(None) => {
            warn!("No transcript to deliver yet.");
            return None;
        }
        Err(err) => {
            error!("Failed to fetch the last transcript: {}", err);
            return None;
        }
    };
    let text = danywhere_core::history_versions::entry_text(&entry).to_string();
    if text.trim().is_empty() {
        warn!("Last transcript is empty; nothing to deliver.");
        return None;
    }
    Some((entry, text))
}

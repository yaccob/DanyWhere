//! DanyWhere: the most recent dictation, as "Paste Last Transcript", "Copy
//! Last Transcript" and the "Insert Last Dictation" service deliver it, from
//! the History (moved from `delivery` in strand W4c, 2026-12-02, which is
//! core code now).

use std::sync::Arc;

use log::{error, warn};
use tauri::{AppHandle, Manager};

use crate::history_entry::HistoryEntry;
use crate::managers::history::HistoryManager;

/// The most recent completed dictation and its text (the post-processed
/// text if there is one), or `None` when there is none or it is empty:
/// what "Paste Last Transcript", "Copy Last Transcript" and the "Insert
/// Last Dictation" service deliver ([`latest_entry_and_text_in`]).
pub fn latest_entry_and_text(app: &AppHandle) -> Option<(HistoryEntry, String)> {
    latest_entry_and_text_in(&app.state::<Arc<HistoryManager>>())
}

/// [`latest_entry_and_text`] from `history`.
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
    let text = crate::history_versions::entry_text(&entry).to_string();
    if text.trim().is_empty() {
        warn!("Last transcript is empty; nothing to deliver.");
        return None;
    }
    Some((entry, text))
}

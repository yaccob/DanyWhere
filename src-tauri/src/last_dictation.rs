//! DanyWhere: the most recent dictation for "Paste Last Transcript", "Copy
//! Last Transcript" and the "Insert Last Dictation" service. The lookup is
//! danywhere-storage's (`latest_dictation`, strand A1); this module only
//! finds the History in the app's state.

use std::sync::Arc;

use tauri::{AppHandle, Manager};

use danywhere_core::history_entry::HistoryEntry;
use danywhere_storage::history::HistoryManager;
use danywhere_storage::latest_dictation::latest_entry_and_text_in;

/// The most recent completed dictation and its text, or `None`
/// ([`latest_entry_and_text_in`]).
pub fn latest_entry_and_text(app: &AppHandle) -> Option<(HistoryEntry, String)> {
    latest_entry_and_text_in(&app.state::<Arc<HistoryManager>>())
}

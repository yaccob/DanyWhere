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

/// DanyWhere: entry `entry_id`'s text went in again, or on the clipboard:
/// the text pieces its dictation put in with it are used up in the
/// collection, where they are still collected
/// (`ContextCollection::use_up`), so the next dictation doesn't put them in
/// a second time.
pub fn text_went_in(app: &AppHandle, entry_id: i64) {
    let ids = app
        .state::<Arc<HistoryManager>>()
        .entry_text_pieces_or_none(entry_id)
        .piece_ids();
    if ids.is_empty() {
        return;
    }
    if let Some(collection) =
        app.try_state::<Arc<danywhere_core::context_collection::ContextCollection>>()
    {
        danywhere_core::context_collection::listing::use_up(
            &collection,
            &ids,
            &crate::app_ports::AppSide::of(app),
        );
    }
}

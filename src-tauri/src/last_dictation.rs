//! DanyWhere: the most recent dictation for "Paste Last Transcript", "Copy
//! Last Transcript" and the "Insert Last Dictation" service. The lookup is
//! danywhere-storage's (`latest_dictation`, strand A1); this module only
//! finds the History in the app's state.

use std::sync::Arc;

use tauri::{AppHandle, Manager};

use danywhere_storage::history::HistoryManager;
use danywhere_storage::latest_dictation::{latest_dictation_in, LatestDictation};

/// The most recent completed dictation, its text and whether its text
/// pieces stand in it, or `None` ([`latest_dictation_in`]).
pub fn latest_dictation(app: &AppHandle) -> Option<LatestDictation> {
    latest_dictation_in(&app.state::<Arc<HistoryManager>>())
}

/// DanyWhere: entry `entry_id`'s text went in again, or on the clipboard:
/// the text pieces its dictation put in with it follow the text rule of
/// the exit that dictation took, as History keeps it with them
/// (`EntryTextPieces::after_use`; disabled for an entry from before), where
/// they are still collected (`ContextCollection::disable_after_use_by`), so
/// the next dictation doesn't put them in a second time.
pub fn text_went_in(app: &AppHandle, entry_id: i64) {
    let kept = app
        .state::<Arc<HistoryManager>>()
        .entry_text_pieces_or_none(entry_id);
    let ids = kept.piece_ids();
    if ids.is_empty() {
        return;
    }
    if let Some(collection) =
        app.try_state::<Arc<danywhere_core::context_collection::ContextCollection>>()
    {
        danywhere_core::context_collection::listing::disable_after_use_by(
            &collection,
            &ids,
            &kept.after_use(),
            &crate::app_ports::AppSide::of(app),
        );
    }
}

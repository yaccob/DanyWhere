//! DanyWhere: the most recent dictation, as "Paste Last Transcript", "Copy
//! Last Transcript" and the "Insert Last Dictation" service deliver it, from
//! the History (moved from `delivery` in strand W4c, 2026-12-02, which is
//! core code now; into danywhere-storage in strand A1). The app's
//! `last_dictation` finds the History in its state and asks here.

use log::{error, warn};

use crate::history::HistoryManager;
use danywhere_core::history_entry::HistoryEntry;

/// How many of the newest dictations are looked at for one with a text.
const LOOK_BACK: usize = 50;

/// The most recent completed dictation in `history` and its text as it went
/// in (the post-processed text if there is one, else the transcript with
/// its text pieces, `history_versions::entry_text_with_pieces`), or `None`
/// when there is none: what "Paste Last Transcript", "Copy Last Transcript"
/// and the "Insert Last Dictation" service deliver. A dictation that came to
/// no text at all (an instruction alone that gave none) is passed over, and
/// one with a text but nothing spoken (an instruction alone that did) isn't.
pub fn latest_entry_and_text_in(history: &HistoryManager) -> Option<(HistoryEntry, String)> {
    latest_dictation_in(history).map(|last| (last.entry, last.text))
}

/// DanyWhere: the most recent dictation as [`latest_entry_and_text_in`]
/// finds it, with whether its text pieces stand in its text.
pub struct LatestDictation {
    pub entry: HistoryEntry,
    pub text: String,
    /// The entry's text pieces stand in `text`: once it went in or on the
    /// clipboard they are disabled (`history_versions::EntryText::pieces_in`).
    pub pieces_in: bool,
}

/// See [`latest_entry_and_text_in`].
pub fn latest_dictation_in(history: &HistoryManager) -> Option<LatestDictation> {
    let entries = match history.latest_dictations(LOOK_BACK) {
        Ok(entries) => entries,
        Err(err) => {
            error!("Failed to fetch the last transcript: {}", err);
            return None;
        }
    };
    let found = entries.into_iter().find_map(|entry| {
        let pieces = history.entry_text_pieces_or_none(entry.id);
        let text = danywhere_core::history_versions::entry_text_with_pieces(&entry, &pieces);
        (!text.text.trim().is_empty()).then_some(LatestDictation {
            entry,
            text: text.text,
            pieces_in: text.pieces_in,
        })
    });
    if found.is_none() {
        warn!("No transcript to deliver yet.");
    }
    found
}

#[cfg(test)]
mod tests;

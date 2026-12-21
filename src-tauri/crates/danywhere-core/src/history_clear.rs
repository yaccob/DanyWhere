//! DanyWhere: clearing History, as values: which entries a clearing takes
//! ([`ClearScope`], [`ClearRequest`]), what the question before it names
//! ([`ClearCount`]), and what becomes of the requests newer entries kept
//! once an entry they sent along as context is deleted
//! ([`scrub_deleted_context`]).
//!
//! The storage does the rest (`danywhere-storage`'s `history_clear`): the
//! entries are hidden at once and come back with "Undo" for
//! [`UNDO_SECONDS`]; after that, when the app quits, or at the next start at
//! the latest they are deleted, with nothing of them left readable in the
//! database.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use crate::history_entry::HistoryEntry;

/// How long a clearing can be taken back (the user's decision on the
/// design of clearing History).
pub const UNDO_SECONDS: u64 = 10;

/// What a deleted entry's text becomes in a request a newer entry kept.
pub const DELETED_MARK: &str = "(deleted)";

/// The entries a clearing takes.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ClearScope {
    /// Every entry.
    All,
    /// The entries made before `before` (Unix seconds).
    OlderThan { before: i64 },
    /// Exactly these entries, as a filter showed them: by their ids, never
    /// by asking the filter again, so an entry that came in meanwhile isn't
    /// among them.
    Entries { ids: Vec<i64> },
}

/// A clearing as the question before it set it up.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ClearRequest {
    pub scope: ClearScope,
    /// Also the entries with ★, which stay otherwise.
    pub include_saved: bool,
    /// Only the recordings: the entries and their texts stay.
    pub recordings_only: bool,
    /// The newest entry the question counted ([`ClearCount::newest`]): one
    /// that came in while it was open isn't among them. `None`: whatever is
    /// there when it is carried out.
    pub counted_up_to: Option<i64>,
}

/// What a clearing would take, for its question: `entries` in its scope
/// (with a recording, for one of recordings only), `saved` of them with ★.
/// Without [`ClearRequest::include_saved`] `entries - saved` go.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
pub struct ClearCount {
    pub entries: u32,
    pub saved: u32,
    /// The newest of them, for [`ClearRequest::counted_up_to`].
    pub newest: Option<i64>,
    /// How many databases an earlier start set aside as unreadable
    /// (`history.unreadable-…`) a clearing of everything with ★ deletes too,
    /// which the question names; the count is the same for every request.
    pub set_aside: u32,
}

/// A clearing under way: hidden, and deleted once it is finished.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ClearBatch {
    /// What "Undo" names.
    pub batch: i64,
    /// How many entries it hid (or whose recordings it took).
    pub count: u32,
}

/// What a deleted entry ever said: every version's text and the columns
/// beside them, without empty ones, longest first.
pub fn texts_of(entry: &HistoryEntry) -> Vec<String> {
    let mut texts: Vec<String> = entry
        .versions
        .iter()
        .map(|version| version.text.clone())
        .chain([entry.transcription_text.clone()])
        .chain(entry.post_processed_text.clone())
        .chain([crate::history_versions::entry_text(entry).to_string()])
        .filter(|text| !text.trim().is_empty())
        .collect();
    texts.sort_by_key(|text| std::cmp::Reverse(text.len()));
    texts.dedup();
    texts
}

/// A text shorter than this, in characters, is replaced in a kept request
/// only where it stands as an earlier dictation of its own: anywhere else
/// it would take the same letters of the request's own words.
const LOOSE_AT_LEAST: usize = 4;

/// `stored`, a column of an entry that keeps requests (its versions or its
/// failed step, as JSON), with the texts of the `deleted` entries replaced
/// by [`DELETED_MARK`] wherever a request names one of them among the
/// entries it sent along as context (`context_entry_ids`), and in a job's
/// earlier dictations (`earlier`), which name no entry. `None` where nothing
/// changed or the column isn't JSON.
pub fn scrub_deleted_context(stored: &str, deleted: &HashMap<i64, Vec<String>>) -> Option<String> {
    if deleted.is_empty() {
        return None;
    }
    let mut value: Value = serde_json::from_str(stored).ok()?;
    scrub(&mut value, deleted).then(|| value.to_string())
}

fn scrub(value: &mut Value, deleted: &HashMap<i64, Vec<String>>) -> bool {
    match value {
        Value::Array(items) => items
            .iter_mut()
            .fold(false, |changed, item| scrub(item, deleted) | changed),
        Value::Object(fields) => {
            let mut changed = false;
            let named: Vec<&Vec<String>> = match fields.get("context_entry_ids") {
                Some(Value::Array(ids)) => ids
                    .iter()
                    .filter_map(|id| id.as_i64().and_then(|id| deleted.get(&id)))
                    .collect(),
                _ => Vec::new(),
            };
            if !named.is_empty() {
                for key in ["system", "user"] {
                    if let Some(Value::String(text)) = fields.get_mut(key) {
                        let scrubbed = scrub_text(text, &named);
                        if scrubbed != *text {
                            *text = scrubbed;
                            changed = true;
                        }
                    }
                }
            }
            if let Some(Value::Array(earlier)) = fields.get_mut("earlier") {
                for item in earlier.iter_mut() {
                    if let Value::String(text) = item {
                        if deleted
                            .values()
                            .any(|texts| texts.iter().any(|t| t.trim() == text.trim()))
                        {
                            *text = DELETED_MARK.to_string();
                            changed = true;
                        }
                    }
                }
            }
            for (key, field) in fields.iter_mut() {
                if key != "earlier" {
                    changed |= scrub(field, deleted);
                }
            }
            changed
        }
        _ => false,
    }
}

/// `text` with each of `texts` replaced: first where it stands as an
/// earlier dictation of the fixed form (`llm_request`), then, for a text of
/// [`LOOSE_AT_LEAST`] characters or more, wherever it stands, as written
/// and as the request defused it.
fn scrub_text(text: &str, named: &[&Vec<String>]) -> String {
    let mut out = text.to_string();
    for texts in named {
        for deleted in texts.iter() {
            let cleaned = crate::llm_request::clean(deleted);
            out = out.replace(
                &format!("\">\n{cleaned}\n</earlier>"),
                &format!("\">\n{DELETED_MARK}\n</earlier>"),
            );
            if deleted.trim().chars().count() >= LOOSE_AT_LEAST {
                out = out.replace(&cleaned, DELETED_MARK);
                out = out.replace(deleted.as_str(), DELETED_MARK);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;

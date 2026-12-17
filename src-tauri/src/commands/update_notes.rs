//! DanyWhere: what is new in the versions up to the newest, read before the
//! update from the newest release's `release-notes.json`
//! (`danywhere_core::update_notes`, the request in `danywhere_llm`'s
//! `update_notes`). The window asks only after `latest.json` named a newer
//! version or the person asked; installing goes on without the notes.

use danywhere_core::update_notes::{NotesFailure, NotesKept, VersionNotes};
use danywhere_llm::update_notes::NotesRequest;
use tauri::State;

/// The notes of every version, newest first, for `version`, the newest one
/// `latest.json` named: asked from the net once per version, or why there
/// are none.
#[tauri::command]
#[specta::specta]
pub async fn get_update_notes(
    version: String,
    kept: State<'_, NotesKept>,
) -> Result<Vec<VersionNotes>, NotesFailure> {
    kept.notes_for(&version, &NotesRequest::github())
        .await
        .map(|notes| notes.as_ref().clone())
}

//! DanyWhere: the collected context as the settings list and remove it
//! (`danywhere_core::context_collection::listing`). Each change tells the
//! window with `CollectedContextChanged`; the list with its texts goes to
//! the window only when it asks with `get_collected_context`. An error
//! names a reason, never a text.

use std::sync::Arc;

use danywhere_core::context_collection::listing::{self, CollectedContext};
use danywhere_core::context_collection::{BroughtBack, ContextCollection, RemovedPieces, Role};
use danywhere_core::context_keys::ContextKeyHost;
use danywhere_core::selection_request::own_window::{AskedSelections, WindowSelection};
use tauri::{AppHandle, Manager};

use crate::app_ports::AppSide;

/// The app's collection; none when the app's data folder was unknown at
/// the start (`lib.rs`).
fn collection(app: &AppHandle) -> Option<Arc<ContextCollection>> {
    app.try_state::<Arc<ContextCollection>>()
        .map(|state| state.inner().clone())
}

/// Which kinds of pieces the collection holds now; none without one.
pub(super) fn kinds_now(app: &AppHandle) -> danywhere_core::prompt_along::Collected {
    collection(app)
        .map(|collection| danywhere_core::prompt_along::Collected::of(&collection.pieces()))
        .unwrap_or_default()
}

/// Shown by the settings after a notice's title, as the window names them.
const NONE_IN_THIS_RUN: &str = "there are no pieces in this run";

/// Whether the pieces' adding keys can read a selection on this system
/// (`danywhere_core::selection_request::reads_on_request`); where it
/// can't, the settings show the three shortcuts of the pieces switched off
/// and the group "Pieces" says so.
#[tauri::command]
#[specta::specta]
pub fn get_selection_on_request() -> bool {
    danywhere_core::settings::system_reads_selection()
}

/// DanyWhere's own window has `text` selected now. Linux's primary
/// selection on Wayland names no owner, so this is how a request for "Add
/// to Text" or "Add to Context" tells a selection in this window from
/// another program's (`danywhere_platform::selected_text::OwnWindowSelection`).
/// Kept as a hash; never logged.
#[tauri::command]
#[specta::specta]
pub fn note_own_selection(app: AppHandle, text: String) {
    if let Some(reader) =
        app.try_state::<Arc<danywhere_platform::selected_text::RequestedSelection>>()
    {
        reader.note_own_window_selection(&text);
    }
}

/// The window's answer to `OwnSelectionAsked`: what is selected in the text
/// field with the focus (`danywhere_core::selection_request::own_window`).
/// Never logged.
#[tauri::command]
#[specta::specta]
pub fn answer_own_selection(app: AppHandle, asked: u32, selection: WindowSelection) {
    if let Some(selections) = app.try_state::<AskedSelections>() {
        selections.answer(asked, selection);
    }
}

/// Both collections, each in its order, with their tallies and why the
/// file couldn't be used, if it couldn't.
#[tauri::command]
#[specta::specta]
pub fn get_collected_context(app: AppHandle) -> CollectedContext {
    listing::listing(collection(&app).as_deref())
}

/// Removes the piece with the id `id` (one that is gone changes nothing)
/// and returns the collection as it is now.
#[tauri::command]
#[specta::specta]
pub fn remove_collected_piece(app: AppHandle, id: String) -> Result<CollectedContext, String> {
    let collection = collection(&app).ok_or(NONE_IN_THIS_RUN)?;
    listing::remove_piece(&collection, &id, &AppSide::of(&app)).map_err(|error| error.to_string())
}

/// Switches the disabled text piece with the id `id` on again, so the next
/// dictation takes it, and returns the collection as it is now.
#[tauri::command]
#[specta::specta]
pub fn enable_collected_piece(app: AppHandle, id: String) -> Result<CollectedContext, String> {
    let collection = collection(&app).ok_or(NONE_IN_THIS_RUN)?;
    listing::enable_piece(&collection, &id, &AppSide::of(&app)).map_err(|error| error.to_string())
}

/// Removes every piece, every file set aside and a file that couldn't be
/// opened, and returns the collection as it is now.
#[tauri::command]
#[specta::specta]
pub fn remove_all_collected_context(app: AppHandle) -> Result<CollectedContext, String> {
    let collection = collection(&app).ok_or(NONE_IN_THIS_RUN)?;
    listing::remove_all(&collection, &AppSide::of(&app)).map_err(|error| error.to_string())
}

/// What was removed a moment ago and can still be brought back, the newest
/// last, for the window's notices with "Undo", whoever removed it.
#[tauri::command]
#[specta::specta]
pub fn get_removed_pieces(app: AppHandle) -> Vec<RemovedPieces> {
    collection(&app)
        .map(|collection| collection.removed_lately())
        .unwrap_or_default()
}

/// Brings back what the removal `removal` took, for the window's "Undo";
/// false: its time is over (true also where they are back already). The page
/// lists the pieces again on `CollectedContextChanged`.
#[tauri::command]
#[specta::specta]
pub fn bring_back_pieces(app: AppHandle, removal: u32) -> Result<bool, String> {
    let collection = collection(&app).ok_or(NONE_IN_THIS_RUN)?;
    let side = AppSide::of(&app);
    listing::bring_back(&collection, removal, side.now_ms(), &side)
        .map(|back| back != BroughtBack::TooLate)
        .map_err(|error| error.to_string())
}

/// The overlay's "Undo" for the removal `removal`: returns at once, and the
/// overlay says what came of it.
#[tauri::command]
#[specta::specta]
pub fn bring_back_from_overlay(app: AppHandle, removal: u32) {
    crate::app_ports::context_keys::bring_back(&app, removal);
}

/// Puts the piece with the id `id` into `role` at `index` among that
/// collection's pieces (past the last: last), as dragging it or its
/// buttons on the page do, and returns the collection as it is now.
#[tauri::command]
#[specta::specta]
pub fn place_collected_piece(
    app: AppHandle,
    id: String,
    role: Role,
    index: u32,
) -> Result<CollectedContext, String> {
    let collection = collection(&app).ok_or(NONE_IN_THIS_RUN)?;
    listing::place_piece(&collection, &id, role, index as usize, &AppSide::of(&app))
        .map_err(|error| error.to_string())
}

/// Removes every piece of `role` ("Clear Text", "Clear Context"); the
/// other collection stays. Returns the collection as it is now.
#[tauri::command]
#[specta::specta]
pub fn clear_collected_role(app: AppHandle, role: Role) -> Result<CollectedContext, String> {
    let collection = collection(&app).ok_or(NONE_IN_THIS_RUN)?;
    listing::clear_role(&collection, role, &AppSide::of(&app)).map_err(|error| error.to_string())
}

//! Commands of the History window: box heights, an entry's versions, the
//! search, and the entries that go along as context. Each takes what it
//! needs from the app and calls the core function that does the work.

use std::sync::Arc;

use tauri::{AppHandle, State};

use crate::settings_store::update_settings;
use danywhere_core::dictation_context;
use danywhere_core::dictation_context::DictationContextSettings;
use danywhere_core::history_box;
use danywhere_core::history_box::HistoryBoxKind;
use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::history_search::{HistorySearchQuery, KnownProfile};
use danywhere_core::history_versions::SaveVersionMode;
use danywhere_storage::history::{HistoryManager, PaginatedHistory};

/// Sets the height a History text box of `kind` may grow to, in pixels;
/// `None` puts the kind back to its default.
#[tauri::command]
#[specta::specta]
pub fn change_history_box_height_setting(
    app: AppHandle,
    kind: HistoryBoxKind,
    height: Option<u32>,
) -> Result<(), String> {
    update_settings(&app, |settings| {
        history_box::set_box_height(settings, kind, height);
        Ok(())
    })?;
    Ok(())
}

/// Runs `change` of an entry on a thread for blocking work: it waits for a
/// clearing's step under way, which may take seconds
/// (`danywhere_storage::history_clear`), and the main thread never does.
async fn change_entry(
    history: &Arc<HistoryManager>,
    change: impl FnOnce(&HistoryManager) -> anyhow::Result<HistoryEntry> + Send + 'static,
) -> std::result::Result<HistoryEntry, String> {
    let history = Arc::clone(history);
    danywhere_core::runtime::spawn_blocking(move || change(&history))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Saves the user's `text`, an edit of version `base` of the entry:
/// `replace` changes the top version (only the top), `new` puts a new
/// version on top. Errors: `blank`, `not_top` (replacing a version below
/// the top), `no_such_version`, or the database's message.
#[tauri::command]
#[specta::specta]
pub async fn save_history_version(
    history: State<'_, Arc<HistoryManager>>,
    id: i64,
    base: u32,
    text: String,
    mode: SaveVersionMode,
) -> std::result::Result<HistoryEntry, String> {
    change_entry(&history, move |history| {
        history.save_version(id, base, &text, mode)
    })
    .await
}

/// Deletes version `index` of the entry, without asking: any version, the
/// transcription too. Errors: `last_version` (the only one),
/// `no_such_version`, or the database's message.
#[tauri::command]
#[specta::specta]
pub async fn delete_history_version(
    history: State<'_, Arc<HistoryManager>>,
    id: i64,
    index: u32,
) -> std::result::Result<HistoryEntry, String> {
    change_entry(&history, move |history| history.delete_version(id, index)).await
}

/// Moves version `from` of the entry to place `to` (counted from the
/// bottom, as it is afterwards); the top one is the entry's result. Errors:
/// `no_such_version`, or the database's message.
#[tauri::command]
#[specta::specta]
pub async fn move_history_version(
    history: State<'_, Arc<HistoryManager>>,
    id: i64,
    from: u32,
    to: u32,
) -> std::result::Result<HistoryEntry, String> {
    change_entry(&history, move |history| history.move_version(id, from, to)).await
}

/// Saves the settings for context from earlier dictations. Errors: `invalid`
/// when a number is out of range.
#[tauri::command]
#[specta::specta]
pub fn set_dictation_context_settings(
    app: AppHandle,
    value: DictationContextSettings,
) -> Result<(), String> {
    update_settings(&app, |settings| {
        dictation_context::set_context_settings(settings, value)
    })?;
    Ok(())
}

/// The History filtered to one window (the criterion context is chosen by).
#[tauri::command]
#[specta::specta]
pub fn get_history_entries_in_window(
    history: State<'_, Arc<HistoryManager>>,
    app_id: String,
    title: String,
) -> Result<Vec<HistoryEntry>, String> {
    danywhere_storage::history_context::history_in_window(&history, &app_id, &title)
}

/// How many entries History has of the app `app_id`, whatever their window:
/// the number beside History's "same app" filter.
#[tauri::command]
#[specta::specta]
pub fn count_history_entries_in_app(
    history: State<'_, Arc<HistoryManager>>,
    app_id: String,
) -> Result<u32, String> {
    danywhere_storage::history_context::history_count_in_app(&history, &app_id)
}

/// The entries that went along as context, for the History to show them.
#[tauri::command]
#[specta::specta]
pub fn get_history_entries_by_ids(
    history: State<'_, Arc<HistoryManager>>,
    ids: Vec<i64>,
) -> Result<Vec<HistoryEntry>, String> {
    danywhere_storage::history_context::history_by_ids(&history, &ids)
}

/// One page of History's entries that match `query`, newest first, older
/// than the entry `cursor` (`None`: from the newest). Errors:
/// `invalid_text_pattern`, `invalid_app_pattern` or `invalid_title_pattern`
/// when that field's regular expression doesn't compile.
#[tauri::command]
#[specta::specta]
pub async fn search_history_entries(
    history: State<'_, Arc<HistoryManager>>,
    query: HistorySearchQuery,
    cursor: Option<i64>,
    limit: usize,
) -> Result<PaginatedHistory, String> {
    let history = Arc::clone(&history);
    danywhere_core::runtime::spawn_blocking(move || {
        danywhere_storage::history_query::search_page(&history, &query, cursor, limit)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// How many of History's entries match `query`, all of them: the number
/// History's search shows. Asked beside the first page, never before it.
/// Errors as for [`search_history_entries`].
#[tauri::command]
#[specta::specta]
pub async fn count_history_search_matches(
    history: State<'_, Arc<HistoryManager>>,
    query: HistorySearchQuery,
) -> Result<u32, String> {
    let history = Arc::clone(&history);
    danywhere_core::runtime::spawn_blocking(move || {
        danywhere_storage::history_query::search_count(&history, &query)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The profiles History's entries name, each once, with the name its newest
/// entry keeps and when that was made, newest first: History's choice
/// "Profile" lists those the settings no longer have as deleted.
#[tauri::command]
#[specta::specta]
pub async fn get_history_profiles(
    history: State<'_, Arc<HistoryManager>>,
) -> Result<Vec<KnownProfile>, String> {
    let history = Arc::clone(&history);
    danywhere_core::runtime::spawn_blocking(move || {
        danywhere_storage::history_query::history_profiles(&history)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Whether the entry `id` matches `query`: a new or changed entry joins a
/// search History shows only if it does. Errors as for
/// [`search_history_entries`].
#[tauri::command]
#[specta::specta]
pub async fn history_entry_matches_search(
    history: State<'_, Arc<HistoryManager>>,
    id: i64,
    query: HistorySearchQuery,
) -> Result<bool, String> {
    danywhere_storage::history_query::entry_matches_query(&history, id, &query)
}

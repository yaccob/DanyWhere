//! Commands of the word lists. Each passes the app to the core's
//! `word_lists`, which changes the settings and tells the window and the
//! tray.

use super::profile_values::change;
use crate::app_ports::AppSide;
use tauri::AppHandle;

use danywhere_core::profile_layers::Scope;
use danywhere_core::word_lists;
use danywhere_core::word_lists::{DeletedWordList, RemovedWords, WordList, WordsOf};

#[tauri::command]
#[specta::specta]
pub fn add_word_list(app: AppHandle, name: String) -> Result<WordList, String> {
    let now = chrono::Utc::now().timestamp_millis();
    word_lists::change(&AppSide::of(&app), |settings| {
        word_lists::add_list(settings, &name, now)
    })
}

#[tauri::command]
#[specta::specta]
pub fn rename_word_list(app: AppHandle, id: String, name: String) -> Result<(), String> {
    word_lists::change(&AppSide::of(&app), |settings| {
        word_lists::rename_list(settings, &id, &name)
    })
}

#[tauri::command]
#[specta::specta]
pub fn set_word_list_words(app: AppHandle, id: String, words: Vec<String>) -> Result<(), String> {
    word_lists::change(&AppSide::of(&app), |settings| {
        word_lists::set_words(settings, &id, words)
    })
}

/// DanyWhere: deletes a list of the defaults or of a profile, at once; what
/// [`restore_word_list`] needs for "Undo" is the answer. `earlier`: the
/// `order` of the last list deleted there that can still come back.
#[tauri::command]
#[specta::specta]
pub fn delete_word_list(
    app: AppHandle,
    scope: Scope,
    id: String,
    earlier: Vec<String>,
) -> Result<DeletedWordList, String> {
    change(&app, |settings| {
        word_lists::delete_list(settings, &scope, &id, &earlier)
    })
}

/// DanyWhere: takes a [`delete_word_list`] back.
#[tauri::command]
#[specta::specta]
pub fn restore_word_list(app: AppHandle, deleted: DeletedWordList) -> Result<(), String> {
    change(&app, |settings| {
        word_lists::restore_list(settings, &deleted)
    })
}

/// DanyWhere: removes a word from a list of the defaults or of a profile, at
/// once; what [`restore_words`] needs for "Undo" is the answer. `earlier`:
/// what was removed from the same list before and can still come back, which
/// the answer then holds too.
#[tauri::command]
#[specta::specta]
pub fn remove_word(
    app: AppHandle,
    scope: Scope,
    of: WordsOf,
    word: String,
    earlier: Option<RemovedWords>,
) -> Result<RemovedWords, String> {
    change(&app, |settings| {
        word_lists::remove_word(settings, &scope, &of, &word, earlier)
    })
}

/// DanyWhere: takes the removals of [`remove_word`] back.
#[tauri::command]
#[specta::specta]
pub fn restore_words(app: AppHandle, removed: RemovedWords) -> Result<(), String> {
    change(&app, |settings| {
        word_lists::restore_words(settings, &removed)
    })
}

#[tauri::command]
#[specta::specta]
pub fn set_active_word_list(app: AppHandle, id: Option<String>) -> Result<(), String> {
    word_lists::change(&AppSide::of(&app), |settings| {
        word_lists::set_active(settings, id.as_deref())
    })
}

/// DanyWhere: replaces the active profile's own word list, which always
/// applies in that profile, before `custom_words`.
#[tauri::command]
#[specta::specta]
pub fn update_profile_words(app: AppHandle, words: Vec<String>) -> Result<(), String> {
    word_lists::set_profile_words(&AppSide::of(&app), words)
}

//! Commands of the word lists. Each passes the app to the core's
//! `word_lists`, which changes the settings and tells the window and the
//! tray.

use crate::app_ports::AppSide;
use tauri::AppHandle;

use danywhere_core::word_lists;
use danywhere_core::word_lists::WordList;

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

#[tauri::command]
#[specta::specta]
pub fn delete_word_list(app: AppHandle, id: String) -> Result<(), String> {
    word_lists::change(&AppSide::of(&app), |settings| {
        word_lists::remove_list(settings, &id)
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

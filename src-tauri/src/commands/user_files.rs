//! Commands of the files a user edits by hand: the theme (`theme_file`) and
//! the sounds (`sound_file`), which the Debug page opens.

use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::theme_file;
use danywhere_audio::sound_file;
use danywhere_core::app_paths::AppPaths;

/// The theme file's CSS, or `null` while it is missing or unreadable (the
/// built-in styles alone). Never an error: a bad file must not break the UI.
#[tauri::command]
#[specta::specta]
pub fn get_user_theme(app: AppHandle) -> Option<String> {
    app.try_state::<theme_file::ThemeFileState>()?.css()
}

/// Opens the theme file in the system's default app for CSS files, writing
/// it first if it is missing (Debug page).
#[tauri::command]
#[specta::specta]
pub fn open_theme_file(app: AppHandle) -> Result<(), String> {
    let path = theme_file::path(&app).map_err(|e| format!("Failed to find the theme file: {e}"))?;
    theme_file::ensure_exists(&path).map_err(|e| format!("Failed to write the theme file: {e}"))?;
    app.opener()
        .open_path(path.to_string_lossy().to_string(), None::<String>)
        .map_err(|e| format!("Failed to open the theme file: {e}"))
}

/// Opens the sound file in the system's default app for it, writing it
/// first if it is missing (Debug page).
#[tauri::command]
#[specta::specta]
pub fn open_sound_file(app: AppHandle) -> Result<(), String> {
    let path = sound_file::path(&app.state::<AppPaths>())
        .map_err(|e| format!("Failed to find the sound file: {e}"))?;
    sound_file::ensure_exists(&path).map_err(|e| format!("Failed to write the sound file: {e}"))?;
    app.opener()
        .open_path(path.to_string_lossy().to_string(), None::<String>)
        .map_err(|e| format!("Failed to open the sound file: {e}"))
}

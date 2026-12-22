//! DanyWhere: "Reset All Settings" on the page Storage, and "Restore
//! Settings" there and on the first setup's first screen
//! (`danywhere_core::settings::reset`, `app_ports::settings_reset`).

use serde::Serialize;
use specta::Type;
use tauri::AppHandle;

use crate::app_ports::settings_reset;

/// The backup a restore brings back.
#[derive(Serialize, Debug, Clone, PartialEq, Type)]
pub struct SettingsBackup {
    /// When it was made, in milliseconds since the Unix epoch.
    pub made_at_ms: f64,
}

/// The backup before a reset, while there is one.
#[tauri::command]
#[specta::specta]
pub fn get_settings_backup(app: AppHandle) -> Option<SettingsBackup> {
    settings_reset::backup_made_at(&app).map(|made_at| SettingsBackup {
        made_at_ms: made_at as f64,
    })
}

/// Resets every setting after a backup, once a dictation under way ended,
/// and starts DanyWhere again. Fails with a code (`busy`,
/// `backup-not-written`) where nothing changed.
#[tauri::command]
#[specta::specta]
pub async fn reset_all_settings(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || settings_reset::reset_and_restart(&app))
        .await
        .map_err(|_| "busy".to_string())?
        .map(|_| ())
        .map_err(|failure| failure.code().to_string())
}

/// Brings back the settings of before the reset and starts DanyWhere
/// again. Fails with a code (`busy`, `no-backup`) where nothing changed.
#[tauri::command]
#[specta::specta]
pub async fn restore_settings(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || settings_reset::restore_and_restart(&app))
        .await
        .map_err(|_| "busy".to_string())?
        .map_err(|failure| failure.code().to_string())
}

/// Removes the backup before a reset.
#[tauri::command]
#[specta::specta]
pub fn delete_settings_backup(app: AppHandle) -> Result<(), String> {
    settings_reset::delete_backup(&app).map_err(|error| {
        log::warn!("The backup before a reset can't be removed: {error}");
        "not-deleted".to_string()
    })
}

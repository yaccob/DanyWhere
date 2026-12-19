//! The commands of the shortcuts: changing, resetting and recording a
//! binding, suspending them while one is recorded, the keyboard
//! implementation and the hold threshold.

use tauri::AppHandle;

use crate::shortcut::{self, BindingResponse, ImplementationChangeResult};
use danywhere_core::settings;

/// DanyWhere: runs `work` on a thread of the runtime's that may wait, never
/// on the main thread: a synchronous command runs there, and the shortcuts'
/// thread may be waiting for it (`shortcut::work`).
async fn off_main_thread<T: Send + 'static, E: From<String> + Send + 'static>(
    work: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> Result<T, E> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| E::from(format!("The shortcuts' work ended early: {e}")))?
}

#[tauri::command]
#[specta::specta]
pub async fn change_binding(
    app: AppHandle,
    id: String,
    binding: String,
) -> Result<BindingResponse, String> {
    off_main_thread(move || shortcut::change_binding_to(app, id, binding)).await
}

#[tauri::command]
#[specta::specta]
pub async fn reset_binding(app: AppHandle, id: String) -> Result<BindingResponse, String> {
    let binding = settings::get_stored_binding(&crate::settings_store::get_settings(&app), &id)?;
    off_main_thread(move || shortcut::change_binding_to(app, id, binding.default_binding)).await
}

/// Temporarily unregister all bindings while the user is recording a
/// shortcut in the UI. This avoids firing actions while keys are recorded.
#[tauri::command]
#[specta::specta]
pub async fn suspend_all_bindings(
    app: AppHandle,
) -> Result<(), danywhere_core::notices::ShortcutsFailure> {
    off_main_thread(move || shortcut::suspend_all_shortcuts(&app)).await
}

/// Re-register all bindings after the user has finished recording.
#[tauri::command]
#[specta::specta]
pub fn resume_all_bindings(app: AppHandle) -> Result<(), String> {
    shortcut::resume_all_shortcuts(&app);
    Ok(())
}

/// Change the keyboard implementation with runtime switching.
/// This will unregister all shortcuts from the old implementation,
/// validate shortcuts for the new implementation (resetting invalid ones to defaults),
/// and register them with the new implementation.
#[tauri::command]
#[specta::specta]
pub async fn change_keyboard_implementation_setting(
    app: AppHandle,
    implementation: String,
) -> Result<ImplementationChangeResult, danywhere_core::notices::ShortcutsFailure> {
    // DanyWhere: with the rollback to Tauri when handy-keys can't start
    // (`lifecycle::switch`).
    off_main_thread(move || shortcut::switch_keyboard_implementation(&app, &implementation)).await
}

#[tauri::command]
#[specta::specta]
pub fn change_hold_threshold_ms_setting(app: AppHandle, ms: u64) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.hold_threshold_ms = ms;
        Ok(())
    })?;
    // DanyWhere: the tap-through hold shortcuts keep the hold time they
    // were registered with.
    shortcut::handy_keys::hold_time_changed(&app, ms);
    Ok(())
}

/// Start key recording mode
#[tauri::command]
#[specta::specta]
pub async fn start_handy_keys_recording(
    app: AppHandle,
    binding_id: String,
) -> Result<(), danywhere_core::notices::ShortcutsFailure> {
    off_main_thread(move || shortcut::handy_keys::start_recording_for(app, binding_id)).await
}

/// Stop key recording mode
#[tauri::command]
#[specta::specta]
pub async fn stop_handy_keys_recording(app: AppHandle) -> Result<(), String> {
    off_main_thread(move || shortcut::handy_keys::stop_recording_for(app)).await
}

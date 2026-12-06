//! The commands of the shortcuts: changing, resetting and recording a
//! binding, suspending them while one is recorded, the keyboard
//! implementation and the hold threshold.

use tauri::AppHandle;

use crate::shortcut::{self, BindingResponse, ImplementationChangeResult};
use danywhere_core::settings;

#[tauri::command]
#[specta::specta]
pub fn change_binding(
    app: AppHandle,
    id: String,
    binding: String,
) -> Result<BindingResponse, String> {
    shortcut::change_binding_to(app, id, binding)
}

#[tauri::command]
#[specta::specta]
pub fn reset_binding(app: AppHandle, id: String) -> Result<BindingResponse, String> {
    let binding = settings::get_stored_binding(&crate::settings_store::get_settings(&app), &id)?;
    shortcut::change_binding_to(app, id, binding.default_binding)
}

/// Temporarily unregister all bindings while the user is recording a
/// shortcut in the UI. This avoids firing actions while keys are recorded.
#[tauri::command]
#[specta::specta]
pub fn suspend_all_bindings(app: AppHandle) -> Result<(), String> {
    shortcut::suspend_all_shortcuts(&app);
    Ok(())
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
pub fn change_keyboard_implementation_setting(
    app: AppHandle,
    implementation: String,
) -> Result<ImplementationChangeResult, String> {
    // DanyWhere: with the rollback to Tauri when handy-keys can't start
    // (`lifecycle::switch`).
    shortcut::switch_keyboard_implementation(&app, &implementation)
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

/// Get the current keyboard implementation
#[tauri::command]
#[specta::specta]
pub fn get_keyboard_implementation(app: AppHandle) -> String {
    let settings = crate::settings_store::get_settings(&app);
    danywhere_core::setting_choices::keyboard_implementation_name(settings.keyboard_implementation)
        .to_string()
}

/// Start key recording mode
#[tauri::command]
#[specta::specta]
pub fn start_handy_keys_recording(app: AppHandle, binding_id: String) -> Result<(), String> {
    shortcut::handy_keys::start_recording_for(app, binding_id)
}

/// Stop key recording mode
#[tauri::command]
#[specta::specta]
pub fn stop_handy_keys_recording(app: AppHandle) -> Result<(), String> {
    shortcut::handy_keys::stop_recording_for(app)
}

//! The commands that store the active profile's start, hold, end and
//! instruction shortcuts. What a list may hold is the core's
//! (`start_keys`, `end_keys`, `instruction_keys`); these store it, tell the
//! windows and register what changed.

use crate::app_events::EventSinkExt;
use tauri::AppHandle;

use crate::end_keys::EndKey;
use crate::events::CoreEvent;
use crate::settings::{system_platform, update_settings};
use crate::start_keys::StartKey;

/// Stores the active profile's start shortcuts (the whole list, as the
/// editor holds it).
#[tauri::command]
#[specta::specta]
pub fn change_start_keys_setting(app: AppHandle, start_keys: Vec<StartKey>) -> Result<(), String> {
    update_settings(&app, |settings| {
        crate::start_keys::set_start_keys(settings, start_keys, system_platform())
    })?;
    announce(&app, "start_keys");
    crate::insert_service::sync_dictation_service_shortcuts(&crate::app_ports::AppSide::of(&app));
    Ok(())
}

/// Stores the active profile's hold shortcuts (the whole list).
#[tauri::command]
#[specta::specta]
pub fn change_hold_keys_setting(app: AppHandle, hold_keys: Vec<EndKey>) -> Result<(), String> {
    update_settings(&app, |settings| {
        crate::start_keys::set_hold_keys(settings, hold_keys, system_platform())
    })?;
    announce(&app, "hold_keys");
    crate::insert_service::sync_dictation_service_shortcuts(&crate::app_ports::AppSide::of(&app));
    Ok(())
}

/// Stores the active profile's end shortcuts (the whole list, as the editor
/// holds it). A running recording takes the new ones at once.
#[tauri::command]
#[specta::specta]
pub fn change_end_keys_setting(app: AppHandle, end_keys: Vec<EndKey>) -> Result<(), String> {
    update_settings(&app, |settings| {
        crate::end_keys::set_end_keys(settings, end_keys, system_platform())
    })?;
    announce(&app, "end_keys");
    Ok(())
}

/// Stores the active profile's instruction shortcuts (the whole list, as
/// the editor holds it). A running recording takes the new ones at once.
#[tauri::command]
#[specta::specta]
pub fn change_instruction_keys_setting(
    app: AppHandle,
    instruction_keys: Vec<EndKey>,
) -> Result<(), String> {
    update_settings(&app, |settings| {
        crate::instruction_keys::set_instruction_keys(settings, instruction_keys)
    })?;
    announce(&app, "instruction_keys");
    Ok(())
}

/// After a change of `setting`: tells the windows and registers what
/// differs.
fn announce(app: &AppHandle, setting: &'static str) {
    app.send(CoreEvent::SettingsChanged { setting });
    crate::shortcut::profile_sync::sync_now(app);
}

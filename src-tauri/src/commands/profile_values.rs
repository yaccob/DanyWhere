//! Commands that change values of the defaults and profiles field by field
//! (`profile_layers`). Each change is stored under the settings' lock and
//! then applied to what is in use (`profile_effects::apply`).

use crate::app_ports::AppSide;
use tauri::AppHandle;

use crate::settings_store::update_settings;
use danywhere_core::profile_layers;
use danywhere_core::profile_layers::{ProfileField, Scope};
use danywhere_core::settings::AppSettings;

/// Runs `change` on the stored settings, stores them and applies what
/// changed for the values in use (`profile_effects::apply`).
pub(super) fn change<T>(
    app: &AppHandle,
    change: impl FnOnce(&mut AppSettings) -> Result<T, String>,
) -> Result<T, String> {
    let mut out = None;
    let (before, after) = update_settings(app, |settings| {
        out = Some(change(settings)?);
        Ok(())
    })?;
    danywhere_core::profile_effects::apply(&AppSide::of(app), &before, &after);
    Ok(out.expect("a change that landed"))
}

/// Every field of a profile's values with how it couples: the interface
/// shows chains and counts by it.
#[tauri::command]
#[specta::specta]
pub fn get_profile_fields() -> Vec<ProfileField> {
    danywhere_core::workflow::stored::window_fields()
}

/// Sets a value in the defaults or in a profile (P7.3: in a profile it
/// becomes the profile's own). `value` is checked against the field's type
/// and validated like the field's own change command validates it.
#[tauri::command]
#[specta::specta]
pub fn set_profile_value(
    app: AppHandle,
    scope: Scope,
    field: String,
    value: serde_json::Value,
) -> Result<(), String> {
    change(&app, |settings| {
        danywhere_core::server_model_choice::set_by_person(settings, &scope, &field, value)
    })
}

/// Holds a value of profile `id` as its own without changing it (P4).
#[tauri::command]
#[specta::specta]
pub fn hold_profile_value(app: AppHandle, id: String, field: String) -> Result<(), String> {
    change(&app, |settings| {
        profile_layers::hold_value(settings, &id, &field)
    })
}

/// Couples values of profile `id` to the defaults again: one, or the values
/// of a page (P8).
#[tauri::command]
#[specta::specta]
pub fn reset_profile_values(app: AppHandle, id: String, fields: Vec<String>) -> Result<(), String> {
    change(&app, |settings| {
        profile_layers::reset_values(settings, &id, &fields)
    })
}

/// Couples every value of profile `id` to the defaults again (P8); name and
/// applications stay.
#[tauri::command]
#[specta::specta]
pub fn reset_whole_profile(app: AppHandle, id: String) -> Result<(), String> {
    change(&app, |settings| {
        profile_layers::reset_profile(settings, &id)
    })
}

/// "Change the default instead" (P7.3).
#[tauri::command]
#[specta::specta]
pub fn use_profile_value_as_default(
    app: AppHandle,
    id: String,
    field: String,
) -> Result<(), String> {
    change(&app, |settings| {
        profile_layers::adopt_as_default(settings, &id, &field)
    })
}

/// Sets or adds an entry of a list in the defaults or in a profile (P10).
#[tauri::command]
#[specta::specta]
pub fn set_profile_entry(
    app: AppHandle,
    scope: Scope,
    field: String,
    entry_id: String,
    entry: serde_json::Value,
) -> Result<(), String> {
    change(&app, |settings| {
        profile_layers::set_entry(settings, &scope, &field, &entry_id, entry)
    })
}

/// Removes an entry of a list from the defaults, or switches it off in a
/// profile (P10).
#[tauri::command]
#[specta::specta]
pub fn remove_profile_entry(
    app: AppHandle,
    scope: Scope,
    field: String,
    entry_id: String,
) -> Result<(), String> {
    change(&app, |settings| {
        profile_layers::remove_entry(settings, &scope, &field, &entry_id)
    })
}

/// Couples an entry of a list in profile `id` to the defaults again (P10).
#[tauri::command]
#[specta::specta]
pub fn reset_profile_entry(
    app: AppHandle,
    id: String,
    field: String,
    entry_id: String,
) -> Result<(), String> {
    change(&app, |settings| {
        profile_layers::reset_entry(settings, &id, &field, &entry_id)
    })
}

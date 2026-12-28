//! Commands that change values of the defaults and profiles field by field
//! (`profile_layers`). Each change is stored under the settings' lock and
//! then applied to what is in use (`profile_effects::apply`).

use crate::app_ports::AppSide;
use danywhere_transcription::transcription::TranscriptionManager;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

use crate::settings_store::{self, update_settings, update_settings_made};
use danywhere_core::profile_layers;
use danywhere_core::profile_layers::taken_back::{self, ListOrder, TakenValues, TakenWorkflow};
use danywhere_core::profile_layers::{ProfileField, ResetRefused, Scope};
use danywhere_core::settings::{system_platform, AppSettings};
use danywhere_core::workflow::stored::MadeBy;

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

/// [`change`] that takes values away: what `take_back_profile_values` needs
/// for "Undo" is the answer. `earlier`: the orders the changes before it
/// answered with that can still be taken back.
fn change_taking(
    app: &AppHandle,
    earlier: &[ListOrder],
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<TakenValues, String> {
    let (before, after) = update_settings(app, change)?;
    danywhere_core::profile_effects::apply(&AppSide::of(app), &before, &after);
    let taken = TakenValues::between(&before, &after, earlier, system_platform());
    Ok(settings_store::taken_for_window(app, taken))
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
    let transcription = app.try_state::<Arc<TranscriptionManager>>();
    let transcription = transcription.as_deref();
    let link = transcription.and_then(|transcription| transcription.server_link());
    change(&app, |settings| {
        danywhere_core::server_model_choice::taken_by_person(
            settings,
            &scope,
            &field,
            value,
            &|model| danywhere_core::server_dictation::may_select_without_files(link, model),
            &|model| transcription.is_some_and(|transcription| transcription.runs_here(model)),
        )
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

/// Couples `fields` of profile `id` (every value without them) to the
/// defaults again, as a whole or not at all, and answers what it took; a
/// refusal names the value that can't follow them
/// (`profile_layers::reset_or_name`).
fn reset(
    app: &AppHandle,
    id: &str,
    fields: Option<&[String]>,
    earlier: &[ListOrder],
) -> Result<TakenValues, ResetRefused> {
    let mut refused = None;
    change_taking(app, earlier, |settings| {
        profile_layers::reset_or_name(settings, id, fields)
            .map_err(|refusal| refused.insert(refusal).reason.clone())
    })
    .map_err(|reason| refused.unwrap_or_else(|| reason.into()))
}

/// Couples values of profile `id` to the defaults again: one, or the values
/// of a page (P8), all of them or, refused, none.
#[tauri::command]
#[specta::specta]
pub fn reset_profile_values(
    app: AppHandle,
    id: String,
    fields: Vec<String>,
    earlier: Vec<ListOrder>,
) -> Result<TakenValues, ResetRefused> {
    reset(&app, &id, Some(&fields), &earlier)
}

/// Couples every value of profile `id` to the defaults again (P8), all of
/// them or, refused, none; name and applications stay.
#[tauri::command]
#[specta::specta]
pub fn reset_whole_profile(
    app: AppHandle,
    id: String,
    earlier: Vec<ListOrder>,
) -> Result<TakenValues, ResetRefused> {
    reset(&app, &id, None, &earlier)
}

/// "Change the default instead" (P7.3): the defaults take the profile's
/// value, or its `entry` of a list, and the profile follows them in it again.
#[tauri::command]
#[specta::specta]
pub fn use_profile_value_as_default(
    app: AppHandle,
    id: String,
    field: String,
    entry: Option<String>,
    earlier: Vec<ListOrder>,
) -> Result<TakenValues, String> {
    change_taking(&app, &earlier, |settings| match &entry {
        Some(entry) => taken_back::adopt_entry_as_default(settings, &id, &field, entry),
        None => profile_layers::adopt_as_default(settings, &id, &field),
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
    earlier: Vec<ListOrder>,
) -> Result<TakenValues, String> {
    change_taking(&app, &earlier, |settings| {
        profile_layers::reset_entry(settings, &id, &field, &entry_id)
    })
}

/// Takes back what the commands above answered with, one or several shown as
/// one, in the order they were made: all of it or, refused, nothing. `owed`:
/// the workflows of those taken back while these stood.
#[tauri::command]
#[specta::specta]
pub fn take_back_profile_values(
    app: AppHandle,
    taken: Vec<TakenValues>,
    owed: Vec<TakenWorkflow>,
) -> Result<(), String> {
    let taken = settings_store::taken_from_window(&app, taken);
    let (before, after) = update_settings_made(&app, MadeBy::TakenBack, |settings| {
        taken_back::take_all_back(settings, &taken, &owed, system_platform())
    })?;
    danywhere_core::profile_effects::apply(&AppSide::of(&app), &before, &after);
    crate::server_model_choice::choose_where_due(&app);
    Ok(())
}

/// Whether [`take_back_profile_values`] would bring anything back now, for
/// each of `notices`: a value set anew since stays.
#[tauri::command]
#[specta::specta]
pub fn can_take_back_profile_values(app: AppHandle, notices: Vec<Vec<TakenValues>>) -> Vec<bool> {
    let settings = settings_store::get_settings(&app);
    let can = |taken| {
        let taken = settings_store::taken_from_window(&app, taken);
        let mut taken = taken.iter();
        taken.any(|taken| taken_back::can_take_back(&settings, taken))
    };
    notices.into_iter().map(can).collect()
}

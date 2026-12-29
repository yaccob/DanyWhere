//! The commands that store the active profile's start, hold, end and
//! instruction shortcuts. What a list may hold is the core's
//! (`start_keys`, `end_keys`, `instruction_keys`); these store it, tell the
//! windows and register what changed.

use std::sync::Arc;

use tauri::{AppHandle, Manager, State};

use crate::settings_store::{update_settings, update_settings_made};
use danywhere_core::end_keys::EndKey;
use danywhere_core::settings::system_platform;
use danywhere_core::start_keys::StartKey;
use danywhere_core::workflow::page::previous;
use danywhere_core::workflow::stored::MadeBy;
use danywhere_transcription::model::ModelManager;

/// Stores the active profile's start shortcuts (the whole list, as the
/// editor holds it).
#[tauri::command]
#[specta::specta]
pub fn change_start_keys_setting(app: AppHandle, start_keys: Vec<StartKey>) -> Result<(), String> {
    update_settings(&app, |settings| {
        danywhere_core::start_keys::set_start_keys(settings, start_keys, system_platform())
    })?;
    crate::shortcut::profile_sync::sync_now(&app);
    danywhere_platform::insert_service::sync_dictation_service_shortcuts(
        &crate::app_ports::AppSide::of(&app),
    );
    Ok(())
}

/// Stores the active profile's hold shortcuts (the whole list).
#[tauri::command]
#[specta::specta]
pub fn change_hold_keys_setting(app: AppHandle, hold_keys: Vec<EndKey>) -> Result<(), String> {
    update_settings(&app, |settings| {
        danywhere_core::start_keys::set_hold_keys(settings, hold_keys, system_platform())
    })?;
    crate::shortcut::profile_sync::sync_now(&app);
    danywhere_platform::insert_service::sync_dictation_service_shortcuts(
        &crate::app_ports::AppSide::of(&app),
    );
    Ok(())
}

/// Changes the keys the onboarding practises with ("Demo", "Try It") to
/// `shortcut`: the first start shortcut, the hold and the end shortcut on
/// its keys, in one change, and the workflow a person changed with them
/// (`start_keys::practice_change`).
#[tauri::command]
#[specta::specta]
pub fn change_practice_keys_setting(app: AppHandle, shortcut: String) -> Result<(), String> {
    // DanyWhere: the system is asked before the settings' lock is taken,
    // where the rule asks it (`start_keys::practice_keys_asked`).
    let system = danywhere_core::start_keys::practice_keys_asked(
        &crate::settings_store::get_settings(&app),
        &shortcut,
        system_platform(),
        &crate::shortcut::tauri_impl::SystemKeys(&app),
    );
    update_settings(&app, |settings| {
        danywhere_core::start_keys::practice_choice(settings, &shortcut, system_platform(), &system)
    })?;
    crate::shortcut::profile_sync::sync_now(&app);
    danywhere_platform::insert_service::sync_dictation_service_shortcuts(
        &crate::app_ports::AppSide::of(&app),
    );
    Ok(())
}

/// DanyWhere: what can't work about `combination` just recorded for
/// `binding_id` on this computer (`danywhere_core::key_choice`), asked by
/// the field before it keeps the keys, in the setup and in the settings.
#[tauri::command]
#[specta::specta]
pub fn check_key_choice(
    app: AppHandle,
    binding_id: String,
    combination: String,
) -> Option<danywhere_core::key_choice::KeyChoiceProblem> {
    let implementation = crate::settings_store::get_settings(&app).keyboard_implementation;
    danywhere_core::key_choice::problem(
        &binding_id,
        combination.trim(),
        system_platform(),
        implementation,
        &crate::shortcut::tauri_impl::SystemKeys(&app),
    )
}

/// DanyWhere: the names that take each writing key of this keyboard with the
/// system's shortcuts, by the key's place (`KeyboardEvent.code`), for a field
/// that begins to record (`danywhere_core::key_combo::pressed_keys`). Empty
/// where the window can tell alone. Async and on a thread for blocking work:
/// it waits for the X server.
#[tauri::command]
#[specta::specta]
pub async fn get_pressed_key_names() -> std::collections::BTreeMap<String, Vec<String>> {
    tauri::async_runtime::spawn_blocking(|| {
        danywhere_core::key_combo::pressed_keys::names(
            system_platform(),
            &danywhere_platform::keymap::XKeymap,
        )
    })
    .await
    .unwrap_or_default()
}

/// DanyWhere: what is printed on the keys whose stored name says something
/// else on this keyboard, by that name ("y" → "Z" on a German one), for every
/// place that shows a combination (`danywhere_core::key_combo::key_labels`).
/// Asked again after `KeyLabelsChanged` and after the settings changed.
#[tauri::command]
#[specta::specta]
pub fn get_key_labels(app: AppHandle) -> std::collections::BTreeMap<String, String> {
    crate::app_ports::key_labels::labels(&app)
}

/// DanyWhere: why a press of `combination`, practised as `binding_id` in
/// the first setup's "Try it out!", doesn't reach DanyWhere on this
/// computer (`danywhere_core::key_test`); `None` where nothing known keeps
/// it away.
#[tauri::command]
#[specta::specta]
pub fn get_key_test_reason(
    app: AppHandle,
    binding_id: String,
    combination: String,
) -> Option<danywhere_core::key_test::KeyTestReason> {
    danywhere_core::key_test::reason(
        &binding_id,
        combination.trim(),
        &crate::app_ports::key_test::facts(&app),
        &crate::shortcut::tauri_impl::SystemKeys(&app),
    )
}

/// Whether the run by the rules decides the dictations.
fn goes_by_rules(app: &AppHandle) -> bool {
    app.try_state::<danywhere_core::transcription_coordinator::TranscriptionCoordinator>()
        .is_some_and(|coordinator| coordinator.goes_by_rules())
}

/// DanyWhere: what the page "Workflow" shows of the defaults' or a
/// profile's keys, only to look at (`danywhere_core::workflow::view`);
/// `None` for a profile that isn't there, an error where the thread that
/// worked it out ended without a view. Async and on a thread for blocking
/// work: many hold keys unfold into many circles, and the main thread
/// doesn't wait for them.
#[tauri::command]
#[specta::specta]
pub async fn get_workflow_view(
    app: AppHandle,
    scope: danywhere_core::profile_layers::Scope,
) -> Result<Option<danywhere_core::workflow::view::WorkflowView>, String> {
    let settings = crate::settings_store::get_settings(&app);
    let wayland = crate::app_ports::key_test::wayland();
    let by_rules = goes_by_rules(&app);
    tauri::async_runtime::spawn_blocking(move || {
        danywhere_core::workflow::view::view_by(
            &settings,
            &scope,
            danywhere_core::settings::system_platform(),
            wayland,
            by_rules,
        )
    })
    .await
    .map_err(|error| format!("the workflow's view wasn't worked out: {error}"))
}

/// DanyWhere: what the page "Workflow" can change of the defaults' or a
/// profile's stored workflow (`danywhere_core::workflow::page::editing`);
/// `None` for a profile that isn't there.
#[tauri::command]
#[specta::specta]
pub fn get_workflow_editing(
    app: AppHandle,
    scope: danywhere_core::profile_layers::Scope,
) -> Option<danywhere_core::workflow::page::WorkflowEditing> {
    danywhere_core::workflow::page::editing(
        &crate::settings_store::get_settings(&app),
        &scope,
        system_platform(),
    )
}

/// DanyWhere: the circle without a recording the workflow whose keys apply
/// is in now, for a window that opens (`WorkflowCircleChanged` tells every
/// later change).
#[tauri::command]
#[specta::specta]
pub fn get_workflow_circle_now(app: AppHandle) -> danywhere_core::workflow::WorkflowCircleNow {
    crate::app_ports::workflow_circle::now(&app)
}

/// DanyWhere: brings the workflow whose keys apply back to rest; `false`,
/// and nothing done, while a recording runs.
#[tauri::command]
#[specta::specta]
pub fn bring_workflow_to_rest(app: AppHandle) -> bool {
    crate::app_ports::workflow_circle::to_rest(&app)
}

/// DanyWhere: the circles a person sees by the number the workflow's
/// picture writes in them (`danywhere_core::circle_sign::to_number`), by
/// layer; nothing for a layer whose workflow has none.
#[tauri::command]
#[specta::specta]
pub fn get_circles_to_number(app: AppHandle) -> Vec<danywhere_core::circle_sign::CirclesToNumber> {
    crate::app_ports::workflow_circle::to_number(&app)
}

/// DanyWhere: the numbers the picture of the workflow of `layer` writes in
/// its circles, from the window that drew it.
#[tauri::command]
#[specta::specta]
pub fn tell_circle_numbers(
    app: AppHandle,
    layer: String,
    numbers: Vec<danywhere_core::circle_sign::CircleNumber>,
) {
    crate::app_ports::workflow_circle::numbers_drawn(&app, &layer, numbers);
}

/// DanyWhere: changes the defaults' or a profile's workflow by `edit`, as
/// the page "Workflow" hands it over (`danywhere_core::workflow::edit::Edit`
/// in its JSON form), stored at once; refused with the refusal's code,
/// nothing stored (`danywhere_core::workflow::page::edit`).
#[tauri::command]
#[specta::specta]
pub fn edit_workflow(
    app: AppHandle,
    scope: danywhere_core::profile_layers::Scope,
    edit: serde_json::Value,
) -> Result<danywhere_core::workflow::page::WorkflowEdited, String> {
    let mut done = None;
    let made = previous::made_by(&edit);
    let (before, after) = update_settings_made(&app, made, |settings| {
        done = Some(danywhere_core::workflow::page::edit(
            settings,
            &scope,
            &edit,
            system_platform(),
        )?);
        Ok(())
    })?;
    workflow_changed(&app, &before, &after);
    done.ok_or_else(|| "the change wasn't made".to_string())
}

/// DanyWhere: why `edit_workflow` wouldn't take `edit` now, by the refusal's
/// code, `None` where it would; nothing is stored
/// (`danywhere_core::workflow::page::refusal`). Async and on a thread for
/// blocking work, as `get_workflow_view` is.
#[tauri::command]
#[specta::specta]
pub async fn check_workflow_edit(
    app: AppHandle,
    scope: danywhere_core::profile_layers::Scope,
    edit: serde_json::Value,
) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let settings = crate::settings_store::get_settings(&app);
        danywhere_core::workflow::page::refusal(&settings, &scope, &edit, system_platform())
    })
    .await
    .unwrap_or_default()
}

/// DanyWhere: what `edit_workflow` would leave with `edit`, or the refusal's
/// code; nothing is stored (`danywhere_core::workflow::page::foreseen`). Async
/// and on a thread for blocking work, as `get_workflow_view` is.
#[tauri::command]
#[specta::specta]
pub async fn foresee_workflow_edit(
    app: AppHandle,
    scope: danywhere_core::profile_layers::Scope,
    edit: serde_json::Value,
) -> Result<danywhere_core::workflow::page::WorkflowForeseen, String> {
    let settings = crate::settings_store::get_settings(&app);
    let wayland = crate::app_ports::key_test::wayland();
    let by_rules = goes_by_rules(&app);
    tauri::async_runtime::spawn_blocking(move || {
        danywhere_core::workflow::page::foreseen(
            &settings,
            &scope,
            &edit,
            system_platform(),
            wayland,
            by_rules,
        )
    })
    .await
    .map_err(|error| format!("what the change leaves wasn't worked out: {error}"))?
}

/// DanyWhere: the starting picture of the defaults' or a profile's
/// workflow (`danywhere_core::workflow::page::start_over`): the defaults'
/// in a profile, the factory's in the defaults.
#[tauri::command]
#[specta::specta]
pub fn start_workflow_over(
    app: AppHandle,
    scope: danywhere_core::profile_layers::Scope,
) -> Result<(), String> {
    let factory = danywhere_core::workflow::page::factory_values();
    let (before, after) = update_settings_made(&app, MadeBy::Anew, |settings| {
        danywhere_core::workflow::page::start_over(settings, &scope, &factory, system_platform())
    })?;
    workflow_changed(&app, &before, &after);
    Ok(())
}

/// DanyWhere: makes the defaults' or a profile's workflow from a template
/// (`danywhere_core::workflow::page::apply_template`), after the page asked;
/// gives back what takes it back (`undo_workflow_template`).
#[tauri::command]
#[specta::specta]
pub fn apply_workflow_template(
    app: AppHandle,
    scope: danywhere_core::profile_layers::Scope,
    template: danywhere_core::workflow::templates::Template,
) -> Result<serde_json::Value, String> {
    let mut undo = None;
    let (before, after) = update_settings_made(&app, MadeBy::Anew, |settings| {
        undo = Some(danywhere_core::workflow::page::apply_template(
            settings,
            &scope,
            template,
            system_platform(),
        )?);
        Ok(())
    })?;
    workflow_changed(&app, &before, &after);
    undo.ok_or_else(|| "the template wasn't applied".to_string())
}

/// DanyWhere: takes a template back as `apply_workflow_template` handed it
/// out; gives back what makes it again (`danywhere_core::workflow::page::take_back`),
/// handed to this command too, `null` where nothing does exactly that.
#[tauri::command]
#[specta::specta]
pub fn undo_workflow_template(
    app: AppHandle,
    undo: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let mut again = None;
    let (before, after) = update_settings_made(&app, MadeBy::TakenBack, |settings| {
        again = danywhere_core::workflow::page::take_back(settings, &undo, system_platform())?;
        Ok(())
    })?;
    workflow_changed(&app, &before, &after);
    Ok(again.unwrap_or_default())
}

/// DanyWhere: why `undo_workflow_template` wouldn't take `undo` now, by the
/// refusal's code, `None` where it would; nothing is stored
/// (`danywhere_core::workflow::page::undo_refusal`). Async and on a thread
/// for blocking work, as `get_workflow_view` is.
#[tauri::command]
#[specta::specta]
pub async fn check_workflow_undo(app: AppHandle, undo: serde_json::Value) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let settings = crate::settings_store::get_settings(&app);
        danywhere_core::workflow::page::undo_refusal(&settings, &undo)
    })
    .await
    .unwrap_or_default()
}

/// DanyWhere: the state the defaults' or a profile's workflow had before
/// its last change, kept beside the settings, with what is otherwise in it
/// than now (`danywhere_core::workflow::page::previous`); `None` where
/// there is none to bring back. Async and on a thread for blocking work, as
/// [`get_workflow_view`].
#[tauri::command]
#[specta::specta]
pub async fn get_previous_workflow(
    app: AppHandle,
    models: State<'_, Arc<ModelManager>>,
    scope: danywhere_core::profile_layers::Scope,
) -> Result<Option<previous::PreviousWorkflow>, String> {
    let settings = crate::settings_store::get_settings(&app);
    let kept = crate::settings_store::kept_workflows(&app);
    let models = Arc::clone(&models);
    tauri::async_runtime::spawn_blocking(move || {
        let speech_model = |id: &str| {
            let info = models.get_model_info(id);
            previous::SpeechModelHere {
                usable: info.as_ref().is_some_and(|model| model.is_downloaded)
                    || danywhere_core::server_dictation::keeps_selection_without_files(
                        &settings, id,
                    ),
                // One nobody knows by a name goes by its id, never by the
                // choice as it is stored (`model_choice`).
                name: info
                    .map(|model| model.name)
                    .or_else(|| Some(danywhere_core::model_choice::model_of(id).to_string())),
            }
        };
        previous::previous(
            &settings,
            kept.as_ref(),
            &scope,
            system_platform(),
            &speech_model,
        )
    })
    .await
    .map_err(|error| format!("the previous workflow wasn't worked out: {error}"))
}

/// DanyWhere: brings that state back, `state` naming the one the page
/// showed; refused with the refusal's code, nothing stored. Gives back what
/// takes it back (`undo_workflow_template`).
#[tauri::command]
#[specta::specta]
pub fn restore_previous_workflow(
    app: AppHandle,
    scope: danywhere_core::profile_layers::Scope,
    state: String,
) -> Result<serde_json::Value, String> {
    let mut undo = None;
    let (before, after) = update_settings_made(&app, MadeBy::Restored, |settings| {
        // Read under the settings' lock, under which alone it is written.
        let kept = crate::settings_store::kept_workflows(&app);
        undo = Some(previous::restore(
            settings,
            kept.as_ref(),
            &scope,
            &state,
            system_platform(),
        )?);
        Ok(())
    })?;
    workflow_changed(&app, &before, &after);
    undo.ok_or_else(|| "the previous state wasn't brought back".to_string())
}

/// DanyWhere: which layers' workflows, changed by the person, the changes
/// `planned` would replace, and which profiles would follow the defaults'
/// workflow then, so that the window asks before it makes them
/// (`danywhere_core::workflow::planned::replaced_by`); with what brings
/// them back (`undo_workflow_template`).
#[tauri::command]
#[specta::specta]
pub fn get_workflows_replaced_by(
    app: AppHandle,
    planned: Vec<danywhere_core::workflow::planned::PlannedChange>,
) -> danywhere_core::workflow::stored::ReplacedWorkflows {
    danywhere_core::workflow::planned::replaced_by(
        &crate::settings_store::get_settings(&app),
        crate::settings_store::kept_workflows(&app).as_ref(),
        &planned,
        system_platform(),
    )
}

/// DanyWhere: the choices when a dictation is post-processed that a workflow
/// the person changed can't take, in the defaults or a profile
/// (`danywhere_core::workflow::planned::modes_not_fitting`). Async and on a
/// thread for blocking work, as [`get_workflow_view`].
#[tauri::command]
#[specta::specta]
pub async fn get_post_process_modes_not_fitting(
    app: AppHandle,
    scope: danywhere_core::profile_layers::Scope,
) -> Result<Vec<danywhere_core::settings::PostProcessMode>, String> {
    let settings = crate::settings_store::get_settings(&app);
    tauri::async_runtime::spawn_blocking(move || {
        danywhere_core::workflow::planned::modes_not_fitting(&settings, &scope, system_platform())
    })
    .await
    .map_err(|error| format!("the choices weren't worked out: {error}"))
}

/// After a change of a workflow: what the values in use need, the
/// shortcuts of the workflow that runs registered, the windows told.
fn workflow_changed(
    app: &AppHandle,
    before: &danywhere_core::settings::AppSettings,
    after: &danywhere_core::settings::AppSettings,
) {
    danywhere_core::profile_effects::apply(&crate::app_ports::AppSide::of(app), before, after);
    crate::shortcut::profile_sync::sync_now(app);
}

/// Stores the active profile's end shortcuts (the whole list, as the editor
/// holds it). A running recording takes the new ones at once.
#[tauri::command]
#[specta::specta]
pub fn change_end_keys_setting(app: AppHandle, end_keys: Vec<EndKey>) -> Result<(), String> {
    update_settings(&app, |settings| {
        danywhere_core::end_keys::set_end_keys(settings, end_keys, system_platform())
    })?;
    crate::shortcut::profile_sync::sync_now(&app);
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
        danywhere_core::instruction_keys::set_instruction_keys(settings, instruction_keys)
    })?;
    crate::shortcut::profile_sync::sync_now(&app);
    Ok(())
}

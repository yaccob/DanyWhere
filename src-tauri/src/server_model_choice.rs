//! DanyWhere: the app side of `danywhere_core::server_model_choice`, the
//! speech model a Sharplight server writes the person's languages with.
//! The app asks the core's rule each time the link to the server changes
//! (the server lets the person in, the app starts, the model list changes)
//! and when the person's languages change, so the choice no longer hangs on
//! the onboarding's screens being open (sidecar
//! qa/2026-12-11_1606_auftrag-onboarding-fehler-beheben.md, findings 1 and
//! 2). The onboarding asks it too, through `choose_server_model`, the
//! moment it sees the person let in.
//!
//! A sign-in that ends well makes the switch due ([`signed_in`]), so a
//! person who has a model with files here moves to the server's model once
//! the server lets them in (298 b, point 1); a store from before 0.9.8 reads
//! with it due, so an app that was signed in and dictated here moves over at
//! its first link after the update. Once the person dictates with a model
//! the server writes, the switch is settled and off; a model the person
//! chooses themselves ends it too ([`chosen_by_person`]), so a local model
//! chosen after that stays and the choice doesn't jump back at every link.
//! One chosen after the sign-in for a profile or the defaults while another
//! was in use leaves the switch due and stays all the same.
//! A model of the server's the person chose stays while the server offers
//! it, also where it lacks one of their languages.

use std::sync::Arc;

use danywhere_transcription::model::ModelManager;
use danywhere_transcription::sharplight_client::SharplightClient;
use danywhere_transcription::transcription::TranscriptionManager;
use tauri::{AppHandle, Manager};

/// Has the app choose the server's model whenever `sharplight`'s state
/// changes, from now on.
pub fn follow(app: &AppHandle, sharplight: &SharplightClient) {
    let app = app.clone();
    sharplight.when_state_changes(move || {
        let app = app.clone();
        // The load blocks; the link's runtime must not wait for it.
        tauri::async_runtime::spawn_blocking(move || {
            if let Err(error) = choose_now(&app) {
                log::warn!("Choosing the server's speech model failed: {error}");
            }
        });
    });
}

/// Chooses the server's speech model now where the core's rule names one,
/// and loads it as a choice in the settings would: `Ok(Some(id))` with the
/// model chosen, `Ok(None)` where the rule leaves the choice as it is (no
/// Sharplight server in use, its link not open, a choice of his that can
/// run, no model the server writes the languages with). Blocks while the
/// model loads.
pub fn choose_now(app: &AppHandle) -> Result<Option<String>, String> {
    let (Some(sharplight), Some(models)) = (
        app.try_state::<SharplightClient>(),
        app.try_state::<Arc<ModelManager>>(),
    ) else {
        return Ok(None);
    };
    let settings = crate::settings_store::get_settings(app);
    let map = sharplight.settings_state().speech_models;
    // DanyWhere: files on a computer that runs no speech models count for
    // nothing (`danywhere_core::speech_here`).
    let has_files = app
        .try_state::<Arc<TranscriptionManager>>()
        .is_none_or(|transcription| transcription.speech_runs_here())
        && models
            .get_model_info(&settings.selected_model)
            .is_some_and(|info| info.is_downloaded);
    let Some(model_id) =
        danywhere_core::server_model_choice::model_to_choose(&settings, map.as_ref(), has_files)
    else {
        settle(app, map.as_ref());
        return Ok(None);
    };
    log::info!(
        "The server in use writes the languages {:?} with '{model_id}'; choosing it",
        settings.spoken_languages
    );
    crate::commands::models::switch_active_model(app, &model_id)?;
    settle(app, map.as_ref());
    Ok(Some(model_id))
}

/// Ends a switch that is due once it has come about
/// (`server_model_choice::switch_settled`); a failure to write is logged,
/// and the next change of the link tries again.
fn settle(app: &AppHandle, map: Option<&danywhere_core::speech_model_map::SpeechModelMap>) {
    let settings = crate::settings_store::get_settings(app);
    if !settings.server_model_switch_due
        || !danywhere_core::server_model_choice::switch_settled(&settings, map)
    {
        return;
    }
    match crate::settings_store::update_settings(app, |settings| {
        if danywhere_core::server_model_choice::switch_settled(settings, map) {
            settings.server_model_switch_due = false;
        }
        Ok(())
    }) {
        Ok(_) => log::info!(
            "The person dictates with '{}', which the server writes; the switch to it is done",
            settings.selected_model
        ),
        Err(error) => {
            log::warn!("Cannot note that the switch to the server's model is done: {error}");
            return;
        }
    }
    if settings.remove_models_on_server {
        remove_downloaded_models(app);
    }
}

/// Deletes the speech models downloaded here, as the offer's box asked
/// (`remove_models_on_server`; 298 b, point 4), once the person dictates
/// with the server's model: all but the one dictated with and those a
/// profile chose (`server_offer::removable`). The box is cleared first, so
/// a failure doesn't delete again at a later link.
fn remove_downloaded_models(app: &AppHandle) {
    let Some(models) = app.try_state::<Arc<ModelManager>>() else {
        return;
    };
    let downloaded = crate::commands::server_offer::downloaded(&models);
    let mut ids = Vec::new();
    let cleared = crate::settings_store::update_settings(app, |settings| {
        if settings.remove_models_on_server {
            ids = danywhere_core::server_offer::removable(settings, &downloaded, true);
            settings.remove_models_on_server = false;
        }
        Ok(())
    });
    if let Err(error) = cleared {
        log::warn!("Cannot clear the offer's box before deleting the models: {error}");
        return;
    }
    if ids.is_empty() {
        return;
    }
    let deleted = crate::commands::models::remove_models(app, &ids);
    log::info!(
        "The offer's box: {deleted} of {} downloaded speech models deleted",
        ids.len()
    );
}

/// A sign-in to a Sharplight server ended well: makes the switch to its
/// model due and asks for it at once, so a link that is already open needn't
/// change first. Blocks while a model loads; called off the sign-in's
/// thread's way.
pub fn signed_in(app: &AppHandle) {
    let downloaded: Vec<String> = app
        .try_state::<Arc<ModelManager>>()
        .map(|models| models.get_available_models())
        .unwrap_or_default()
        .into_iter()
        .filter(|model| model.is_downloaded)
        .map(|model| model.id)
        .collect();
    if let Err(error) = crate::settings_store::update_settings(app, |settings| {
        danywhere_core::server_model_choice::signed_in(settings, &downloaded);
        Ok(())
    }) {
        log::warn!("Cannot note that the switch to the server's model is due: {error}");
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = choose_now(&app) {
            log::warn!("Choosing the server's speech model after the sign-in failed: {error}");
        }
    });
}

/// The person chose a speech model themselves (the tray, the page Server,
/// `set_active_model`): it is noted as theirs in the layer it comes from,
/// which the server's choice leaves alone while the server offers it, and a
/// switch still due is off, so the choice stays. The page Models' choice goes through
/// `set_profile_value` and `server_model_choice::set_by_person`.
pub fn chosen_by_person(app: &AppHandle) {
    let settings = crate::settings_store::get_settings(app);
    if !settings.server_model_switch_due
        && !settings.remove_models_on_server
        && danywhere_core::server_model_choice::noted_as_chosen(&settings)
    {
        return;
    }
    if let Err(error) = crate::settings_store::update_settings(app, |settings| {
        danywhere_core::server_model_choice::chosen_by_person(settings);
        Ok(())
    }) {
        log::warn!("Cannot note that the person chose the speech model: {error}");
    }
}

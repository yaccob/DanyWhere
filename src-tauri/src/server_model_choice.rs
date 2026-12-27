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
//! A sign-in that is kept makes the switch due ([`signed_in`]), also while
//! the server doesn't let the person in yet, so a person who has a model
//! with files here moves to the server's model once it does (298 b, point
//! 1); a store from before 0.9.8 reads with it due, so an app that was
//! signed in and dictated here moves over at its first link after the
//! update. The defaults and every profile with a model of its own move, in
//! use or not; what the person chose themselves since the sign-in stays, in
//! the layer they chose it for ([`ChosenBy::Person`]).
//! A model of the server's the person chose stays while the server offers
//! it, also where it lacks one of their languages.

use std::sync::Arc;

use danywhere_core::model_choice::model_of;
use danywhere_core::settings::{AppSettings, SettingsFile};
use danywhere_core::speech_model_map::SpeechModelMap;
use danywhere_transcription::model::ModelManager;
use danywhere_transcription::sharplight_client::SharplightClient;
use danywhere_transcription::transcription::TranscriptionManager;
use tauri::{AppHandle, Manager};

/// Has the app choose the server's model whenever `sharplight`'s state
/// changes, from now on. `models` is passed in: it is in Tauri's state only
/// later in the start.
pub fn follow(app: &AppHandle, sharplight: &SharplightClient, models: &ModelManager) {
    let sign_ins = crate::server_signin::app::sign_ins(app);
    note_sign_in_from_before(
        &crate::settings_store::AppSettingsFile(app),
        models,
        |server| sign_ins.is_ok_and(|sign_ins| sign_ins.is_signed_in_to(server)),
    );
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

/// At the start, before the link is asked: a sign-in kept from a version
/// that didn't note its server (`server_model_choice::signed_in_before`);
/// `kept`: whether one to the server at an address is.
fn note_sign_in_from_before(
    file: &dyn SettingsFile,
    models: &ModelManager,
    kept: impl FnOnce(&str) -> bool,
) {
    let settings = danywhere_core::settings::load(file);
    if !settings.signed_in_server.is_empty() || !kept(&settings.sharplight_address) {
        return;
    }
    let downloaded = downloaded(models);
    if let Err(error) = danywhere_core::settings::update(file, |settings| {
        let address = settings.sharplight_address.clone();
        danywhere_core::server_model_choice::signed_in_before(settings, &address, &downloaded);
        Ok(())
    }) {
        log::warn!("Cannot note the server the person is signed in to: {error}");
    }
}

/// The ids of the speech models with files here.
fn downloaded(models: &ModelManager) -> Vec<String> {
    let mut all = models.get_available_models();
    all.retain(|model| model.is_downloaded);
    all.into_iter().map(|model| model.id).collect()
}

/// Who puts a speech model in use (`commands::models::switch_active_model`).
#[derive(Clone, Copy)]
pub enum ChosenBy<'a> {
    /// The person: it is noted as theirs in the layer it comes from.
    Person,
    /// The app, where the settings still say so once their lock is held.
    App(&'a dyn Fn(&AppSettings) -> bool),
    /// Whoever chose it before: the settings hold it already, and it only
    /// has to be loaded, unless they hold another one by now.
    Before,
}

/// [`choose_now`] in the background where the switch is due, after a value
/// or a profile came back or came from a file, which may owe it.
pub fn choose_where_due(app: &AppHandle) {
    if !crate::settings_store::get_settings(app).server_model_switch_due {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = choose_now(&app) {
            log::warn!("Choosing the server's speech model failed: {error}");
        }
    });
}

/// An older version's choices get the place they run in today, once
/// (`danywhere_core::server_model_choice::places_from_before`): at the start,
/// where no dictation goes to a server; else once the server's offer is
/// known. Asked at the start, once the transcription is there, and whenever
/// a link opens.
pub fn note_places_from_before(app: &AppHandle) {
    let settings = crate::settings_store::get_settings(app);
    // Without the transcription nobody knows what runs here.
    let ready = app.try_state::<Arc<TranscriptionManager>>().is_some();
    if settings.speech_model_places_known || !ready {
        return;
    }
    let credential = crate::chosen_server::credential(app, &settings);
    let signed_in = credential != danywhere_core::server_dictation::ServerCredential::Nothing;
    let runs_here = runs_here(app);
    note_places(app, |settings| {
        danywhere_core::server_model_choice::places_from_before(settings, signed_in, &runs_here)
    });
    let chosen = crate::chosen_server::ChosenLink::of(app, settings.server_kind);
    let Some(chosen) = chosen else {
        return;
    };
    let link = chosen.link();
    if !link.wanted() || link.offer().is_none() {
        return;
    }
    let offers =
        |model: &str| danywhere_core::server_dictation::may_select_without_files(Some(link), model);
    note_places(app, |settings| {
        danywhere_core::server_model_choice::places_by_offer(settings, &offers, &runs_here)
    });
}

/// Whether a speech model's files are here and this computer runs it.
pub fn runs_here(app: &AppHandle) -> impl Fn(&str) -> bool {
    let transcription = app.try_state::<Arc<TranscriptionManager>>();
    let transcription = transcription.map(|state| Arc::clone(&state));
    move |model| {
        transcription
            .as_ref()
            .is_some_and(|transcription| transcription.runs_here(model))
    }
}

fn note_places(app: &AppHandle, note: impl Fn(&mut AppSettings) -> bool) {
    if let Err(error) = crate::settings_store::update_settings(app, |settings| {
        note(settings);
        Ok(())
    }) {
        log::warn!("Cannot note where the chosen speech models run: {error}");
    }
}

/// Chooses the server's speech model now where the core's rule names one,
/// for the other layers too while the switch is due, and loads it as a
/// choice in the settings would: `Ok(Some(id))` with the model chosen for
/// what is in use, `Ok(None)` where the rule leaves the choice as it is (no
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
    note_places_from_before(app);
    let map = sharplight.settings_state().speech_models;
    switch_others(app, map.as_ref());
    let settings = crate::settings_store::get_settings(app);
    // DanyWhere: files on a computer that runs no speech models count for
    // nothing (`danywhere_core::speech_here`).
    let runs_here = app
        .try_state::<Arc<TranscriptionManager>>()
        .is_none_or(|transcription| transcription.speech_runs_here());
    let has_files = runs_here
        && models
            .get_model_info(&settings.selected_model)
            .is_some_and(|info| info.is_downloaded);
    let rule = |settings: &AppSettings| {
        danywhere_core::server_model_choice::model_to_choose(settings, map.as_ref(), has_files)
    };
    let Some(model_id) = rule(&settings) else {
        settle(app, map.as_ref());
        return Ok(None);
    };
    log::info!(
        "The server in use writes the languages {:?} with '{model_id}'; choosing it",
        settings.spoken_languages
    );
    // A model the person chose meanwhile stays.
    let still = |now: &AppSettings| {
        now.selected_model == settings.selected_model && rule(now).as_ref() == Some(&model_id)
    };
    if let Err(error) =
        crate::commands::models::switch_active_model(app, &model_id, ChosenBy::App(&still))
    {
        return match still(&crate::settings_store::get_settings(app)) {
            true => Err(error),
            false => Ok(None),
        };
    }
    settle(app, map.as_ref());
    Ok(Some(model_id))
}

/// Puts the layers that aren't in use on the server's model, while the
/// switch is due (`server_model_choice::switch_others`). Written only where
/// one moves.
fn switch_others(app: &AppHandle, map: Option<&SpeechModelMap>) {
    let mut settings = crate::settings_store::get_settings(app);
    if danywhere_core::server_model_choice::switch_others(&mut settings, map).is_empty() {
        return;
    }
    let mut moved = Vec::new();
    match crate::settings_store::update_settings(app, |settings| {
        moved = danywhere_core::server_model_choice::switch_others(settings, map);
        Ok(())
    }) {
        Ok(_) => log::info!("On the server's speech model too: {}", moved.join(", ")),
        Err(error) => log::warn!("Cannot put the other profiles on the server's model: {error}"),
    }
}

/// Ends a switch that is due once it has come about in every layer
/// (`server_model_choice::switch_settled`); a failure to write is logged,
/// and the next change of the link tries again. The offer's box waits only
/// for the person to dictate with the server's model.
fn settle(app: &AppHandle, map: Option<&SpeechModelMap>) {
    let settings = crate::settings_store::get_settings(app);
    if !settings.server_model_switch_due {
        return;
    }
    let on_server = danywhere_core::server_model_choice::dictates_on_server(&settings, map);
    if danywhere_core::server_model_choice::switch_settled(&settings, map) {
        match crate::settings_store::update_settings(app, |settings| {
            if danywhere_core::server_model_choice::switch_settled(settings, map) {
                settings.server_model_switch_due = false;
            }
            Ok(())
        }) {
            Ok(_) => log::info!(
                "Every profile is on a model the server writes or one the person chose ('{}' in use); the switch is done",
                danywhere_core::model_choice::for_log(&settings.selected_model)
            ),
            Err(error) => {
                log::warn!("Cannot note that the switch to the server's model is done: {error}");
                return;
            }
        }
    }
    if on_server && settings.remove_models_on_server {
        remove_downloaded_models(app);
    }
}

/// Deletes the speech models downloaded here, as the offer's box asked
/// (`remove_models_on_server`; 298 b, point 4), once the person dictates
/// with the server's model: all but the one dictated with and those a
/// profile chose or a step of a workflow names (`server_offer::removable`). The box is cleared first, so
/// a failure doesn't delete again at a later link.
fn remove_downloaded_models(app: &AppHandle) {
    let Some(models) = app.try_state::<Arc<ModelManager>>() else {
        return;
    };
    let downloaded = crate::commands::server_offer::downloaded(&models);
    let mut ids = Vec::new();
    let cleared = crate::settings_store::update_settings(app, |settings| {
        if settings.remove_models_on_server {
            let of_steps = danywhere_core::step_models::of_every_layer(settings);
            ids = danywhere_core::server_offer::removable(settings, &downloaded, &of_steps, true);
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

/// A sign-in to a Sharplight server is kept, whether it lets the person in
/// yet or not: makes the switch to its model due and asks for it at once in
/// the background, so a link that is already open needn't change first.
/// Signing in to `server` again moves nothing.
pub fn signed_in(app: &AppHandle, server: &str) {
    let models = app.try_state::<Arc<ModelManager>>();
    let downloaded = models.map_or_else(Vec::new, |models| downloaded(&models));
    if let Err(error) = crate::settings_store::update_settings(app, |settings| {
        danywhere_core::server_model_choice::signed_in(settings, server, &downloaded);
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

/// The person picked the speech model in use once more (in the tray): it is
/// their choice from now on, where a switch still due would replace it.
pub fn confirmed_by_person(app: &AppHandle, model_id: &str) {
    let runs_here = runs_here(app);
    if let Err(error) = crate::settings_store::update_settings(app, |settings| {
        if settings.server_model_switch_due && settings.selected_model == model_id {
            // While the switch is due nothing goes to the server yet, so the
            // choice is this computer's.
            settings.selected_model =
                danywhere_core::model_choice::taken(model_id, false, runs_here(model_of(model_id)));
            danywhere_core::server_model_choice::chosen_by_person(settings);
        }
        Ok(())
    }) {
        log::warn!("Cannot note that the person chose the speech model: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::events::testing::RecordingSink;
    use danywhere_core::profiles;
    use danywhere_core::settings::{self, testing::MemoryFile};

    const WORK: &str = "profile_1795300000001";

    /// 0.11.1 moved only what was in use: the model of a profile that is
    /// for an application stayed, and stays, on this computer.
    #[test]
    fn a_sign_in_from_before_keeps_a_profile_s_model_whose_files_are_here() {
        let data = tempfile::TempDir::new().unwrap();
        let paths = danywhere_core::app_paths::AppPaths::new(
            danywhere_core::app_paths::SystemDirs {
                app_data: Some(data.path().to_path_buf()),
                ..Default::default()
            },
            None,
            None,
        );
        let id = danywhere_core::catalog::app_model_id("whisper-large-v3-turbo").unwrap();
        let mut before = settings::get_default_settings();
        profiles::ensure_profiles(&mut before);
        let work = profiles::profile_for_test(&before, WORK, "Work", |values| {
            values.selected_model = id.to_string();
        });
        before.profiles.push(work);
        before.server_model_switch_due = true;
        let holding = || MemoryFile::holding(serde_json::to_value(&before).unwrap());
        let models = || {
            let events = Arc::new(RecordingSink::default());
            ModelManager::new(&paths, events, Arc::new(holding())).unwrap()
        };
        let noted = |models: &ModelManager, kept: bool| {
            let file = holding();
            note_sign_in_from_before(&file, models, |_| kept);
            let after = settings::load(&file);
            let chosen = after.speech_models_chosen_by_person.get(WORK).cloned();
            (after.signed_in_server, chosen)
        };
        let server = "api.danywhere.net".to_string();
        assert_eq!(noted(&models(), true), (server.clone(), None), "no files");

        let without = models();
        let file = without.get_model_info(id).unwrap().filename;
        std::fs::write(without.models_dir().join(file), b"a model").unwrap();
        let with_files = models();
        assert_eq!(noted(&with_files, true), (server, Some(id.to_string())));
        assert_eq!(noted(&with_files, false), (String::new(), None));
    }
}

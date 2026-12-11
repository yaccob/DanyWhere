//! DanyWhere: the app side of `danywhere_core::server_model_choice`, the
//! speech model a Sharplight server writes the person's languages with.
//! The app asks the core's rule each time the link to the server changes
//! (the server lets the person in, the app starts, the model list changes)
//! and when the person's languages change, so the choice no longer hangs on
//! the onboarding's screens being open (sidecar
//! qa/2026-12-11_1606_auftrag-onboarding-fehler-beheben.md, findings 1 and
//! 2). The onboarding asks it too, through `choose_server_model`, the
//! moment it sees the person let in.

use std::sync::Arc;

use danywhere_transcription::model::ModelManager;
use danywhere_transcription::sharplight_client::SharplightClient;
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
    let has_files = models
        .get_model_info(&settings.selected_model)
        .is_some_and(|info| info.is_downloaded);
    let Some(model_id) =
        danywhere_core::server_model_choice::model_to_choose(&settings, map.as_ref(), has_files)
    else {
        return Ok(None);
    };
    log::info!(
        "The server in use writes the languages {:?} with '{model_id}'; choosing it",
        settings.spoken_languages
    );
    crate::commands::models::switch_active_model(app, &model_id)?;
    Ok(Some(model_id))
}

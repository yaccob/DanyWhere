//! DanyWhere: the app side of `danywhere_core::server_post_process_choice`,
//! the model a Sharplight server post-processes the dictations with (the
//! user's 253 a). The app asks the core's rule each time the link to the
//! server changes (the server lets the person in, the app starts, the model
//! list changes, the kind of server becomes Sharplight), as it does for the
//! speech model (`server_model_choice`), so the onboarding's screen
//! "Improve your texts" finds post-processing set up on the server's way.

use crate::app_ports::AppSide;
use danywhere_transcription::sharplight_client::SharplightClient;
use tauri::{AppHandle, Manager};

/// Has the app choose the server's post-processing model whenever
/// `sharplight`'s state changes, from now on.
pub fn follow(app: &AppHandle, sharplight: &SharplightClient) {
    let app = app.clone();
    sharplight.when_state_changes(move || {
        let app = app.clone();
        // Writing the settings and their effects block; the link's runtime
        // must not wait for them.
        tauri::async_runtime::spawn_blocking(move || {
            if let Err(error) = choose_now(&app) {
                log::warn!("Choosing the server's post-processing model failed: {error}");
            }
        });
    });
}

/// Chooses the server's post-processing model now where the core's rule
/// names one: `Ok(Some(id))` with the model chosen, `Ok(None)` where the
/// setting stays (no Sharplight server in use, its link not open, a choice
/// of the person's, no model on offer).
pub fn choose_now(app: &AppHandle) -> Result<Option<String>, String> {
    let Some(sharplight) = app.try_state::<SharplightClient>() else {
        return Ok(None);
    };
    let offer = sharplight.post_process_offer();
    let offer = offer.as_ref().map(|offer| &offer.post_process);
    // Most changes of the link leave the setting as it is: the settings
    // file is written only where the rule names a model.
    let settings = crate::settings_store::get_settings(app);
    if danywhere_core::server_post_process_choice::model_to_choose(&settings, offer).is_none() {
        return Ok(None);
    }
    let mut chosen = None;
    let (before, after) = crate::settings_store::update_settings(app, |settings| {
        chosen = danywhere_core::server_post_process_choice::apply(settings, offer)?;
        Ok(())
    })?;
    if let Some(model_id) = &chosen {
        log::info!("The server in use post-processes with '{model_id}'; choosing it");
        danywhere_core::profile_effects::apply(&AppSide::of(app), &before, &after);
    }
    Ok(chosen)
}

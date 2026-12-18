//! DanyWhere: the commands of the local post-processing models (`local_llm`):
//! their state for the setup and Storage, each one's download, cancel and
//! delete; and the app's wiring of their background work
//! (`local_llm::prewarm`): the start, a completed download and the profile
//! that applies now; and of what the server is doing and with which model
//! (`local_llm::activity`), sent to the frontend; and which of them suit this
//! computer and the user's languages (`local_llm::offer`).

use crate::app_events::LocalModelActivityChanged;
use crate::local_llm::prewarm::{self, Background, Event};
use crate::local_llm::status::{self, LocalModelStatus};
use crate::local_llm::{self, catalog};
use crate::managers::model::{local_model_download_id, LocalModelDownloads};
use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::local_models::view::LocalModelOffer;
use danywhere_core::settings::AppSettings;
use danywhere_transcription::model::ModelManager;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event as _;

/// Starts the local model's background work at the app's start: no
/// preparation while `recording` records. Tells it the local models in use
/// and the profile that applies now.
pub fn start_background(app: &AppHandle, recording: Arc<AudioRecordingManager>) {
    let recorded = recording.clone();
    let port = local_llm::AppPort::new(move || recording.is_recording());
    let background = Background::start(Arc::new(port), prewarm::Timing::APP);
    let settings = crate::settings_store::get_settings(app);
    background.tell(Event::Started {
        models: prewarm::models_in_use(&settings),
    });
    let frontmost = danywhere_core::app_profiles::frontmost_if_choosing(
        &settings,
        &danywhere_platform::window_capture::SystemFrontmost,
    );
    let now = danywhere_core::app_profiles::settings_now(&settings, frontmost.as_deref());
    background.tell(Event::ProfileNow(prewarm::local_warmup(&now)));
    app.manage(background);
    send_activity(app);
    local_llm::count_recordings(move || recorded.is_recording());
}

/// Tells the frontend what the local model is doing and which model that
/// is, at the start and whenever that or whether a request waits for it
/// changes ([`LocalModelActivityChanged`]).
fn send_activity(app: &AppHandle) {
    let Some(activity) = local_llm::watch_activity() else {
        return;
    };
    let app = app.clone();
    danywhere_core::runtime::spawn(local_llm::activity::follow(activity, move |shown| {
        let event = LocalModelActivityChanged {
            model_id: local_llm::shown_model_id(shown.model.as_deref()),
            activity: shown.activity,
            request_waits: shown.request_waits,
        };
        if let Err(error) = event.emit(&app) {
            log::warn!("Failed to send the local model's activity: {error}");
        }
    }));
}

/// Tells the background work the profile that applies now, with its values
/// (`settings_now`, as `shortcut::profile_sync::sync_now` has them).
pub fn tell_profile_now(app: &AppHandle, settings_now: &AppSettings) {
    if let Some(background) = app.try_state::<Background>() {
        background.tell(Event::ProfileNow(prewarm::local_warmup(settings_now)));
    }
}

/// Tells the background work that a local model's download completed.
fn tell_downloaded(app: &AppHandle) {
    if let Some(background) = app.try_state::<Background>() {
        let settings = crate::settings_store::get_settings(app);
        background.tell(Event::Downloaded {
            models: prewarm::models_in_use(&settings),
        });
    }
}

/// Every local model DanyWhere offers, in the catalog's order, each with
/// its own status; off the main thread: it may ask the Sharplight helper.
#[tauri::command]
#[specta::specta]
pub async fn list_local_models(app: AppHandle) -> Vec<LocalModelStatus> {
    let model_manager = app.state::<Arc<ModelManager>>().inner().clone();
    danywhere_core::runtime::spawn_blocking(move || status::statuses_now(model_manager.as_ref()))
        .await
        .expect("the local models' status")
}

/// Which local models fit this computer and how each did in the user's
/// languages, best first, and the one the setup suggests
/// (`local_llm::offer`). Asked fresh every time (free memory and disk space
/// change), off the main thread: it asks the Sharplight helper.
#[tauri::command]
#[specta::specta]
pub async fn get_local_model_offer(app: AppHandle) -> LocalModelOffer {
    let model_manager = app.state::<Arc<ModelManager>>().inner().clone();
    let settings = crate::settings_store::get_settings(&app);
    danywhere_core::runtime::spawn_blocking(move || {
        local_llm::offer::offer_now(model_manager.as_ref(), &settings)
    })
    .await
    .expect("the local model offer")
}

/// Whether the local model `model_id` fits this computer now, by the core's
/// one rule (`local_models::offer::fits`): for Gemma 4 26B-A4B whether
/// Sharplight says it runs on the graphics. Nothing is loaded or downloaded;
/// it asks the Sharplight helper about that one model, off the main thread.
/// False for an id the catalog doesn't know.
#[tauri::command]
#[specta::specta]
pub async fn get_local_model_fits(app: AppHandle, model_id: String) -> bool {
    let model_manager = app.state::<Arc<ModelManager>>().inner().clone();
    danywhere_core::runtime::spawn_blocking(move || {
        local_llm::offer::fits_now(&model_id, model_manager.as_ref())
    })
    .await
    .expect("whether the local model fits")
}

/// Downloads the local model stored as `model_id`; returns once it is
/// complete, cancelled or failed. Its events (progress, check, end) come
/// from the model manager. A completed one is prepared in the background
/// when a profile uses it. An unknown id is an error.
#[tauri::command]
#[specta::specta]
pub async fn download_local_model(
    app: AppHandle,
    model_id: String,
    model_manager: State<'_, Arc<ModelManager>>,
) -> Result<(), String> {
    let model = catalog::known(&model_id)?;
    model_manager
        .download_local_model(model)
        .await
        .map_err(|e| e.to_string())?;
    tell_downloaded(&app);
    Ok(())
}

/// Cancels the download of the local model stored as `model_id`; its
/// partial stays. An unknown id is an error.
#[tauri::command]
#[specta::specta]
pub fn cancel_local_model_download(
    model_id: String,
    model_manager: State<'_, Arc<ModelManager>>,
) -> Result<(), String> {
    let model = catalog::known(&model_id)?;
    model_manager
        .cancel_download(&local_model_download_id(model))
        .map_err(|e| e.to_string())
}

/// Deletes the file of the local model stored as `model_id`, after stopping
/// the server if it runs that model (`local_llm::delete`). An unknown id is
/// an error.
#[tauri::command]
#[specta::specta]
pub async fn delete_local_model(
    model_id: String,
    model_manager: State<'_, Arc<ModelManager>>,
) -> Result<(), String> {
    local_llm::delete(&model_id, |model| {
        model_manager
            .delete_local_model(model)
            .map_err(|e| e.to_string())
    })
    .await
}

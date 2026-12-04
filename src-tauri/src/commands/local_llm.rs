//! DanyWhere: the commands of the local post-processing model (`local_llm`):
//! its state for the setup and Storage, its download, cancel and delete;
//! and the app's wiring of its background work (`local_llm::prewarm`): the
//! start, the completed download and the profile that applies now; and of
//! what it is doing (`local_llm::activity`), sent to the frontend.

use crate::app_events::LocalModelActivityChanged;
use crate::local_llm::prewarm::{self, Background, Event};
use crate::local_llm::{self, catalog, engine, LocalModelActivity, Unavailable};
use crate::managers::model::{local_model_download_id, LocalModelDownloads};
use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::settings::AppSettings;
use danywhere_transcription::model::ModelManager;
use serde::Serialize;
use specta::Type;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event as _;

/// Starts the local model's background work at the app's start: no
/// preparation while `recording` records. Tells it the local models in use
/// and the profile that applies now.
pub fn start_background(app: &AppHandle, recording: Arc<AudioRecordingManager>) {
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
}

/// Tells the frontend what the local model is doing, at the start and
/// whenever that or whether a request waits for it changes
/// ([`LocalModelActivityChanged`]).
fn send_activity(app: &AppHandle) {
    let Some(activity) = local_llm::watch_activity() else {
        return;
    };
    let app = app.clone();
    danywhere_core::runtime::spawn(local_llm::activity::follow(activity, move |shown| {
        let event = LocalModelActivityChanged {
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

/// Tells the background work that the local model's download completed.
fn tell_downloaded(app: &AppHandle) {
    if let Some(background) = app.try_state::<Background>() {
        let settings = crate::settings_store::get_settings(app);
        background.tell(Event::Downloaded {
            models: prewarm::models_in_use(&settings),
        });
    }
}

/// Why the local model can't run here, as the frontend names it.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum LocalModelUnavailable {
    NotThisPlatform,
    ProcessorTooOld,
    NoHelper,
    TooLittleMemory,
    DoesNotFit,
}

impl From<Unavailable> for LocalModelUnavailable {
    fn from(reason: Unavailable) -> Self {
        match reason {
            Unavailable::NotThisPlatform => Self::NotThisPlatform,
            Unavailable::ProcessorTooOld => Self::ProcessorTooOld,
            Unavailable::NoHelper => Self::NoHelper,
            Unavailable::TooLittleMemory => Self::TooLittleMemory,
            Unavailable::DoesNotFit => Self::DoesNotFit,
        }
    }
}

/// The suggested local model as the setup and Storage show it.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct LocalModelStatus {
    /// What the settings store as the local provider's model.
    pub model_id: String,
    pub name: String,
    pub size_bytes: u64,
    /// The file is complete.
    pub downloaded: bool,
    /// Bytes of an interrupted download (0 when there is none).
    pub partial_bytes: u64,
    pub downloading: bool,
    /// The id its download reports progress, completion and cancel under.
    pub download_id: String,
    /// `None`: it can run here.
    pub unavailable: Option<LocalModelUnavailable>,
    /// Free space where the file goes, when known.
    pub free_disk_bytes: Option<u64>,
    /// What the model is doing now; `local-model-activity-changed` tells
    /// each change.
    pub activity: LocalModelActivity,
}

fn status(model_manager: &ModelManager) -> LocalModelStatus {
    let model = catalog::suggested();
    let downloaded = local_llm::is_downloaded(model_manager.models_dir(), model);
    let here = local_llm::Here {
        os: std::env::consts::OS,
        offered: engine::offered_here(),
        processor_runs_helper: engine::processor_runs_helper_here(),
        helper: local_llm::helper(),
        memory_bytes: danywhere_platform::system_memory::system_memory_bytes(),
        model_file: downloaded.then(|| local_llm::model_path(model_manager.models_dir(), model)),
    };
    let availability = local_llm::availability(&here, model, &local_llm::AppPlanner);
    LocalModelStatus {
        model_id: model.id.to_string(),
        name: model.name.to_string(),
        size_bytes: model.size_bytes,
        downloaded,
        partial_bytes: model_manager.local_model_partial_bytes(model),
        downloading: model_manager.is_local_model_downloading(model),
        download_id: local_model_download_id(model),
        unavailable: availability.err().map(LocalModelUnavailable::from),
        free_disk_bytes: local_llm::free_disk_bytes(model_manager.models_dir()),
        activity: local_llm::activity_now(),
    }
}

/// The status off the main thread: on Windows and Linux it may ask the
/// Sharplight helper whether the model fits, which takes seconds once.
#[tauri::command]
#[specta::specta]
pub async fn get_local_model_status(app: AppHandle) -> LocalModelStatus {
    let model_manager = app.state::<Arc<ModelManager>>().inner().clone();
    danywhere_core::runtime::spawn_blocking(move || status(&model_manager))
        .await
        .expect("the local model's status")
}

/// Downloads the suggested local model; returns once it is complete,
/// cancelled or failed. Its events (progress, check, end) come from the
/// model manager. A completed one is prepared in the background when a
/// profile uses it.
#[tauri::command]
#[specta::specta]
pub async fn download_local_model(
    app: AppHandle,
    model_manager: State<'_, Arc<ModelManager>>,
) -> Result<(), String> {
    model_manager
        .download_local_model(catalog::suggested())
        .await
        .map_err(|e| e.to_string())?;
    tell_downloaded(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn cancel_local_model_download(
    model_manager: State<'_, Arc<ModelManager>>,
) -> Result<(), String> {
    model_manager
        .cancel_download(&local_model_download_id(catalog::suggested()))
        .map_err(|e| e.to_string())
}

/// Stops the server and deletes the suggested local model's file.
#[tauri::command]
#[specta::specta]
pub async fn delete_local_model(model_manager: State<'_, Arc<ModelManager>>) -> Result<(), String> {
    local_llm::stop().await;
    model_manager
        .delete_local_model(catalog::suggested())
        .map_err(|e| e.to_string())
}

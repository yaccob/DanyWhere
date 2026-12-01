//! DanyWhere: the commands of the local post-processing model (`local_llm`):
//! its state for the setup and Storage, its download, cancel and delete,
//! and the engine that runs it.

use crate::local_llm::engine::{self, LocalEngine};
use crate::local_llm::{self, catalog, Unavailable};
use crate::managers::model::{local_model_download_id, ModelManager};
use serde::Serialize;
use specta::Type;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

/// Why the local model can't run here, as the frontend names it.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum LocalModelUnavailable {
    NotThisPlatform,
    NoHelper,
    TooLittleMemory,
    DoesNotFit,
}

impl From<Unavailable> for LocalModelUnavailable {
    fn from(reason: Unavailable) -> Self {
        match reason {
            Unavailable::NotThisPlatform => Self::NotThisPlatform,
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
    /// The engine that runs it here; `None` when it can't run.
    pub engine: Option<LocalEngine>,
    /// The engines the user can choose between here (offered on this
    /// platform, with their helper in this build), the default first; a
    /// choice is shown only for more than one.
    pub engines: Vec<LocalEngine>,
}

fn status(model_manager: &ModelManager) -> LocalModelStatus {
    let model = catalog::suggested();
    let downloaded = local_llm::is_downloaded(model_manager.models_dir(), model);
    let offered = engine::offered_here();
    let here = local_llm::Here {
        os: std::env::consts::OS,
        offered,
        engine: local_llm::current_engine(),
        memory_bytes: crate::system_memory::system_memory_bytes(),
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
        engine: availability.ok(),
        engines: local_llm::choosable_engines(offered, local_llm::has_helper),
    }
}

/// The status off the main thread: on Windows and Linux it may ask the
/// Sharplight helper whether the model fits, which takes seconds once.
#[tauri::command]
#[specta::specta]
pub async fn get_local_model_status(app: AppHandle) -> LocalModelStatus {
    let model_manager = app.state::<Arc<ModelManager>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || status(&model_manager))
        .await
        .expect("the local model's status")
}

/// Chooses the engine that runs the local model (offered on this platform
/// with its helper in this build) and stores the choice. A server of the
/// other engine stops now, so its memory is free at once; the next request
/// starts the chosen one.
#[tauri::command]
#[specta::specta]
pub async fn set_local_model_engine(app: AppHandle, engine: LocalEngine) -> Result<(), String> {
    if !local_llm::choosable_engines(engine::offered_here(), local_llm::has_helper)
        .contains(&engine)
    {
        return Err(format!("{engine:?} can't run the local model here"));
    }
    let mut settings = crate::settings::get_settings(&app);
    settings.local_model_engine = Some(engine);
    crate::settings::write_settings(&app, settings);
    local_llm::choose_engine(Some(engine));
    if local_llm::running_engine()
        .await
        .is_some_and(|running| running != engine)
    {
        local_llm::stop().await;
    }
    Ok(())
}

/// Downloads the suggested local model; returns once it is complete,
/// cancelled or failed. Its events (progress, check, end) come from the
/// model manager.
#[tauri::command]
#[specta::specta]
pub async fn download_local_model(
    model_manager: State<'_, Arc<ModelManager>>,
) -> Result<(), String> {
    model_manager
        .download_local_model(catalog::suggested())
        .await
        .map_err(|e| e.to_string())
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

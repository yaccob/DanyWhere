//! DanyWhere: the commands of the local post-processing model (`local_llm`):
//! its state for the setup and Storage, its download, cancel and delete.

use crate::local_llm::{self, catalog, engine, Unavailable};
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
}

fn status(model_manager: &ModelManager) -> LocalModelStatus {
    let model = catalog::suggested();
    let downloaded = local_llm::is_downloaded(model_manager.models_dir(), model);
    let here = local_llm::Here {
        os: std::env::consts::OS,
        offered: engine::offered_here(),
        helper: local_llm::helper(),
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

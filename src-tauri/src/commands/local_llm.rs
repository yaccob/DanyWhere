//! DanyWhere: the commands of the local post-processing model (`local_llm`):
//! its state for the setup and Storage, its download, cancel and delete.

use crate::local_llm::{self, catalog, Unavailable};
use crate::managers::model::{local_model_download_id, ModelManager};
use log::error;
use serde::Serialize;
use specta::Type;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

/// Why the local model can't run here, as the frontend names it.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum LocalModelUnavailable {
    NotThisPlatform,
    NoHelper,
    TooLittleMemory,
}

impl From<Unavailable> for LocalModelUnavailable {
    fn from(reason: Unavailable) -> Self {
        match reason {
            Unavailable::NotThisPlatform => Self::NotThisPlatform,
            Unavailable::NoHelper => Self::NoHelper,
            Unavailable::TooLittleMemory => Self::TooLittleMemory,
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
    let helper_present = local_llm::paths()
        .and_then(|paths| paths.helper.as_deref())
        .is_some_and(|helper| helper.is_file());
    LocalModelStatus {
        model_id: model.id.to_string(),
        name: model.name.to_string(),
        size_bytes: model.size_bytes,
        downloaded: local_llm::is_downloaded(model_manager.models_dir(), model),
        partial_bytes: model_manager.local_model_partial_bytes(model),
        downloading: model_manager.is_local_model_downloading(model),
        download_id: local_model_download_id(model),
        unavailable: local_llm::availability(
            local_llm::on_apple_silicon(),
            helper_present,
            crate::system_memory::system_memory_bytes(),
            model,
        )
        .err()
        .map(LocalModelUnavailable::from),
        free_disk_bytes: local_llm::free_disk_bytes(model_manager.models_dir()),
    }
}

#[tauri::command]
#[specta::specta]
pub fn get_local_model_status(model_manager: State<'_, Arc<ModelManager>>) -> LocalModelStatus {
    status(&model_manager)
}

/// Downloads the suggested local model; returns once it is complete,
/// cancelled or failed (progress comes as `model-download-progress`).
#[tauri::command]
#[specta::specta]
pub async fn download_local_model(
    app_handle: AppHandle,
    model_manager: State<'_, Arc<ModelManager>>,
) -> Result<(), String> {
    let model = catalog::suggested();
    let result = model_manager
        .download_local_model(model)
        .await
        .map_err(|e| e.to_string());
    if let Err(ref message) = result {
        error!(
            "Download of the local model {} failed: {}",
            model.name, message
        );
        let _ = app_handle.emit(
            "model-download-failed",
            serde_json::json!({ "model_id": local_model_download_id(model), "error": message }),
        );
    }
    result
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

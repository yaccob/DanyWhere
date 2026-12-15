use crate::settings_store::{get_settings, update_settings};
use danywhere_core::settings::ModelUnloadTimeout;
use danywhere_transcription::language_detection::LanguageStatus;
use danywhere_transcription::model::ModelManager;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
#[specta::specta]
pub fn set_model_unload_timeout(app: AppHandle, timeout: ModelUnloadTimeout) {
    let _ = update_settings(&app, |settings| {
        settings.model_unload_timeout = timeout;
        Ok(())
    });
}

/// The language transcription on `model_id` will use, for the picker.
#[tauri::command]
#[specta::specta]
pub fn get_language_status(
    app: AppHandle,
    model_manager: State<Arc<ModelManager>>,
    model_id: String,
) -> LanguageStatus {
    let settings = get_settings(&app);
    danywhere_transcription::language_detection::status_for(
        &settings,
        model_manager.get_model_info(&model_id).as_ref(),
        model_manager.language_detector_ready(),
    )
}

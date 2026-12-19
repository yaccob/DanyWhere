use crate::settings_store::{get_settings, update_settings};
use danywhere_core::settings::ModelUnloadTimeout;
use danywhere_transcription::language_detection::LanguageStatus;
use danywhere_transcription::transcription::TranscriptionManager;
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

/// The language transcription on `model_id` will use, for the picker: the
/// transcription's own answer, which a dictation's run follows.
#[tauri::command]
#[specta::specta]
pub fn get_language_status(
    app: AppHandle,
    transcription: State<Arc<TranscriptionManager>>,
    model_id: String,
) -> LanguageStatus {
    transcription.language_status(&get_settings(&app), &model_id)
}

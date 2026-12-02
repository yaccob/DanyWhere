//! Commands of the dictation into a field of the settings window (the
//! instruction a post-processing in History runs with). The field's rules
//! are the core's (`field_dictation`); these pass it the app's toggle and
//! whether a dictation is under way.

use crate::app_surface::SurfaceExt;
use tauri::{AppHandle, Manager};

use danywhere_core::field_dictation;
use danywhere_core::transcription_coordinator::TranscriptionCoordinator;

/// Starts a dictation whose text goes into the instruction field, with the
/// profile in use, as `--toggle-transcription` starts one. Errors: `busy`
/// while a dictation is under way; `not_started` when none started in
/// time, and then the field doesn't wait, so no later dictation goes there.
#[tauri::command]
#[specta::specta]
pub async fn dictate_into_field(app: AppHandle) -> Result<(), String> {
    if app.dictation_in_progress() {
        return Err(field_dictation::StartRefused::Busy.code().to_string());
    }
    if app.try_state::<TranscriptionCoordinator>().is_none() {
        return Err("not ready".to_string());
    }
    danywhere_core::runtime::spawn_blocking(move || {
        crate::app_ports::dictation_state(&app).field().start(
            || app.dictation_in_progress(),
            || crate::signal_handle::send_transcription_input(&app, false, "instruction field"),
        )
    })
    .await
    .unwrap_or_else(|_| Err("not_started".to_string()))
}

/// The field closed: a dictation that ends later goes its usual way.
#[tauri::command]
#[specta::specta]
pub fn release_field_dictation(app: AppHandle) {
    crate::app_ports::dictation_state(&app).field().release();
}

/// Ends the field's dictation, which then hands its text to the field. Does
/// nothing when the field doesn't wait.
#[tauri::command]
#[specta::specta]
pub fn stop_field_dictation(app: AppHandle) {
    crate::app_ports::dictation_state(&app)
        .field()
        .stop(app.dictation_in_progress(), || {
            crate::signal_handle::send_transcription_input(&app, false, "instruction field")
        });
}

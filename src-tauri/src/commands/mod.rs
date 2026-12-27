pub mod app_settings;
pub mod append_text;
pub mod audio;
pub mod collected_context;
pub mod editor;
pub mod field_dictation;
pub mod first_terms;
pub mod history;
pub mod history_view;
pub mod input_method;
pub mod key_lists;
pub mod local_llm;
pub mod models;
pub mod notices;
pub mod post_process_mode;
pub mod post_process_settings;
pub mod post_process_setup;
pub mod post_processing;
pub mod problem_report;
pub mod profile_values;
pub mod profiles;
pub mod server_offer;
pub mod server_sign_in;
pub mod settings_reset;
pub mod shortcuts;
pub mod sound;
pub mod system;
pub mod text_output;
pub mod transcription;
pub mod transcription_settings;
pub mod update_notice;
pub mod updates;
pub mod user_files;
pub mod windows;
pub mod word_lists;

use crate::app_ports::cancel::cancel_current_operation;
use crate::settings_store::update_settings;
use danywhere_core::app_paths::AppPaths;
use danywhere_core::settings::{AppSettings, LogLevel};
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

#[tauri::command]
#[specta::specta]
pub fn cancel_operation(app: AppHandle) {
    cancel_current_operation(&app);
}

/// DanyWhere: the overlay's "Insert" while another app holds the keys: the
/// recording ends and its text goes in, with nothing after it.
#[tauri::command]
#[specta::specta]
pub fn end_recording_inserting_only(app: AppHandle) {
    if let Some(coordinator) =
        app.try_state::<danywhere_core::transcription_coordinator::TranscriptionCoordinator>()
    {
        coordinator.finish_recording_as(Some(danywhere_core::end_keys::EndChoice::InsertOnly));
    }
}

/// DanyWhere: the overlay's "Insert" while a language model's answer is
/// waited for, offered as `turn` (`InsertNowOffered`): the text goes in as it
/// was recognized, without the answer.
#[tauri::command]
#[specta::specta]
pub fn insert_without_waiting(app: AppHandle, turn: u32) {
    crate::app_ports::insert_now::asked_on_overlay(&app, turn);
}

/// DanyWhere: the overlay's "Insert" while a recording runs that no key ends
/// with its text, offered as `turn` (`RecordingInsertOffered`): the recording
/// ends and its text goes in as it was spoken, to no language model.
#[tauri::command]
#[specta::specta]
pub fn insert_recording(app: AppHandle, turn: u32) {
    crate::app_ports::offered_recording::asked_on_overlay(&app, turn);
}

#[tauri::command]
#[specta::specta]
pub fn is_portable() -> bool {
    crate::portable::is_portable()
}

#[tauri::command]
#[specta::specta]
pub fn is_update_checks_locked() -> bool {
    crate::update_checks::looking_locked()
}

#[tauri::command]
#[specta::specta]
pub fn get_app_dir_path(app: AppHandle) -> Result<String, String> {
    let app_data_dir = app
        .state::<AppPaths>()
        .data_dir()
        .map_err(|e| format!("Failed to get app data directory: {}", e))?;

    Ok(app_data_dir.to_string_lossy().to_string())
}

#[tauri::command]
#[specta::specta]
pub fn get_app_settings(app: AppHandle) -> Result<AppSettings, String> {
    Ok(crate::settings_store::settings_for_window(&app))
}

/// The DanyWhere server's access key itself, for the page Server's eye: the
/// settings the window gets hold only a mark in its place
/// (`danywhere_core::settings::secrets`).
#[tauri::command]
#[specta::specta]
pub fn get_server_access_key(app: AppHandle) -> String {
    crate::settings_store::server_access_key(&app)
}

#[tauri::command]
#[specta::specta]
pub fn get_default_settings() -> Result<AppSettings, String> {
    Ok(danywhere_core::settings::factory_for_window())
}

#[tauri::command]
#[specta::specta]
pub fn get_log_dir_path(app: AppHandle) -> Result<String, String> {
    let log_dir = app
        .state::<AppPaths>()
        .log_dir()
        .map_err(|e| format!("Failed to get log directory: {}", e))?;

    Ok(log_dir.to_string_lossy().to_string())
}

#[specta::specta]
#[tauri::command]
pub fn set_log_level(app: AppHandle, level: LogLevel) -> Result<(), String> {
    let tauri_log_level = crate::log_file::plugin_level(level);
    let log_level: log::Level = tauri_log_level.into();
    // Update the file log level atomic so the filter picks up the new level
    crate::logging::FILE_LOG_LEVEL.store(
        log_level.to_level_filter() as u8,
        std::sync::atomic::Ordering::Relaxed,
    );

    update_settings(&app, |settings| {
        settings.log_level = level;
        Ok(())
    })?;

    Ok(())
}

#[specta::specta]
#[tauri::command]
pub fn open_recordings_folder(app: AppHandle) -> Result<(), String> {
    let recordings_dir = app
        .state::<AppPaths>()
        .recordings_dir()
        .map_err(|e| format!("Failed to get app data directory: {}", e))?;

    let path = recordings_dir.to_string_lossy().as_ref().to_string();
    app.opener()
        .open_path(path, None::<String>)
        .map_err(|e| format!("Failed to open recordings folder: {}", e))?;

    Ok(())
}

#[specta::specta]
#[tauri::command]
pub fn open_log_dir(app: AppHandle) -> Result<(), String> {
    let log_dir = app
        .state::<AppPaths>()
        .log_dir()
        .map_err(|e| format!("Failed to get log directory: {}", e))?;

    let path = log_dir.to_string_lossy().as_ref().to_string();
    app.opener()
        .open_path(path, None::<String>)
        .map_err(|e| format!("Failed to open log directory: {}", e))?;

    Ok(())
}

#[specta::specta]
#[tauri::command]
pub fn open_app_data_dir(app: AppHandle) -> Result<(), String> {
    let app_data_dir = app
        .state::<AppPaths>()
        .data_dir()
        .map_err(|e| format!("Failed to get app data directory: {}", e))?;

    let path = app_data_dir.to_string_lossy().as_ref().to_string();
    app.opener()
        .open_path(path, None::<String>)
        .map_err(|e| format!("Failed to open app data directory: {}", e))?;

    Ok(())
}

/// Check if Apple Intelligence is available on this device.
/// Called by the frontend when the user selects Apple Intelligence provider.
#[specta::specta]
#[tauri::command]
pub fn check_apple_intelligence_available() -> bool {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        crate::apple_intelligence::check_apple_intelligence_availability()
    }
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    {
        false
    }
}

/// Try to initialize Enigo (keyboard/mouse simulation).
/// On macOS, this will return an error if accessibility permissions are not granted.
#[specta::specta]
#[tauri::command]
pub fn initialize_enigo(app: AppHandle) -> Result<(), String> {
    // DanyWhere: the app's start asks for the same once the setup is
    // complete and the permissions are there (`shortcut::register_at_start`).
    crate::app_ports::shortcut_startup::initialize_enigo(&app)
}

/// Switch to the mode that works without the macOS Accessibility permission
/// and persist it. Call before `initialize_shortcuts`, which then registers the
/// shortcuts with the Tauri backend.
///
/// Returns the IDs of bindings that were reset to their defaults.
#[specta::specta]
#[tauri::command]
pub fn skip_accessibility_permission(app: AppHandle) -> Vec<String> {
    let mut reset_bindings = Vec::new();
    let _ = crate::settings_store::update_settings(&app, |settings| {
        reset_bindings =
            danywhere_core::accessibility_choice::apply_no_accessibility_mode(settings);
        Ok(())
    });
    // DanyWhere: the dictation now waits for "Insert Last Dictation", whose
    // shortcut is the one of "Paste Last Transcript", and the dictation
    // shortcut's second press inserts it.
    danywhere_platform::insert_service::sync_dictation_service_shortcuts(
        &crate::app_ports::AppSide::of(&app),
    );
    log::info!(
        "Continuing without Accessibility permission; reset bindings: {:?}",
        reset_bindings
    );
    // DanyWhere: where the input source is added, the factory ends that
    // press a key come back, off the main thread, which the question about
    // the source may wait for.
    #[cfg(target_os = "macos")]
    {
        let app = app.clone();
        std::thread::spawn(move || {
            crate::shortcut::input_method_keys::follow_input_method(&app, None)
        });
    }
    reset_bindings
}

/// Initialize keyboard shortcuts.
/// On macOS, this should be called after accessibility permissions are granted.
/// This is idempotent - calling it multiple times is safe.
#[specta::specta]
#[tauri::command]
pub fn initialize_shortcuts(app: AppHandle) -> Result<(), String> {
    // DanyWhere: once only, whoever asks first; the app's start does when
    // the setup is complete and the permissions are there
    // (`shortcut::register_at_start`), and this call then changes nothing.
    crate::shortcut::initialize(&app);
    Ok(())
}

/// Mark onboarding as finished; called when its last screen closes, so quitting
/// midway resumes the flow.
#[specta::specta]
#[tauri::command]
pub fn complete_onboarding(app: AppHandle) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.onboarding_completed = true;
        Ok(())
    })?;
    Ok(())
}

/// A macOS privacy permission Handy asks for during onboarding.
#[derive(Clone, Copy, Debug, serde::Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum MacPermission {
    Accessibility,
    Microphone,
}

/// Clears Handy's macOS grant for `permission` before asking for it. A grant is
/// tied to the app's code signature, so after an update the old entry stays in
/// System Settings without matching the new build: macOS neither honors it nor
/// asks again, and onboarding waits forever (#1618). Only called while the
/// permission reads as not granted, so there is no working grant to lose.
#[tauri::command]
#[specta::specta]
pub fn reset_macos_permission(app: AppHandle, permission: MacPermission) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let service = match permission {
            MacPermission::Accessibility => "Accessibility",
            MacPermission::Microphone => "Microphone",
        };
        let identifier = app.config().identifier.clone();
        let output = std::process::Command::new("/usr/bin/tccutil")
            .args(["reset", service, &identifier])
            .output()
            .map_err(|e| format!("Failed to run tccutil: {e}"))?;
        if !output.status.success() {
            // Asking is still worth trying: on a first install there may be
            // nothing to reset.
            log::warn!(
                "tccutil reset {service} failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, permission);
    Ok(())
}

#[cfg(test)]
mod tests {
    /// What the page "Workflow" compares the defaults and the profiles
    /// with: the command's answer holds the defaults' values, and each is
    /// the one a new installation starts with on this system.
    #[test]
    fn the_default_settings_hold_the_values_a_first_start_stores() {
        let answered = serde_json::to_value(super::get_default_settings().unwrap()).unwrap();
        let file = danywhere_core::settings::testing::MemoryFile::default();
        let started = serde_json::to_value(danywhere_core::settings::load(&file)).unwrap();
        let names: Vec<&str> = danywhere_core::workflow::step_values::PARAMETERS
            .iter()
            .map(|parameter| parameter.name)
            .collect();
        let missing: Vec<&str> = names
            .iter()
            .copied()
            .filter(|name| answered["default_values"].get(name).is_none())
            .collect();
        assert!(
            missing.is_empty(),
            "{} of {} values are missing in the answer: {missing:?}",
            missing.len(),
            names.len()
        );
        for name in names {
            assert_eq!(
                answered["default_values"][name], started["default_values"][name],
                "{name}"
            );
        }
    }
}

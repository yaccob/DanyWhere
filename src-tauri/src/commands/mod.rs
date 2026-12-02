pub mod app_settings;
pub mod append_text;
pub mod audio;
pub mod field_dictation;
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
pub mod profile_values;
pub mod profiles;
pub mod shortcuts;
pub mod sound;
pub mod system;
pub mod text_output;
pub mod transcription;
pub mod transcription_settings;
pub mod user_files;
pub mod word_lists;

use crate::app_ports::cancel::cancel_current_operation;
use crate::settings_store::{get_settings, update_settings};
use danywhere_core::app_paths::AppPaths;
use danywhere_core::settings::{AppSettings, LogLevel};
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

#[tauri::command]
#[specta::specta]
pub fn cancel_operation(app: AppHandle) {
    cancel_current_operation(&app);
}

#[tauri::command]
#[specta::specta]
pub fn is_portable() -> bool {
    crate::portable::is_portable()
}

#[tauri::command]
#[specta::specta]
pub fn is_update_checks_locked() -> bool {
    crate::update_checks::forced_disabled()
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
    Ok(get_settings(&app))
}

#[tauri::command]
#[specta::specta]
pub fn get_default_settings() -> Result<AppSettings, String> {
    Ok(danywhere_core::settings::get_default_settings())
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
    use danywhere_platform::input::EnigoState;

    // Check if already initialized
    if app.try_state::<EnigoState>().is_some() {
        log::debug!("Enigo already initialized");
        return Ok(());
    }

    if !danywhere_platform::input::enigo_wanted(&crate::settings_store::get_settings(&app)) {
        log::debug!("Running without Accessibility; not initializing Enigo");
        return Ok(());
    }

    // Try to initialize
    match EnigoState::new() {
        Ok(enigo_state) => {
            app.manage(enigo_state);
            log::info!("Enigo initialized successfully after permission grant");
            Ok(())
        }
        Err(e) => {
            if cfg!(target_os = "macos") {
                log::warn!(
                    "Failed to initialize Enigo: {} (accessibility permissions may not be granted)",
                    e
                );
            } else {
                log::warn!("Failed to initialize Enigo: {}", e);
            }
            Err(format!("Failed to initialize input system: {}", e))
        }
    }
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
    reset_bindings
}

/// Marker state to track if shortcuts have been initialized.
pub struct ShortcutsInitialized;

/// Initialize keyboard shortcuts.
/// On macOS, this should be called after accessibility permissions are granted.
/// This is idempotent - calling it multiple times is safe.
#[specta::specta]
#[tauri::command]
pub fn initialize_shortcuts(app: AppHandle) -> Result<(), String> {
    // Check if already initialized
    if app.try_state::<ShortcutsInitialized>().is_some() {
        log::debug!("Shortcuts already initialized");
        return Ok(());
    }

    // Initialize shortcuts
    crate::shortcut::init_shortcuts(&app);

    // Mark as initialized before reconciling the macOS Secure Input fallback.
    app.manage(ShortcutsInitialized);
    crate::app_ports::secure_input::reconcile_fallback(&app);

    log::info!("Shortcuts initialized successfully");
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

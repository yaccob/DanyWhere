//! Commands that ask the system: its memory, whether it is a laptop, and how
//! DanyWhere learns window titles here.

use tauri::AppHandle;

use crate::window_capture::{self, AutomationStatus, WindowTitleAccess};

/// The computer's physical memory in bytes, as the post-processing setup
/// shows it (`get_post_process_setup_status` has it too).
#[tauri::command]
#[specta::specta]
pub fn get_system_memory_bytes() -> u64 {
    crate::system_memory::system_memory_bytes()
}

/// Checks if the Mac is a laptop by detecting battery presence
///
/// This uses pmset to check for battery information.
/// Returns true if a battery is detected (laptop), false otherwise (desktop)
#[tauri::command]
#[specta::specta]
pub fn is_laptop() -> Result<bool, String> {
    crate::helpers::clamshell::is_laptop()
}

/// How DanyWhere learns window titles here, for the settings.
#[tauri::command]
#[specta::specta]
pub async fn get_window_title_access(app: AppHandle) -> WindowTitleAccess {
    let own_id = app.config().identifier.clone();
    let access = crate::accessibility::state(&crate::settings::get_settings(&app));
    crate::runtime::spawn_blocking(move || window_capture::title_access(&own_id, access))
        .await
        .unwrap_or_else(|_| WindowTitleAccess::unknown())
}

/// Shows macOS's dialog asking whether DanyWhere may control the app
/// `bundle_id` (only reads its window title). The app has to be running.
#[tauri::command]
#[specta::specta]
pub async fn request_window_title_access(bundle_id: String) -> AutomationStatus {
    crate::runtime::spawn_blocking(move || window_capture::request_title_access(&bundle_id))
        .await
        .unwrap_or(AutomationStatus::Unknown)
}

#[tauri::command]
#[specta::specta]
pub fn get_secure_input_status(app: AppHandle) -> crate::secure_input::SecureInputStatus {
    crate::app_ports::secure_input::status(&app)
}

#[tauri::command]
#[specta::specta]
pub async fn run_keyboard_diagnostic(
    duration_secs: Option<u32>,
) -> Result<crate::secure_input::KeyboardDiagnosticReport, String> {
    crate::secure_input::run_diagnostic(duration_secs).await
}

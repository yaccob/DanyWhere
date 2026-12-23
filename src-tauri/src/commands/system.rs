//! Commands that ask the system: its memory, whether it is a laptop, and how
//! DanyWhere learns window titles here.

use tauri::AppHandle;

use danywhere_platform::window_capture;
use danywhere_platform::window_capture::{AutomationStatus, WindowTitleAccess};

/// DanyWhere: opens the main window at `page`, for the window's own keys and
/// the sidebar's gear, as the tray's menu does.
#[tauri::command]
#[specta::specta]
pub fn open_page(app: AppHandle, page: danywhere_core::events::SettingsPage) {
    crate::app_ports::main_window::open_page(&app, page);
}

/// DanyWhere: ends the app as the tray's Quit does, for the window's Ctrl+Q.
#[tauri::command]
#[specta::specta]
pub fn quit_app(app: AppHandle) {
    crate::app_ports::update_install::quit(&app);
}

/// Checks if the Mac is a laptop by detecting battery presence
///
/// This uses pmset to check for battery information.
/// Returns true if a battery is detected (laptop), false otherwise (desktop).
/// Off the main thread, which would wait for that program.
#[tauri::command(async)]
#[specta::specta]
pub fn is_laptop() -> Result<bool, String> {
    danywhere_audio::helpers::clamshell::is_laptop()
}

/// How DanyWhere learns window titles here, for the settings.
#[tauri::command]
#[specta::specta]
pub async fn get_window_title_access(app: AppHandle) -> WindowTitleAccess {
    let own_id = app.config().identifier.clone();
    let access =
        danywhere_platform::accessibility::state(&crate::settings_store::get_settings(&app));
    danywhere_core::runtime::spawn_blocking(move || window_capture::title_access(&own_id, access))
        .await
        .unwrap_or_else(|_| WindowTitleAccess::unknown())
}

/// Shows macOS's dialog asking whether DanyWhere may control the app
/// `bundle_id` (only reads its window title). The app has to be running.
#[tauri::command]
#[specta::specta]
pub async fn request_window_title_access(bundle_id: String) -> AutomationStatus {
    danywhere_core::runtime::spawn_blocking(move || {
        window_capture::request_title_access(&bundle_id)
    })
    .await
    .unwrap_or(AutomationStatus::Unknown)
}

#[tauri::command]
#[specta::specta]
pub fn get_secure_input_status(app: AppHandle) -> danywhere_core::events::SecureInputStatus {
    crate::app_ports::secure_input::status(&app)
}

/// DanyWhere: which shortcuts the app that holds the keys stops, and what
/// helps.
#[tauri::command]
#[specta::specta]
pub fn get_key_lock(app: AppHandle) -> danywhere_core::key_lock::KeyLock {
    crate::app_ports::key_lock::lock(&app)
}

#[tauri::command]
#[specta::specta]
pub async fn run_keyboard_diagnostic(
    duration_secs: Option<u32>,
) -> Result<danywhere_platform::secure_input::KeyboardDiagnosticReport, String> {
    danywhere_platform::secure_input::run_diagnostic(duration_secs).await
}

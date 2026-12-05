//! Commands of the notices: the active ones, and the user dismissing one.
//! The store and its rules are the core's (`notices`).

use crate::app_ports::AppSide;
use tauri::{AppHandle, State};

use danywhere_core::notices;
use danywhere_core::notices::{Notice, NoticeCode, NoticeSource, NoticeStore};
use danywhere_core::surface::Surface;

#[tauri::command]
#[specta::specta]
pub fn get_active_notices(store: State<'_, NoticeStore>) -> Vec<Notice> {
    notices::active(&store)
}

/// The user is done with a notice. Matching the code leaves alone a newer
/// notice that replaced it after the user's view was drawn.
#[tauri::command]
#[specta::specta]
pub fn dismiss_notice(app: AppHandle, source: NoticeSource, code: NoticeCode) {
    notices::clear_matching(&AppSide::of(&app), source, Some(code));
}

/// Hides the overlay notice; it stays active in the tray and footer.
#[tauri::command]
#[specta::specta]
pub fn dismiss_overlay_notice(app: AppHandle) {
    Surface::dismiss_overlay_notice(&AppSide::of(&app));
}

/// DanyWhere: what the window's look for updates found: the version waiting
/// to be installed, or none (`notices::report_update`).
#[tauri::command]
#[specta::specta]
pub fn report_update_available(app: AppHandle, version: Option<String>) {
    notices::report_update(&AppSide::of(&app), version);
}

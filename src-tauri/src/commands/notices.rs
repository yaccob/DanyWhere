//! Commands of the notices: the active ones, and the user dismissing one.
//! The store and its rules are the core's (`notices`).

use tauri::{AppHandle, State};

use crate::notices::{self, Notice, NoticeCode, NoticeSource, NoticeStore};
use crate::surface::Surface;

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
    notices::clear_matching(&app, source, Some(code));
}

/// Hides the overlay notice; it stays active in the tray and footer.
#[tauri::command]
#[specta::specta]
pub fn dismiss_overlay_notice(app: AppHandle) {
    Surface::dismiss_overlay_notice(&app);
}

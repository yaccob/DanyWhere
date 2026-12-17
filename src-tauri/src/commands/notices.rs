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

/// DanyWhere: what the window's look for updates found: the newest
/// version, or none; skipped or not, the announcer decides what shows and
/// announces it once it may (`app_ports::update_announce::report`).
#[tauri::command]
#[specta::specta]
pub fn report_update_available(app: AppHandle, version: Option<String>) {
    crate::app_ports::update_announce::report(&app, version);
}

/// DanyWhere: the update file named an installer for the portable version
/// at an address that isn't one of DanyWhere's releases, and the button
/// opens the releases page instead (`isOwnReleaseUrl` in
/// `src/components/update-checker/portableInstaller.ts`). The log says so
/// without the address: whoever changed the file chose it.
#[tauri::command]
#[specta::specta]
pub fn report_update_address_not_ours() {
    log::warn!(
        "The update file named an installer address that isn't one of DanyWhere's releases; \
         the update button opens DanyWhere's releases page instead"
    );
}

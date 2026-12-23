//! DanyWhere: the app as its own Quit asks it (`danywhere_core::quit`), for
//! the tray's menu and macOS's menu bar.

use std::time::Duration;

use danywhere_core::app_windows::OwnWindow;
use danywhere_core::quit::Quits;
use log::{info, warn};
use tauri::AppHandle;
use tauri_specta::Event as _;

pub(crate) struct AppQuits<'a>(pub(crate) &'a AppHandle);

impl Quits for AppQuits<'_> {
    fn windows(&self) -> Vec<OwnWindow> {
        super::main_window::own_windows(self.0)
    }

    fn ask_windows_to_quit(&self) -> bool {
        crate::app_events::QuitAsked
            .emit(self.0)
            .inspect_err(|e| warn!("Quit: cannot ask the window: {e}"))
            .is_ok()
    }

    fn quit(&self) {
        super::update_install::quit(self.0);
    }

    fn quit_after(&self, limit: Duration) {
        let app = self.0.clone();
        std::thread::spawn(move || {
            std::thread::sleep(limit);
            if !super::update_install::quitting(&app) {
                info!("Quit: the window didn't quit within {limit:?}; it isn't waited for");
            }
            super::update_install::quit(&app);
        });
    }
}

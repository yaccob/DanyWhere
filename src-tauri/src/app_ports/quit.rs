//! DanyWhere: the app as its own Quit asks it (`danywhere_core::quit`), for
//! the tray's menu, macOS's menu bar, and macOS itself where it ends the app
//! (the Dock's Quit, a log-out).

use std::time::Duration;

use danywhere_core::app_windows::OwnWindow;
use danywhere_core::quit::{Quits, WindowsSaving};
use log::{info, warn};
use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;

pub(crate) struct AppQuits<'a>(pub(crate) &'a AppHandle);

impl Quits for AppQuits<'_> {
    fn windows(&self) -> Vec<OwnWindow> {
        super::main_window::own_windows(self.0)
    }

    fn ask_windows_to_save(&self) -> bool {
        crate::app_events::QuitAsked
            .emit(self.0)
            .inspect_err(|e| warn!("Quit: cannot ask the windows: {e}"))
            .is_ok()
    }

    fn saving(&self) -> &WindowsSaving {
        self.0.state::<WindowsSaving>().inner()
    }

    fn quit(&self) {
        super::update_install::quit(self.0);
    }

    fn quit_after(&self, limit: Duration) {
        let app = self.0.clone();
        std::thread::spawn(move || {
            std::thread::sleep(limit);
            if !super::update_install::quitting(&app) {
                info!("Quit: not every window saved within {limit:?}; none is waited for");
            }
            super::update_install::quit(&app);
        });
    }
}

/// From now on macOS's own end of the app (`terminate:`) takes the way of
/// every Quit first and goes on once DanyWhere quit ([`end`]). Other systems
/// ask nobody. On the main thread, once the app runs.
pub(crate) fn hear_the_system(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let Some(main) = objc2::MainThreadMarker::new() else {
            warn!("Quit: not on the main thread; macOS's own Quit asks no window");
            return;
        };
        let handle = app.clone();
        let heard = danywhere_platform::terminate::ask_first(main, move || {
            info!("Quit: macOS ends the app (the Dock's Quit, a log-out)");
            danywhere_core::quit::asked_by_system(
                &AppQuits(&handle),
                super::update_install::quitting(&handle),
            )
        });
        if let Err(e) = heard {
            warn!("Quit: macOS's own Quit asks no window: {e:?}");
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// Ends the app, DanyWhere's own Quit done: macOS's end that waits for it
/// goes on, else the app exits by itself.
pub(crate) fn end(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    if danywhere_platform::terminate::end_now() {
        return;
    }
    app.exit(0);
}

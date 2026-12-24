//! DanyWhere: a window of the app's own comes up where the person is, on
//! macOS over another program's full screen too: the app side of
//! `danywhere_platform::window_space`, which says why. Nothing on other
//! systems.
//!
//! While a window shows over another program's full screen, DanyWhere stays
//! out of the Dock, which isn't to be seen there, and comes back into it with
//! the first Space in front that is none (`window_close::follow_choice`).

use tauri::{AppHandle, WebviewWindow};

#[cfg(target_os = "macos")]
pub(crate) use mac::{arrived, dock_waits, look_again, watch};

#[cfg(target_os = "macos")]
mod mac {
    use std::sync::atomic::{AtomicBool, Ordering};

    use danywhere_platform::window_space;
    use tauri::Manager;

    use super::{AppHandle, WebviewWindow};
    use crate::app_ports::{main_window, window_close};

    /// Kept in Tauri's state from before the first window shows.
    #[derive(Default)]
    struct DockWaits(AtomicBool);

    /// Whether DanyWhere is to stay out of the Dock for now.
    pub(crate) fn dock_waits(app: &AppHandle) -> bool {
        app.try_state::<DockWaits>()
            .is_some_and(|waits| waits.0.load(Ordering::SeqCst))
    }

    fn set_dock_waits(app: &AppHandle, waits: bool) {
        if let Some(kept) = app.try_state::<DockWaits>() {
            kept.0.store(waits, Ordering::SeqCst);
        }
    }

    /// Follows the Spaces from now on. Once, on the main thread.
    pub(crate) fn watch(app: &AppHandle) {
        app.manage(DockWaits::default());
        let app = app.clone();
        window_space::on_change(move || look_again(&app));
    }

    /// Back into the Dock where nothing is in full screen any more: another
    /// Space came to the front, or DanyWhere did on another screen. On the
    /// main thread.
    pub(crate) fn look_again(app: &AppHandle) {
        if !dock_waits(app) {
            return;
        }
        let open: Vec<_> = main_window::own_labels(app)
            .iter()
            .filter_map(|label| app.get_webview_window(label))
            .filter(|window| window.is_visible().unwrap_or(false))
            .filter_map(|window| window.ns_window().ok())
            .collect();
        // SAFETY: the NSWindows behind the app's windows there are, on the
        // main thread.
        if unsafe { window_space::over_full_screen(&open) } {
            return;
        }
        set_dock_waits(app, false);
        window_close::follow_choice(app);
    }

    pub(super) fn come(app: &AppHandle, window: &WebviewWindow) {
        let Ok(ns_window) = window.ns_window() else {
            return;
        };
        // SAFETY: the live NSWindow behind `window`, on the main thread.
        let waits = unsafe { window_space::over_full_screen(&[ns_window]) };
        set_dock_waits(app, waits);
        if waits {
            log::info!(
                "The window {} shows over another program's full screen; the Dock waits",
                window.label()
            );
            window_close::show_in_dock(app, false);
        }
        // SAFETY: as above.
        unsafe { window_space::follow(ns_window, true) };
    }

    /// How long a window follows the person once it is shown: macOS moves one
    /// that was on another Space before only as DanyWhere comes to the front,
    /// a moment later.
    const FOLLOWS_FOR: std::time::Duration = std::time::Duration::from_secs(1);

    /// `window` is shown: it stays on its Space again [`FOLLOWS_FOR`] later,
    /// as every window does.
    pub(crate) fn arrived(app: &AppHandle, window: &WebviewWindow) {
        let (app, window) = (app.clone(), window.clone());
        let spawned = std::thread::Builder::new()
            .name("window-arrived".into())
            .spawn(move || {
                std::thread::sleep(FOLLOWS_FOR);
                let _ = app.run_on_main_thread(move || {
                    if let Ok(ns_window) = window.ns_window() {
                        // SAFETY: the live NSWindow behind `window`, on the
                        // main thread.
                        unsafe { window_space::follow(ns_window, false) };
                    }
                });
            });
        if let Err(error) = spawned {
            log::warn!("No thread to keep a window on its Space again: {error}");
        }
    }
}

/// Before `window` shows: it is to come to the Space the person is on. The
/// main thread does it, before whatever it is asked for afterwards.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
pub(crate) fn come(app: &AppHandle, window: &WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        let (handle, window) = (app.clone(), window.clone());
        let _ = app.run_on_main_thread(move || mac::come(&handle, &window));
    }
}

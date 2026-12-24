//! DanyWhere: a window of the app's own comes up where the person is, on
//! macOS over another program's full screen too: the app side of
//! `danywhere_platform::window_space`, which says why. Nothing on other
//! systems.
//!
//! While a window shows over another program's full screen, DanyWhere stays
//! out of the Dock, which isn't to be seen there, and comes back into it with
//! the first Space in front that is none (`window_close::follow_choice`).
//! Closing the last window there gives the front back to that program
//! ([`closed`]), as leaving the Dock does everywhere else.

use danywhere_core::app_windows::OwnWindow;
use tauri::{AppHandle, WebviewWindow};

#[cfg(target_os = "macos")]
pub(crate) use mac::{arrived, closed, dock_waits, look_again, watch};

/// The windows that say whether DanyWhere shows over a full screen: each of
/// `own` that shows, on whichever screen, and `called`, which is about to.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn asked_about<'a>(own: &'a [OwnWindow], called: Option<&str>) -> Vec<&'a str> {
    own.iter()
        .filter(|window| window.visible || called == Some(window.label.as_str()))
        .map(|window| window.label.as_str())
        .collect()
}

#[cfg(target_os = "macos")]
mod mac {
    use std::sync::atomic::{AtomicBool, Ordering};

    use danywhere_platform::window_space;
    use tauri::Manager;

    use super::{asked_about, AppHandle, WebviewWindow};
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
        if over_full_screen(app, None) {
            return;
        }
        set_dock_waits(app, false);
        window_close::follow_choice(app);
    }

    /// Whether one of the app's own windows that show, or `called`, which is
    /// about to, is over another program's full screen. On the main thread.
    fn over_full_screen(app: &AppHandle, called: Option<&WebviewWindow>) -> bool {
        let own = main_window::own_windows(app);
        let windows: Vec<_> = asked_about(&own, called.map(|window| window.label()))
            .into_iter()
            .filter_map(|label| app.get_webview_window(label)?.ns_window().ok())
            .collect();
        // SAFETY: the NSWindows behind the app's windows there are, on the
        // main thread.
        unsafe { window_space::over_full_screen(&windows) }
    }

    /// The person closed a window. Where it wasn't over another program's
    /// full screen, macOS hands the keyboard on by itself: to DanyWhere's
    /// next window, or, as DanyWhere leaves the Dock, to the program before
    /// it. Over a full screen DanyWhere is out of the Dock already and would
    /// keep the keyboard with no window there, so that what is typed or
    /// dictated next goes nowhere.
    pub(crate) fn closed(app: &AppHandle) {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if !dock_waits(&handle) {
                return;
            }
            let own = main_window::own_windows(&handle);
            let left = asked_about(&own, None).into_iter().any(|label| {
                handle
                    .get_webview_window(label)
                    .and_then(|window| window.ns_window().ok())
                    // SAFETY: the live NSWindow behind a window of the app's
                    // own, on the main thread.
                    .is_some_and(|window| unsafe { window_space::in_front(window) })
            });
            if !left {
                window_space::give_front_back();
            }
        });
    }

    pub(super) fn come(app: &AppHandle, window: &WebviewWindow) {
        let Ok(ns_window) = window.ns_window() else {
            return;
        };
        let waits = over_full_screen(app, Some(window));
        set_dock_waits(app, waits);
        if waits {
            log::info!(
                "The window {} shows over another program's full screen; the Dock waits",
                window.label()
            );
            window_close::show_in_dock(app, false);
        }
        // SAFETY: the live NSWindow behind `window`, on the main thread.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn own(windows: &[(&str, bool)]) -> Vec<OwnWindow> {
        windows
            .iter()
            .map(|(label, visible)| OwnWindow {
                label: label.to_string(),
                visible: *visible,
                minimized: false,
                focused: false,
            })
            .collect()
    }

    #[test]
    fn a_window_called_elsewhere_leaves_those_over_a_full_screen_counting() {
        // History over the full screen of one screen, the settings called
        // on the desktop of another.
        let windows = own(&[("main", true), ("settings", false), ("manual", false)]);
        assert_eq!(
            asked_about(&windows, Some("settings")),
            ["main", "settings"]
        );
    }

    #[test]
    fn a_window_called_while_it_shows_counts_once() {
        let windows = own(&[("main", true), ("settings", true)]);
        assert_eq!(asked_about(&windows, Some("main")), ["main", "settings"]);
    }

    #[test]
    fn with_none_called_the_windows_that_show_count() {
        let windows = own(&[("main", false), ("settings", true), ("manual", false)]);
        assert_eq!(asked_about(&windows, None), ["settings"]);
    }
}

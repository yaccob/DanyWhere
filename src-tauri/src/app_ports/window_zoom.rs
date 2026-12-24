//! DanyWhere: the size of each window's page (`danywhere_core::window_zoom`)
//! as the web views have it: WKWebView's page zoom, WebView2's zoom factor,
//! WebKitGTK's zoom level, each of which lays the page out anew.
//!
//! Every window gets it by its label, one added later too: as it is made
//! (`main_window::finish`) and after each stored change (`tray::AfterChange`),
//! whoever made that: a key, a menu, "Reset All Settings".

use danywhere_core::window_zoom::{self, ZoomStep};
use log::warn;
use tauri::{AppHandle, Manager, WebviewWindow};

use super::{main_window, AppSide};

/// Changes the size of the window `label`. Off the main thread: it writes the
/// settings.
pub(crate) fn change(app: &AppHandle, label: &str, step: ZoomStep) -> Result<(), String> {
    let there = main_window::own_labels(app);
    window_zoom::change(&AppSide::of(app), label, step, &there)?;
    // At once, not after what else a change of the settings has to do.
    follow(app);
    Ok(())
}

/// Changes the size of the window in front, for macOS's menu bar; nothing
/// where none is.
pub(crate) fn change_in_front(app: &AppHandle, step: ZoomStep) {
    let Some(label) = super::windows::in_front(app) else {
        return;
    };
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("window-zoom".into())
        .spawn(move || {
            if let Err(error) = change(&handle, &label, step) {
                warn!("The window {label} keeps its size: {error}");
            }
        });
    if let Err(error) = spawned {
        warn!("No thread to change a window's size: {error}");
    }
}

/// Shows the page of `window` at the size the settings have for it.
pub(crate) fn apply(app: &AppHandle, window: &WebviewWindow) {
    let zoom = crate::settings_store::get_settings(app).window_zoom;
    set(window, zoom.factor(window.label()));
}

/// Shows the page of every window of the app's own at the size the settings
/// have for it now. Never the recording overlay's. Off the main thread: one
/// call after the other, so that the last one sets the last size.
pub(crate) fn follow(app: &AppHandle) {
    let _following = super::windows::zooming(app);
    let zoom = crate::settings_store::get_settings(app).window_zoom;
    for label in main_window::own_labels(app) {
        if let Some(window) = app.get_webview_window(&label) {
            set(&window, zoom.factor(&label));
        }
    }
}

fn set(window: &WebviewWindow, factor: f64) {
    if let Err(error) = window.set_zoom(factor) {
        warn!("The window {} keeps its size: {error}", window.label());
    }
}

//! DanyWhere: the room on the overlay for why a recording shows no words
//! (`danywhere_core::preview_hint`), as for the hint about held keys
//! (`set_key_lock_hint`), whose place it takes: one of the two shows at a
//! time, in a window of the same size.

use std::sync::atomic::{AtomicBool, Ordering};

use danywhere_core::preview_hint::PreviewHint;
use tauri::AppHandle;
use tauri_specta::Event;

/// Whether the overlay has a [`PreviewHint`] to show.
static SHOWN: AtomicBool = AtomicBool::new(false);

pub(super) fn shown() -> bool {
    SHOWN.load(Ordering::SeqCst)
}

/// What the overlay says of the recording; `None`: nothing any more, and
/// its window shrinks again. Told before the recording's overlay shows, the
/// window has the room from the start, so nothing moves while one begins to
/// speak. `None` goes out with the overlay off too, so that no hint is left
/// for a later recording.
pub fn set(app_handle: &AppHandle, hint: Option<PreviewHint>) {
    let shows = hint.is_some() && super::overlay_shows(app_handle);
    SHOWN.store(shows, Ordering::SeqCst);
    if hint.is_some() && !shows {
        return;
    }
    let handle = app_handle.clone();
    let _ = app_handle.run_on_main_thread(move || {
        super::resize_for_hint_on_main(&handle);
        if let Err(e) = (crate::app_events::PreviewHintChanged { hint }).emit(&handle) {
            log::debug!("Failed to send PreviewHintChanged: {e}");
        }
    });
}

/// Gives the session's surface under the layer shell the size its hint
/// takes now.
#[cfg(target_os = "linux")]
pub(super) fn resize_layer_shell_on_main(app_handle: &AppHandle) {
    use tauri::Manager;
    let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") else {
        return;
    };
    let state = if super::OVERLAY_SESSION_LIVE.load(Ordering::SeqCst) {
        "streaming"
    } else {
        "recording"
    };
    let (width, height) = super::overlay_window_size(state, super::hint_shown());
    let position = crate::app_ports::dictation_state(app_handle)
        .overlay_look()
        .current(|| crate::settings_store::get_settings(app_handle))
        .position;
    match overlay_window.gtk_window() {
        Ok(gtk_window) => {
            super::configure_layer_shell_surface(&gtk_window, position, width, height)
        }
        Err(error) => log::error!("Failed to access GTK overlay window: {error}"),
    }
}

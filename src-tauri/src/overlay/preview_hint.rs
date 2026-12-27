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

#[cfg(test)]
mod tests {
    use super::super::{hint_shown, overlay_window_size, KEY_LOCK_HINT_SHOWN};
    use super::*;

    const RECORDS: [&str; 2] = ["recording", "streaming"];
    const OTHERS: [&str; 4] = ["transcribing", "processing", "notice", "live_notice"];

    /// The window's size for `state` as the app works it out now.
    fn size(state: &str) -> (f64, f64) {
        overlay_window_size(state, hint_shown())
    }

    /// One test for both flags, which the whole app shares.
    #[test]
    fn either_hint_gives_a_recording_its_room_and_takes_it_back() {
        let small = RECORDS.map(size);
        let others = OTHERS.map(size);
        let mut roomy = Vec::new();
        for flag in [&SHOWN, &KEY_LOCK_HINT_SHOWN] {
            flag.store(true, Ordering::SeqCst);
            roomy.push(RECORDS.map(size));
            assert_eq!(OTHERS.map(size), others, "only a recording has the lines");
            flag.store(false, Ordering::SeqCst);
            assert_eq!(RECORDS.map(size), small, "the old size again");
        }
        assert_eq!(roomy[0], roomy[1], "one hint in the other's place");
        for (small, roomy) in small.iter().zip(roomy[0]) {
            assert!(roomy.1 > small.1 && roomy.0 >= small.0);
        }
        // Both at once take the room of one, until both are gone.
        SHOWN.store(true, Ordering::SeqCst);
        KEY_LOCK_HINT_SHOWN.store(true, Ordering::SeqCst);
        assert_eq!(RECORDS.map(size), roomy[0]);
        KEY_LOCK_HINT_SHOWN.store(false, Ordering::SeqCst);
        assert_eq!(RECORDS.map(size), roomy[0]);
        SHOWN.store(false, Ordering::SeqCst);
        assert_eq!(RECORDS.map(size), small);
    }

    /// Read from the source, since each system compiles its own ways: every
    /// size of the window, on every system, asks for both hints.
    #[test]
    fn every_way_that_sizes_the_window_asks_for_both_hints() {
        let overlay = include_str!("../overlay.rs");
        let overlay = &overlay[..overlay.find("\nmod tests {").expect("its tests")];
        let here = include_str!("preview_hint.rs");
        let here = &here[..here.find("\nmod tests {").expect("these tests")];
        let mut ways = 0;
        for source in [overlay, here] {
            for (at, call) in source.match_indices("overlay_window_size(") {
                if source[..at].ends_with("fn ") {
                    continue;
                }
                let arguments = &source[at + call.len()..];
                let arguments = &arguments[..arguments.find(';').expect("its end")];
                assert!(arguments.contains("hint_shown()"), "{arguments}");
                ways += 1;
            }
        }
        assert!(ways >= 5, "found {ways}");
    }
}

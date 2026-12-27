//! The overlay while it is needed though it is switched off: a recording runs
//! that no key ends with its text where it is, and "Insert" on it is the way
//! to that text (`danywhere_core::offered_recording`, `app_ports::offered_recording`).

use std::sync::atomic::Ordering;

use danywhere_core::offered_recording::OverlayDoes;
use tauri::AppHandle;

/// Whether the overlay is switched on for the dictation, needed or not.
pub fn on_by_itself(app: &AppHandle) -> bool {
    crate::app_ports::dictation_state(app)
        .overlay_look()
        .switched_on(super::OVERLAY_ENABLED.load(Ordering::Relaxed))
}

/// Whether a recording's overlay has room for a line under its row: another
/// app holds the keys, the preview's model is missing
/// ([`hint_shown`](super::hint_shown)), or no key ends the recording here.
pub(super) fn says_more(app: &AppHandle) -> bool {
    super::hint_shown()
        || crate::app_ports::dictation_state(app)
            .offered_recording()
            .stands()
            .is_some()
}

/// An offer came or went: the overlay does what the core says, and has the
/// room for its line, or no longer.
pub fn follow(app: &AppHandle, does: OverlayDoes) {
    match does {
        OverlayDoes::Show => {
            super::show_recording_overlay(app);
            let state = crate::app_ports::dictation_state(app);
            // Its microphone may have delivered before anything showed.
            if state.offered_recording().ready(state.sessions().current()) {
                super::emit_recording_ready(app);
            }
        }
        // The dictation goes on, in its profile's look.
        OverlayDoes::Hide => crate::app_ports::dictation_state(app)
            .overlay_look()
            .keeping(|| super::hide_recording_overlay(app)),
        OverlayDoes::Nothing => {
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || super::resize_for_hint_on_main(&handle));
        }
    }
}

//! The overlay lent to an older dictation than the newest: that one is over
//! and hid the overlay, while the older one still waits for a language model
//! and "Insert" is offered for it (`danywhere_core::insert_now`). It shows
//! "Processing…" then, with ✕ and "Insert", in the look of the settings in
//! use, only while nothing else shows (`NoticeReturn::lend`; a state of the
//! workflow gives way, and comes back after it): a notice, a
//! short message or a new recording keeps or takes the overlay, and where
//! that hides while the offer still stands, the overlay is lent again.

use danywhere_core::insert_now::Offer;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::app_events::overlay::ShowOverlay;

/// The overlay's state of a dictation that is post-processed.
const STATE: &str = "processing";

/// Lends the overlay for `offer`, an older dictation's, if nothing has it;
/// asked at every look of its wait.
pub fn lend(app: &AppHandle, offer: Offer) {
    if !crate::app_ports::dictation_state(app)
        .notice_return()
        .is_free()
        || !super::overlay_shows(app)
    {
        return;
    }
    let handle = app.clone();
    // Every show runs on the main thread, and so does the hide below: one
    // asked for before the offer ended finds that here, or is hidden after.
    let _ = app.run_on_main_thread(move || {
        let state = crate::app_ports::dictation_state(&handle);
        if state.insert_now().offer() != offer || !state.notice_return().is_free() {
            return;
        }
        // What the newest dictation's pill said of itself isn't this one's;
        // its profile and signs follow the board of signs.
        super::set_dictation_context(&handle, false);
        super::set_dictation_pieces(&handle, None);
        super::set_dictation_instruction(&handle, None);
        state.notice_return().lend(|| {
            super::OVERLAY_SESSION_SHOWING.store(true, Ordering::SeqCst);
            super::OVERLAY_SESSION_LIVE.store(false, Ordering::SeqCst);
            super::place_overlay_on_main(&handle, STATE);
            if let Some(window) = handle.get_webview_window("recording_overlay") {
                let _ = ShowOverlay(STATE.to_string()).emit(&window);
            }
        });
    });
}

/// The offer ended: hides the overlay where it is still lent.
pub fn take_back(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if crate::app_ports::dictation_state(&handle)
            .notice_return()
            .is_lent()
        {
            super::hide_recording_overlay(&handle);
        }
    });
}

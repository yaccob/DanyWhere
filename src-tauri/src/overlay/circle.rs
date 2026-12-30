//! The workflow's state on the overlay (`danywhere_core::circle_sign`): its
//! show, its new name and its end, each on the main thread, and the clicks,
//! which go through it to what lies below. What is said when the core decides
//! (`app_ports::workflow_circle`).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use danywhere_core::circle_sign::CircleSign;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use super::{CIRCLE_STATE, OVERLAY_SHOW_GENERATION};

/// The show generation of the workflow's state on the overlay; it's on
/// screen while this matches `OVERLAY_SHOW_GENERATION`.
static SHOWN_AS: AtomicU64 = AtomicU64::new(u64::MAX);

/// Says which state the workflow is in now for its time, or until
/// something else shows (`danywhere_core::circle_sign`). On the main thread,
/// where the caller asked whether the overlay is free, so no recording's show
/// comes between.
pub fn show(app_handle: &AppHandle, sign: &CircleSign) {
    // Sent before the state, so the overlay has the name when it renders.
    send(app_handle, sign);
    let ticket = super::show_overlay_state_on_main(app_handle, CIRCLE_STATE);
    SHOWN_AS.store(
        OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst),
        Ordering::SeqCst,
    );
    let takes_the_keyboard = crate::app_ports::context_keys::overlay_takes_the_keyboard();
    match sign.shown_for(takes_the_keyboard) {
        Some(duration) => super::hide_unless_newer(app_handle, duration),
        None => crate::app_ports::dictation_state(app_handle)
            .notice_return()
            .stands(ticket),
    }
}

fn send(app_handle: &AppHandle, sign: &CircleSign) {
    let event = crate::app_events::CircleShown { sign: sign.clone() };
    if let Err(error) = event.emit_to(app_handle, "recording_overlay") {
        log::warn!("Failed to send the overlay the workflow's state: {error}");
    }
}

/// Whether the workflow's state shows on the overlay.
pub(super) fn shows() -> bool {
    SHOWN_AS.load(Ordering::SeqCst) == OVERLAY_SHOW_GENERATION.load(Ordering::SeqCst)
}

/// The overlay hid, and the state with it.
pub(super) fn hidden() {
    SHOWN_AS.store(u64::MAX, Ordering::SeqCst);
}

/// The state on the overlay has another name now, its number in
/// a picture drawn since: said in its place. On the main thread.
pub fn rename(app_handle: &AppHandle, sign: &CircleSign) {
    if shows() {
        send(app_handle, sign);
    }
}

/// Takes the workflow's state off the overlay where it still shows. On the
/// main thread.
pub fn take_off(app_handle: &AppHandle) {
    if shows() {
        let dictation = crate::app_ports::dictation_state(app_handle);
        dictation.notice_return().stands_no_more();
        // A dictation that shows nothing may be at work.
        dictation
            .overlay_look()
            .keeping(|| super::hide_recording_overlay(app_handle));
    }
}

/// Takes the workflow's state off the overlay as the app ends, at
/// once: nothing runs later on the main thread then.
pub fn take_off_at_exit(app_handle: &AppHandle) {
    if !shows() {
        return;
    }
    if let Some(overlay_window) = app_handle.get_webview_window("recording_overlay") {
        let _ = overlay_window.hide();
    }
}

/// Whether clicks on the overlay's window go to the application
/// below it now.
static CLICKS_GO_THROUGH: AtomicBool = AtomicBool::new(false);

/// Lets clicks on the overlay through to what lies below it, or
/// takes them again. After the show: GTK has a window to do it on only
/// then. Asked of the system at each show of a state, which may stand there for
/// long: Wayland's window is another one after a hide. An overlay that never
/// says a state is never touched.
pub(super) fn let_clicks_through(overlay_window: &tauri::webview::WebviewWindow, through: bool) {
    if !system_is_told(CLICKS_GO_THROUGH.swap(through, Ordering::SeqCst), through) {
        return;
    }
    if let Err(error) = overlay_window.set_ignore_cursor_events(through) {
        log::warn!("Failed to have clicks go through the overlay ({through}): {error}");
    }
}

/// Whether the system is told that clicks go `through`, where they went
/// `before` or didn't.
fn system_is_told(before: bool, through: bool) -> bool {
    before || through
}

#[cfg(test)]
mod tests {
    use super::system_is_told;

    /// The state may stand on the overlay for long, and what lies below it
    /// takes the clicks all the while: the system is told at each show of it,
    /// since a window that was hidden may have forgotten it (Wayland), and
    /// never where no state was said.
    #[test]
    fn clicks_go_through_at_each_show_of_the_state() {
        assert!(system_is_told(false, true));
        assert!(system_is_told(true, true));
        assert!(system_is_told(true, false));
        assert!(!system_is_told(false, false));
    }
}

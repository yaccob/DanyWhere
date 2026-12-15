//! Shared shortcut event handling logic
//!
//! This module contains the common logic for handling shortcut events,
//! used by both the Tauri and handy-keys implementations.

use log::{debug, info, warn};
use std::sync::Arc;
use std::time::Instant;
use tauri::{AppHandle, Manager};

use crate::actions::ACTION_MAP;
use crate::settings_store::get_settings;
use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::own_keys::Edge;
use danywhere_core::transcription_coordinator::TranscriptionCoordinator;

/// Handle a shortcut event from either implementation.
///
/// This function contains the shared logic for:
/// - Looking up the action in ACTION_MAP
/// - Handling the cancel binding (only fires when recording)
/// - Routing start and hold shortcuts to the coordinator, which decides
///   per press from the lists the combination is in (`start_keys`)
///
/// # Arguments
/// * `app` - The Tauri app handle
/// * `binding_id` - The ID of the binding (e.g., "transcribe", "cancel")
/// * `hotkey_string` - The string representation of the hotkey
/// * `is_pressed` - Whether this is a key press (true) or release (false)
/// * `at` - When the key went down or up, which a busy main thread can hear
///   of late (`danywhere_platform::hotkey_time`)
pub fn handle_shortcut_event(
    app: &AppHandle,
    binding_id: &str,
    hotkey_string: &str,
    is_pressed: bool,
    at: Instant,
) {
    // DanyWhere: a key DanyWhere sent after a dictation's text (`own_keys`)
    // is nobody's shortcut.
    let edge = if is_pressed { Edge::Down } else { Edge::Up };
    if sent_by_danywhere(app, binding_id, hotkey_string, edge) {
        return;
    }

    // DanyWhere: an end shortcut (`end_keys`), registered only while a
    // recording runs, ends it on its press.
    if let Some(end_id) = danywhere_core::end_keys::end_id_of(binding_id) {
        if is_pressed {
            match app.try_state::<TranscriptionCoordinator>() {
                Some(coordinator) => coordinator.finish_with_end_key(end_id),
                None => warn!("TranscriptionCoordinator is not initialized"),
            }
        }
        return;
    }

    // DanyWhere: an instruction shortcut (`instruction_keys`), registered
    // only while a recording runs and post-processing can run: its press
    // goes on to the instruction, its release may send it, so both go to
    // the coordinator.
    if let Some(instruction_id) = danywhere_core::instruction_keys::instruction_id_of(binding_id) {
        match app.try_state::<TranscriptionCoordinator>() {
            Some(coordinator) => coordinator.send_instruction_key(
                instruction_id,
                is_pressed,
                std::time::Duration::from_millis(get_settings(app).hold_threshold_ms),
                at,
            ),
            None => warn!("TranscriptionCoordinator is not initialized"),
        }
        return;
    }

    // DanyWhere: start and hold shortcuts (`start_keys`) go to the
    // coordinator, which finds what the combination is in the profile that
    // applies now.
    if danywhere_core::start_keys::is_dictation_binding(binding_id) {
        if let Some(coordinator) = app.try_state::<TranscriptionCoordinator>() {
            coordinator.send_input(
                binding_id,
                hotkey_string,
                is_pressed,
                std::time::Duration::from_millis(get_settings(app).hold_threshold_ms),
                at,
            );
        } else {
            warn!("TranscriptionCoordinator is not initialized");
        }
        return;
    }

    let Some(action) = ACTION_MAP.get(binding_id) else {
        warn!(
            "No action defined in ACTION_MAP for shortcut ID '{}'. Shortcut: '{}', Pressed: {}",
            binding_id, hotkey_string, is_pressed
        );
        return;
    };

    // Cancel binding: only fires when recording and key is pressed
    if binding_id == "cancel" {
        let audio_manager = app.state::<Arc<AudioRecordingManager>>();
        if audio_manager.is_recording() && is_pressed {
            action.start(app, binding_id, hotkey_string);
        }
        return;
    }

    // Remaining bindings (e.g. "test") use simple start/stop on press/release.
    if is_pressed {
        action.start(app, binding_id, hotkey_string);
    } else {
        action.stop(app, binding_id, hotkey_string);
    }
}

/// DanyWhere: a report of handy-keys on a hold shortcut registered
/// tap-through (`key_combo::registration`): the library decided tap or
/// hold, the coordinator follows it.
pub fn handle_tap_through_event(
    app: &AppHandle,
    binding_id: &str,
    hotkey_string: &str,
    phase: danywhere_core::transcription_coordinator::TapThroughPhase,
) {
    use danywhere_core::transcription_coordinator::TapThroughPhase;
    let edge = match phase {
        TapThroughPhase::Pressed => Edge::Down,
        TapThroughPhase::Held => Edge::Held,
        TapThroughPhase::Released | TapThroughPhase::Tapped => Edge::Up,
    };
    if sent_by_danywhere(app, binding_id, hotkey_string, edge) {
        return;
    }
    match app.try_state::<TranscriptionCoordinator>() {
        Some(coordinator) => coordinator.send_tap_through(binding_id, hotkey_string, phase),
        None => warn!("TranscriptionCoordinator is not initialized"),
    }
}

/// DanyWhere: whether `edge` of `binding_id`'s `hotkey_string` is a key
/// DanyWhere sent itself and has now heard back (`own_keys`). One a
/// shortcut of the recording took waits for the recording's end
/// ([`send_held_keys`]).
fn sent_by_danywhere(app: &AppHandle, binding_id: &str, hotkey_string: &str, edge: Edge) -> bool {
    let state = crate::app_ports::dictation_state(app);
    let own_keys = state.own_keys();
    let now = std::time::Instant::now();
    let own = if registered_only_while_recording(binding_id) {
        own_keys.is_own_in_recording(hotkey_string, edge, now)
    } else {
        own_keys.is_own(hotkey_string, edge, now)
    };
    if own {
        debug!("'{binding_id}' ({hotkey_string}, {edge:?}): a key DanyWhere sent itself; ignored");
    }
    own
}

/// DanyWhere: whether the shortcut `binding_id` is registered only while a
/// recording runs: the end and instruction shortcuts and Escape
/// (`profile_sync`, `register_cancel_shortcut`).
fn registered_only_while_recording(binding_id: &str) -> bool {
    binding_id == "cancel"
        || danywhere_core::end_keys::end_id_of(binding_id).is_some()
        || danywhere_core::instruction_keys::instruction_id_of(binding_id).is_some()
}

/// DanyWhere: the recording is over and its shortcuts are gone: the keys
/// DanyWhere sent that one of them took go out now, each only into the
/// window it was meant for (`own_keys::OwnKeys::after_recording`); the log
/// says what wasn't sent and why. The keys go out on a thread of their
/// own.
pub fn send_held_keys(app: &AppHandle) {
    use danywhere_core::own_keys::Held;
    let state = crate::app_ports::dictation_state(app);
    let own_keys = state.own_keys();
    if !own_keys.holds_any() {
        return;
    }
    let window = danywhere_platform::own_keys_out::front_window();
    let mut keys = Vec::new();
    for held in own_keys.after_recording(window.as_deref(), std::time::Instant::now()) {
        match held {
            Held::Send(key) => keys.push(key),
            Held::OtherWindow(key) => {
                info!("{key:?}, which the recording's shortcut took, isn't sent: another window is in front")
            }
            Held::WindowUnknown(key) => {
                info!("{key:?}, which the recording's shortcut took, isn't sent: the system names no window, so it can't be told the same")
            }
            Held::TooOld(key) => {
                info!("{key:?}, which the recording's shortcut took, isn't sent: it was taken too long ago")
            }
        }
    }
    if keys.is_empty() {
        return;
    }
    info!("Sending {keys:?} after the recording, which its shortcuts took");
    let host = crate::app_ports::platform::host(app);
    std::thread::spawn(move || {
        if let Err(error) = danywhere_platform::clipboard::press_keys(&host, keys) {
            warn!("The keys held for the recording's end weren't sent: {error}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::registered_only_while_recording;

    #[test]
    fn the_recordings_own_shortcuts_are_those_registered_only_while_it_runs() {
        let end = danywhere_core::end_keys::binding_id("end_1795307930035");
        let instruction = danywhere_core::instruction_keys::binding_id("instruction_1795307930036");
        assert!(registered_only_while_recording("cancel"));
        assert!(registered_only_while_recording(&end));
        assert!(registered_only_while_recording(&instruction));
        for always in [
            "transcribe",
            "transcribe_with_post_process",
            "paste_last",
            "test",
        ] {
            assert!(!registered_only_while_recording(always), "{always}");
        }
    }
}

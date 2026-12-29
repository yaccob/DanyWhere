//! Shared shortcut event handling logic
//!
//! This module contains the common logic for handling shortcut events,
//! used by both the Tauri and handy-keys implementations.

use log::warn;
use std::sync::Arc;
use std::time::Instant;
use tauri::{AppHandle, Manager};

use crate::actions::ACTION_MAP;
use crate::settings_store::get_settings;
use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::main_key::MainKeyReleases;
use danywhere_core::own_keys::{Edge, Heard, Release};
use danywhere_core::transcription_coordinator::TranscriptionCoordinator;
use danywhere_core::workflow::decide::{said_id, Said};

/// Handle a shortcut event from either implementation.
///
/// This function contains the shared logic for:
/// - Looking up the action in ACTION_MAP
/// - Handling the cancel binding (only fires when recording)
/// - Routing start and hold shortcuts to the coordinator, which decides
///   per press from the lists the combination is in (`start_keys`)
/// - Holding a release of one of Tauri's shortcuts back until the
///   combination's main key goes up (`danywhere_core::main_key`)
///
/// # Arguments
/// * `app` - The Tauri app handle
/// * `binding_id` - The ID of the binding (e.g., "transcribe", "cancel")
/// * `hotkey_string` - The string representation of the hotkey
/// * `is_pressed` - Whether this is a key press (true) or release (false)
/// * `at` - When the key went down or up, which a busy main thread can hear
///   of late (`danywhere_platform::hotkey_time`)
/// * `waits_for_main_key` - The combination as DanyWhere stores it
///   (`ShortcutBinding::current_binding`), where the backend may report its
///   release before its main key goes up: Tauri's shortcuts. `None` for
///   handy-keys, which reports it only then itself.
pub fn handle_shortcut_event(
    app: &AppHandle,
    binding_id: &str,
    hotkey_string: &str,
    is_pressed: bool,
    at: Instant,
    waits_for_main_key: Option<&str>,
) {
    // DanyWhere: a key DanyWhere sent after a dictation's text (`own_keys`)
    // is nobody's shortcut. A release its modifiers hid is handed on as it
    // is now once the person let go, and so is the release of a press
    // whose shortcut stepped aside before it came (`OwnKeys::stepped_aside`).
    let edge = if is_pressed { Edge::Down } else { Edge::Up };
    let release: Release = {
        let (app, binding_id, hotkey_string, combination) = (
            app.clone(),
            binding_id.to_string(),
            hotkey_string.to_string(),
            waits_for_main_key.map(str::to_string),
        );
        Box::new(move || {
            release_with_main_key(
                &app,
                &binding_id,
                &hotkey_string,
                combination.as_deref(),
                Instant::now(),
            )
        })
    };
    if sent_by_danywhere(app, binding_id, hotkey_string, edge, Some(release)) {
        return;
    }
    if !is_pressed {
        release_with_main_key(app, binding_id, hotkey_string, waits_for_main_key, at);
        return;
    }
    // DanyWhere: a press on a main key another combination holds, or held
    // on since its combination's release was reported, is no new press; its
    // release ends the combination the key belongs to (`main_key`).
    let goes_on = match waits_for_main_key {
        Some(combination) => app.try_state::<MainKeyReleases>().is_none_or(|releases| {
            let (handle, binding, hotkey) = (
                app.clone(),
                binding_id.to_string(),
                hotkey_string.to_string(),
            );
            releases.pressed(
                combination,
                at,
                Box::new(move |at| hand_on_shortcut_event(&handle, &binding, &hotkey, false, at)),
            )
        }),
        None => true,
    };
    if goes_on {
        hand_on_shortcut_event(app, binding_id, hotkey_string, true, at);
    }
}

/// DanyWhere: the person's release of `binding_id`, handed on when the main
/// key of `combination` goes up, with that moment
/// (`danywhere_core::main_key`): a lifted modifier alone ends nothing.
/// Without a combination, at once.
fn release_with_main_key(
    app: &AppHandle,
    binding_id: &str,
    hotkey_string: &str,
    combination: Option<&str>,
    at: Instant,
) {
    let (Some(combination), Some(releases)) = (combination, app.try_state::<MainKeyReleases>())
    else {
        return hand_on_shortcut_event(app, binding_id, hotkey_string, false, at);
    };
    let (handle, binding, hotkey) = (
        app.clone(),
        binding_id.to_string(),
        hotkey_string.to_string(),
    );
    releases.released(
        combination,
        at,
        Box::new(move |at| hand_on_shortcut_event(&handle, &binding, &hotkey, false, at)),
    );
}

/// DanyWhere: the key of `binding`, whose press went to the coordinator, went
/// up while nobody could hear it.
pub(super) fn released_unheard(
    app: &AppHandle,
    binding: &danywhere_core::settings::ShortcutBinding,
) {
    let keys = &binding.current_binding;
    hand_on_shortcut_event(app, &binding.id, keys, false, Instant::now());
}

/// [`handle_shortcut_event`] for an edge that is the person's.
fn hand_on_shortcut_event(
    app: &AppHandle,
    binding_id: &str,
    hotkey_string: &str,
    is_pressed: bool,
    at: Instant,
) {
    // DanyWhere: an end shortcut (`end_keys`), registered only while a
    // recording runs, ends it on its press; with the key it came as, since
    // the workflow may have boxes for one end on several keys, and its
    // release, since the same key may go on to the instruction elsewhere or
    // mean something in a circle without a recording.
    if let Some(end_id) = danywhere_core::end_keys::end_id_of(binding_id) {
        match app.try_state::<TranscriptionCoordinator>() {
            Some(coordinator) => coordinator.send_end_key(
                end_id,
                hotkey_string,
                is_pressed,
                std::time::Duration::from_millis(get_settings(app).hold_threshold_ms),
                at,
            ),
            None => warn!("TranscriptionCoordinator is not initialized"),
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
                hotkey_string,
                is_pressed,
                std::time::Duration::from_millis(get_settings(app).hold_threshold_ms),
                at,
            ),
            None => warn!("TranscriptionCoordinator is not initialized"),
        }
        return;
    }

    // DanyWhere: start and hold shortcuts (`start_keys`), and a start a
    // person added at rest under a binding of its own
    // (`workflow::decide::binding_of_exit`), go to the coordinator, which
    // finds what the combination is in the profile that applies now.
    if danywhere_core::start_keys::is_dictation_binding(binding_id)
        || danywhere_core::workflow::decide::is_exit_binding(binding_id)
    {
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
            said_id(binding_id),
            Said::of(binding_id, hotkey_string),
            is_pressed
        );
        return;
    };

    // Cancel binding: only fires when recording and key is pressed
    if binding_id == "cancel" {
        let audio_manager = app.state::<Arc<AudioRecordingManager>>();
        if audio_manager.is_recording() && is_pressed {
            crate::app_ports::cancel::cancel_pressed(app, hotkey_string, at);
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
/// hold, the coordinator follows it. The library keeps such a press by its
/// key and reports it released only when that key goes up; a lifted
/// modifier decides nothing.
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
    let release = (edge == Edge::Up).then(|| {
        let (app, binding_id, hotkey_string) = (
            app.clone(),
            binding_id.to_string(),
            hotkey_string.to_string(),
        );
        Box::new(move || hand_on_tap_through(&app, &binding_id, &hotkey_string, phase)) as Release
    });
    if sent_by_danywhere(app, binding_id, hotkey_string, edge, release) {
        return;
    }
    hand_on_tap_through(app, binding_id, hotkey_string, phase);
}

fn hand_on_tap_through(
    app: &AppHandle,
    binding_id: &str,
    hotkey_string: &str,
    phase: danywhere_core::transcription_coordinator::TapThroughPhase,
) {
    match app.try_state::<TranscriptionCoordinator>() {
        Some(coordinator) => coordinator.send_tap_through(binding_id, hotkey_string, phase),
        None => warn!("TranscriptionCoordinator is not initialized"),
    }
}

/// DanyWhere: whether `edge` of `binding_id`'s `hotkey_string` is a key
/// DanyWhere sent itself and has now heard back (`own_keys`): a shortcut
/// took it from the application after all, which the person is told. A
/// release DanyWhere's modifiers hid goes on with `release` once the
/// person let go (`OwnKeys::heard_then`), and a press keeps it for a
/// release its shortcut's stepping aside would lose (a tap-through key's
/// press keeps none: no such key steps aside for modifiers alone).
fn sent_by_danywhere(
    app: &AppHandle,
    binding_id: &str,
    hotkey_string: &str,
    edge: Edge,
    release: Option<Release>,
) -> bool {
    let state = crate::app_ports::dictation_state(app);
    let own = state.own_keys();
    let now = Instant::now();
    let heard = match release {
        Some(release) => own.heard_then(hotkey_string, edge, now, release),
        None => own.heard(hotkey_string, edge, now),
    };
    match heard {
        Heard::Persons => false,
        Heard::Own => true,
        Heard::OwnTaken(key) => {
            crate::app_ports::own_keys::taken(app, key, binding_id);
            true
        }
    }
}

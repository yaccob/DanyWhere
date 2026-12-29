//! DanyWhere: cancelling the dictation in progress, from anywhere in the
//! app (Escape, the overlay, the tray, the command, the remote control).
//! Every way hands the coordinator the same command
//! (`TranscriptionCoordinator::cancel`); the coordinator's thread decides
//! what it found and has the app clean up here ([`clean_up`], through
//! `coordinator_effects`), so nothing cleans up beside it. The dictation's
//! own shortcuts go with the coordinator's phase (`coordinator_effects`).

use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::transcription_coordinator::{clean_up_audio, TranscriptionCoordinator};
use danywhere_transcription::transcription::TranscriptionManager;
use log::info;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

use crate::app_surface::SurfaceExt;

pub use danywhere_core::transcription_coordinator::CleanUp;

/// Cancels the dictation in progress, whatever it does now.
pub fn cancel_current_operation(app: &AppHandle) {
    info!("Initiating operation cancellation...");
    match app.try_state::<TranscriptionCoordinator>() {
        Some(coordinator) => coordinator.cancel(),
        None => info!("No coordinator yet: nothing to cancel"),
    }
}

/// [`cancel_current_operation`] by the cancel shortcut `keys`, pressed at `at`:
/// nothing where the keys were given back to the app in front since
/// (`key_lease`).
pub fn cancel_pressed(app: &AppHandle, keys: &str, at: std::time::Instant) {
    info!("Initiating operation cancellation...");
    match app.try_state::<TranscriptionCoordinator>() {
        Some(coordinator) => coordinator.cancel_pressed(keys, at),
        None => info!("No coordinator yet: nothing to cancel"),
    }
}

/// Stops the recording and its transcription, and returns the app to
/// idle. Runs on the coordinator's thread only.
pub fn clean_up(app: &AppHandle, how: CleanUp) {
    // DanyWhere: the waits for a language model of the dictations it meets
    // end first, so that none of their texts goes in (`insert_now`).
    if let CleanUp::Cancel(cancelling) = &how {
        let state = app.state::<danywhere_core::dictation_state::DictationState>();
        state
            .insert_now()
            .cancel(cancelling, state.sessions().current());
    }
    let audio_manager = app.state::<Arc<AudioRecordingManager>>();
    audio_manager.cancel_recording();

    // DanyWhere: a spoken instruction the recording went on to goes with it
    // (`dictation_flow::instruction`), its text's transcription too.
    danywhere_core::dictation_flow::instruction::discard_pending(
        app.state::<danywhere_core::dictation_state::DictationState>()
            .instruction(),
    );
    // DanyWhere: its pill no longer counts the collected context along.
    app.state::<danywhere_core::dictation_state::DictationState>()
        .collected_pill()
        .cancel();

    // DanyWhere: a cancel the user asked for sounds, the lowest of the
    // sounds (user, 2026-11-27): after the output muted while recording is
    // back, as the stop sound, and with the dictation's profile's sounds,
    // before its profile ends below. A hold shortcut released too early is
    // no cancel and stays silent (`clean_up_audio`).
    let audio = clean_up_audio(how);
    if audio.remove_mute {
        audio_manager.remove_mute();
    }
    if let Some(sound) = audio.sound {
        info!("Cancelled; playing the cancel sound.");
        danywhere_audio::audio_feedback::play_feedback_sound(
            &app.state::<danywhere_core::app_paths::AppPaths>(),
            &app.state::<danywhere_core::app_profiles::CurrentDictation>()
                .settings(&crate::settings_store::get_settings(app)),
            sound,
        );
    }

    // Abandon any live streaming transcription, and stop a transcription
    // already in progress
    let tm = app.state::<Arc<TranscriptionManager>>();
    tm.cancel_stream();
    tm.cancel_transcription();

    // DanyWhere: the dictation's own profile ends with it.
    app.state::<danywhere_core::app_profiles::CurrentDictation>()
        .end();

    // DanyWhere: hide the overlay; the tray follows the coordinator's phase,
    // which the cancel changed.
    app.hide_overlay();

    // Unload model if immediate unload is enabled, before the coordinator
    // takes its next command, so a recording started next always loads
    // afresh; it doesn't wait for the cancelled work, so it never blocks
    // the coordinator's thread.
    tm.maybe_unload_immediately("cancellation");

    info!("Operation cancellation completed - returned to idle state");
}

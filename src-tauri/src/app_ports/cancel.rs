//! DanyWhere: cancelling the dictation in progress, from anywhere in the
//! app (Escape, the tray, the remote control, a hold shortcut released too
//! early). Moved here from `utils` (strand A4 of the backend rework): it
//! reaches the managers, the shortcuts, the tray and the overlay, so it is
//! the app's, not a platform adapter's.

use crate::app_surface::SurfaceExt;
use crate::shortcut;
use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::transcription_coordinator::TranscriptionCoordinator;
use danywhere_transcription::transcription::TranscriptionManager;
use log::info;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// Centralized cancellation function that can be called from anywhere in the app.
/// Handles cancelling both recording and transcription operations and updates UI state.
pub fn cancel_current_operation(app: &AppHandle) {
    cancel_operation(app, true);
}

/// DanyWhere: drops the running recording as a cancel does, for the
/// transcription coordinator itself (a hold shortcut alone released before
/// the hold threshold, `start_keys`): it already went idle, so it is not
/// told again.
pub fn discard_current_recording(app: &AppHandle) {
    cancel_operation(app, false);
}

/// The cancel; `notify_coordinator` tells the transcription coordinator.
fn cancel_operation(app: &AppHandle, notify_coordinator: bool) {
    info!("Initiating operation cancellation...");

    // Cancel any ongoing recording
    let audio_manager = app.state::<Arc<AudioRecordingManager>>();
    let recording_was_active = audio_manager.is_recording();
    // DanyWhere: whether a dictation was running at all (the tray records
    // every start, finish and cancel), for the cancel sound below.
    let dictation_was_running = recording_was_active || app.dictation_in_progress();
    audio_manager.cancel_recording();

    // Unregister the cancel shortcut asynchronously. DanyWhere: only after
    // the recording is stopped (review finding 14). A start whose
    // microphone opened before that and registers its keys only after this
    // finds nothing recording and unregisters them itself
    // (`dictation_start`); one whose microphone opens after it records, and
    // the coordinator drops it, since this cancel didn't see it
    // (`transcription_coordinator`).
    shortcut::unregister_cancel_shortcut(app);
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
    // before its profile ends below. A hold shortcut released too early
    // (`discard_current_recording`) is no cancel and stays silent.
    if dictation_was_running {
        audio_manager.remove_mute();
        if notify_coordinator {
            info!("Cancelled; playing the cancel sound.");
            danywhere_audio::audio_feedback::play_feedback_sound(
                &app.state::<danywhere_core::app_paths::AppPaths>(),
                &app.state::<danywhere_core::app_profiles::CurrentDictation>()
                    .settings(&crate::settings_store::get_settings(app)),
                danywhere_core::sound_type::SoundType::Cancel,
            );
        }
    }

    // Abandon any live streaming transcription, and stop a transcription
    // already in progress
    let tm = app.state::<Arc<TranscriptionManager>>();
    tm.cancel_stream();
    tm.cancel_transcription();

    // DanyWhere: the dictation's own profile ends with it.
    app.state::<danywhere_core::app_profiles::CurrentDictation>()
        .end();

    // Update tray icon and hide overlay
    app.set_tray_state(danywhere_core::tray_state::TrayIconState::Idle);
    app.hide_overlay();

    // Unload model if immediate unload is enabled. Done before notifying the
    // coordinator, so a recording started next always loads afresh; it
    // doesn't wait for the cancelled work, so it never blocks this thread.
    tm.maybe_unload_immediately("cancellation");

    // Notify coordinator so it can keep lifecycle state coherent.
    if let (true, Some(coordinator)) = (
        notify_coordinator,
        app.try_state::<TranscriptionCoordinator>(),
    ) {
        coordinator.notify_cancel(recording_was_active);
    }

    info!("Operation cancellation completed - returned to idle state");
}

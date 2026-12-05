//! DanyWhere: the app as the transcription coordinator's executor
//! (`transcription_coordinator::EffectRunner`): it starts and stops the
//! recordings, tells the windows the recording phase, and ends what a
//! dropped recording held. Moved out of `transcription_coordinator`, which
//! keeps the state machine and its thread and needs no app.

use std::sync::Arc;

use log::{debug, warn};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::app_events::RecordingStateEvent;
use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::end_keys::EndChoice;
use danywhere_core::start_keys::Roles;
use danywhere_core::transcription_coordinator::{
    EffectRunner, RecordingPhase, TranscriptionCoordinator,
};

/// The coordinator with the app as its executor. A function, not an
/// associated `TranscriptionCoordinator::new`: once the coordinator lives in
/// the core crate, the app can't add inherent methods to it (E0116).
pub fn app_coordinator(app: AppHandle) -> TranscriptionCoordinator {
    TranscriptionCoordinator::with_runner(AppEffects(app))
}

fn emit_recording_phase(app: &AppHandle, phase: RecordingPhase) {
    if let Err(e) = (RecordingStateEvent { phase }).emit(app) {
        warn!("Failed to emit recording state {phase:?}: {e}");
    }
}

/// DanyWhere: the app as the coordinator's executor.
struct AppEffects(AppHandle);

impl EffectRunner for AppEffects {
    fn start(&mut self, binding_id: &str, hotkey: &str) -> bool {
        start(&self.0, binding_id, hotkey)
    }

    fn stop(&mut self, binding_id: &str, hotkey: &str, end: &EndChoice) {
        crate::actions::stop_transcription(&self.0, binding_id, hotkey, end);
    }

    fn discard(&mut self, binding_id: &str) {
        debug!("Discarding the recording of '{binding_id}'");
        crate::app_ports::cancel::discard_current_recording(&self.0);
    }

    fn phase(&mut self, phase: RecordingPhase) {
        emit_recording_phase(&self.0, phase);
    }

    fn recording_locked_changed(&mut self, locked: bool) {
        crate::app_dictation_keys::recording_locked_changed(&self.0, locked);
    }

    fn roles(&mut self, binding_id: &str) -> Roles {
        let settings = crate::settings_store::get_settings(&self.0);
        let frontmost = danywhere_core::app_profiles::frontmost_if_choosing(
            &settings,
            &danywhere_platform::window_capture::SystemFrontmost,
        );
        danywhere_core::start_keys::roles_now(&settings, frontmost.as_deref(), binding_id)
    }

    fn recording_cancelled(&mut self) {
        drop(
            crate::app_ports::dictation_state(&self.0)
                .recording_hold()
                .take(),
        );
        // DanyWhere: no late ⌘C for the selection of a dropped recording.
        danywhere_platform::selected_text::discard();
    }

    /// DanyWhere: a step of the coordinator panicked (review finding 25):
    /// whatever the take still holds is dropped, as a cancel would, and the
    /// overlay says the dictation was interrupted; the next shortcut starts
    /// a new one.
    fn panicked(&mut self) {
        crate::app_ports::cancel::discard_current_recording(&self.0);
        danywhere_core::notices::raise(
            &crate::app_ports::AppSide::of(&self.0),
            danywhere_core::notices::Notice::new(
                danywhere_core::notices::NoticeCode::DictationInterrupted,
                danywhere_core::notices::NoticeSource::Dictation,
            ),
        );
    }

    /// DanyWhere: cuts the recording for its instruction (strand Z1,
    /// `dictation_flow::instruction`), only while the profile that applies
    /// now takes this instruction key (`instruction_keys::is_taken_now`: not
    /// "never"; on Linux too, user 2026-11-28), the profile its
    /// registration follows: a press that came through just before a change
    /// cuts nothing.
    fn begin_instruction(&mut self, binding_id: &str, instruction_id: &str) -> bool {
        let settings = crate::settings_store::get_settings(&self.0);
        let frontmost = danywhere_core::app_profiles::frontmost_if_choosing(
            &settings,
            &danywhere_platform::window_capture::SystemFrontmost,
        );
        if !danywhere_core::instruction_keys::is_taken_now(
            &settings,
            frontmost.as_deref(),
            instruction_id,
        ) {
            debug!("Instruction key '{instruction_id}': the profile now takes it not; no cut");
            return false;
        }
        // The dictation's settings now: its own profile's values, if any,
        // over the stored ones.
        let dictation = self
            .0
            .state::<danywhere_core::app_profiles::CurrentDictation>()
            .settings(&settings);
        crate::app_ports::dictation_flow::begin_instruction(
            &self.0,
            dictation,
            binding_id,
            instruction_id,
        )
    }
}

/// Execute a start effect; returns whether recording actually began, so the
/// state machine can roll back its optimistic transition on failure.
fn start(app: &AppHandle, binding_id: &str, _hotkey_string: &str) -> bool {
    // DanyWhere: decided and done through ports (`dictation_start`), so
    // tests run it without the app.
    crate::app_ports::dictation_start::start(app, binding_id);
    let recording = app
        .try_state::<Arc<AudioRecordingManager>>()
        .is_some_and(|a| a.is_recording());
    if !recording {
        debug!("Start for '{binding_id}' did not begin recording; staying idle");
        // DanyWhere: no stop or cancel follows; a hold its start may have
        // taken on DanyWhere's input source ends now, and so does the read
        // of its selection.
        drop(
            crate::app_ports::dictation_state(app)
                .recording_hold()
                .take(),
        );
        danywhere_platform::selected_text::discard();
    }
    recording
}

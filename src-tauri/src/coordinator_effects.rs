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
use danywhere_core::dictation_start::{SecretStart, StartOutcome};
use danywhere_core::end_keys::EndChoice;
use danywhere_core::settings::AppSettings;
use danywhere_core::start_keys::Roles;
use danywhere_core::transcription_coordinator::{
    Cancelling, DecidedBy, DictationPhase, EffectRunner, KeysNow, PhaseChange, RecordingPhase,
    TranscriptionCoordinator,
};
use danywhere_core::workflow::Kept;
use danywhere_transcription::transcription::TranscriptionManager;

/// Chooses who decides a dictation, the coordinator or the workflow's rules
/// (`DecidedBy`), and hands it to the core: once, before anything reads the
/// settings, whose workflows are read as the one that decides runs them.
pub fn choose_who_decides(app: &AppHandle) {
    DecidedBy::choose(
        &app.config().identifier,
        cfg!(debug_assertions),
        danywhere_core::env_vars::env_var_os(DecidedBy::VARIABLE).as_deref(),
    )
    .decides();
    let who = DecidedBy::chosen();
    log::info!("What a key does to a dictation is decided by: {who:?}");
}

/// The coordinator with the app as its executor; [`choose_who_decides`] comes
/// before it. A function, not an associated `TranscriptionCoordinator::new`:
/// once the coordinator lives in the core crate, the app can't add inherent
/// methods to it (E0116).
pub fn app_coordinator(app: AppHandle) -> TranscriptionCoordinator {
    TranscriptionCoordinator::with_runner(AppEffects {
        app,
        secret: None,
        keys_now: None,
        layer_now: None,
        stopped: None,
        kept: Default::default(),
        ended: None,
    })
}

fn emit_recording_phase(app: &AppHandle, phase: RecordingPhase) {
    if let Err(e) = (RecordingStateEvent { phase }).emit(app) {
        warn!("Failed to emit recording state {phase:?}: {e}");
    }
}

/// DanyWhere: the app as the coordinator's executor.
struct AppEffects {
    app: AppHandle,
    /// A hold shortcut's dictation started secretly, until its press is a
    /// hold (revealed) or a tap (dropped).
    secret: Option<SecretStart>,
    /// The settings the keys follow now and their workflow, as the step
    /// of a key's edge read them first ([`EffectRunner::workflow`]), for
    /// its press's roles in the same step.
    keys_now: Option<(AppSettings, Arc<Kept>)>,
    /// The layer the workflow of that step is of: the profile whose keys
    /// apply, by its id (`EffectRunner::workflow_layer`).
    layer_now: Option<String>,
    /// The recording session stopped last, whose end names it.
    stopped: Option<u64>,
    /// The keys that go in with the text of the recording stopped next.
    kept: danywhere_core::workflow::orders::KeptKeys,
    /// The exit the recording stopped next ends through, in its workflow.
    ended: Option<(danywhere_core::workflow::Followed, String)>,
}

/// [`AppEffects::read_keys_and_layer`], for whoever has the app alone.
fn keys_and_layer_now(app: &AppHandle) -> (AppSettings, Arc<Kept>, String) {
    let settings = crate::settings_store::get_settings(app);
    let (now, layer, _) = crate::app_ports::held_key::keys_and_layer(app, &settings);
    // During a recording, the workflow it kept with its keys, as the
    // shortcuts registered and the run mean (`profile_sync::keys_meant`).
    let (now, kept) = crate::shortcut::profile_sync::keys_meant(
        &now,
        &layer,
        danywhere_core::append_text::KeyPlatform::current(),
        &crate::shortcut::profile_sync::kept_workflows(app),
    );
    (now, kept, layer)
}

/// DanyWhere: the keys that apply now, as a key's edge hands them to the
/// coordinator ([`EffectRunner::workflow`]), for asking what the release of
/// the key that holds the recording would come to
/// (`PhaseBoard::end_if_let_go`).
pub(crate) fn keys_now(app: &AppHandle) -> KeysNow {
    let (now, kept, layer) = keys_and_layer_now(app);
    KeysNow {
        workflow: Some(kept),
        layer: Some(layer),
        hold_threshold: std::time::Duration::from_millis(now.hold_threshold_ms),
    }
}

impl AppEffects {
    /// DanyWhere: the settings the keys follow now (the profile that
    /// applies now, or the one a held key's recording began in,
    /// `app_profiles::HeldKey`) and their workflow, kept since the last
    /// change of the settings.
    fn read_keys_now(&self) -> (AppSettings, Arc<Kept>) {
        let (now, kept, _) = self.read_keys_and_layer();
        (now, kept)
    }

    /// [`Self::read_keys_now`] with the id of the profile whose keys apply
    /// now: the one the application in front chooses, else the one in use
    /// (`EffectRunner::workflow_layer`). A held key that keeps the keys of
    /// the profile its recording began in keeps that one's workflow too,
    /// whatever the id says.
    fn read_keys_and_layer(&self) -> (AppSettings, Arc<Kept>, String) {
        keys_and_layer_now(&self.app)
    }

    /// DanyWhere: drops a secret recording without a trace: no sound, no
    /// overlay, no History entry, nothing on disk; the recorder discards
    /// what it collected. A secret start left behind ends its profile.
    fn drop_secret_silently(&mut self) {
        if let Some(secret) = self.secret.take() {
            crate::app_ports::dictation_start::discard_secret(&self.app, secret);
        }
        if let Some(recorder) = self.app.try_state::<Arc<AudioRecordingManager>>() {
            recorder.cancel_recording();
        }
    }
}

impl EffectRunner for AppEffects {
    fn start(&mut self, binding_id: &str, hotkey: &str) -> bool {
        let started = start(&self.app, binding_id, hotkey);
        // DanyWhere: a key that holds the recording keeps its profile's
        // keys while it means nothing in the profile in front (A239, 4);
        // after the start, which doesn't wait for it.
        if started {
            crate::app_ports::held_key::key_holds(&self.app, hotkey);
            crate::app_ports::offered_recording::started(&self.app, binding_id);
        }
        started
    }

    fn stop(&mut self, binding_id: &str, hotkey: &str, end: &EndChoice) {
        crate::app_ports::held_key::key_let_go(&self.app);
        // DanyWhere: a stop from elsewhere (the remote control, a service)
        // while the recording is still secret: it shows first, so the stop
        // ends a dictation like any other and its flow tells the coordinator
        // when it is done.
        if self.secret.is_some() {
            debug!("Stop of '{binding_id}' while it was secret: shown first");
            self.reveal(binding_id);
        }
        let session = crate::actions::current_recording_session(&self.app);
        self.stopped = Some(session);
        let kept = std::mem::take(&mut self.kept);
        let ended = self.ended.take();
        // DanyWhere: before its flow, so that all of it is thrown away and
        // nothing typed after the end key is (`shortcut::typed_keys`).
        let drops =
            |(of, exit): &(danywhere_core::workflow::Followed, String)| of.kept.drops_typed(exit);
        if ended.as_ref().is_some_and(drops) {
            if let Some(typed) = crate::shortcut::typed_keys::of(&self.app) {
                typed.on_dropped(session);
            }
        }
        crate::actions::stop_transcription(&self.app, binding_id, hotkey, kept, end, ended);
    }

    fn keep_keys(&mut self, kept: danywhere_core::workflow::orders::KeptKeys) {
        self.kept = kept;
    }

    fn ended_through(&mut self, followed: danywhere_core::workflow::Followed, exit: String) {
        self.ended = Some((followed, exit));
    }

    fn press_keys(&mut self, keys: Vec<String>) {
        crate::app_ports::own_keys::press_now(&self.app, &keys);
    }

    fn stopped_session(&mut self) -> Option<u64> {
        self.stopped
    }

    fn discard(&mut self, binding_id: &str) {
        debug!("Discarding the recording of '{binding_id}'");
        crate::app_ports::held_key::key_let_go(&self.app);
        if self.secret.is_some() {
            self.drop_secret_silently();
            return;
        }
        crate::app_ports::cancel::clean_up(&self.app, crate::app_ports::cancel::CleanUp::Discard);
    }

    /// DanyWhere: a hold shortcut alone's recording holds back what its
    /// live preview would hand a server until the press is a dictation
    /// (`TranscriptionManager::hold_back_server_audio`, A245).
    fn hold_back_server_audio(&mut self, held_back: bool) {
        if let Some(tm) = self.app.try_state::<Arc<TranscriptionManager>>() {
            tm.hold_back_server_audio(held_back);
        }
    }

    /// DanyWhere: the press is a dictation now: the held-back audio goes,
    /// from the press on.
    fn server_audio_may_go(&mut self) {
        if let Some(tm) = self.app.try_state::<Arc<TranscriptionManager>>() {
            tm.let_server_audio_go();
        }
    }

    /// DanyWhere: whether the overlay shows by the look of the recording
    /// that runs; asked before its discard lets that look go.
    fn overlay_shows(&mut self) -> bool {
        crate::overlay::overlay_shows(&self.app)
    }

    /// DanyWhere: the discard was of a hold shortcut alone released too
    /// soon: the overlay may say so (`app_ports::key_hints`).
    fn held_too_short(&mut self, _binding_id: &str, overlay_shows: bool) {
        crate::app_ports::key_hints::held_too_short(&self.app, overlay_shows);
        // DanyWhere: no dictation's end, for an update's quiet minute.
        crate::app_ports::update_announce::held_too_short(&self.app);
    }

    /// DanyWhere: a cancel handed in from anywhere (`app_ports::cancel`):
    /// the coordinator found `cancelling`; the clean-up runs here only.
    fn cancel(&mut self, cancelling: &Cancelling) {
        crate::app_ports::held_key::key_let_go(&self.app);
        crate::app_ports::cancel::clean_up(
            &self.app,
            crate::app_ports::cancel::CleanUp::Cancel(*cancelling),
        );
    }

    /// DanyWhere: a hold shortcut's tap-through press: only the microphone
    /// (`app_ports::dictation_start::start_secret`). It counts as begun even
    /// when the microphone failed: the failure is told at the reveal, so a
    /// tapped key never raises a notice.
    fn start_secret(&mut self, binding_id: &str, hotkey: &str) -> bool {
        if self.secret.is_some() {
            debug!("A secret start was left behind; dropped");
            self.drop_secret_silently();
        }
        self.secret = Some(crate::app_ports::dictation_start::start_secret(
            &self.app, binding_id,
        ));
        crate::app_ports::held_key::key_holds(&self.app, hotkey);
        true
    }

    /// DanyWhere: the press is a hold: everything else a start does. A start
    /// the model or the microphone refuses drops the recording quietly, its
    /// notice told.
    fn reveal(&mut self, binding_id: &str) -> bool {
        let Some(secret) = self.secret.take() else {
            warn!("Reveal of '{binding_id}' without a secret start");
            return false;
        };
        let outcome = crate::app_ports::dictation_start::reveal(&self.app, binding_id, secret);
        let recording = matches!(outcome, StartOutcome::Recording(_))
            && self
                .app
                .try_state::<Arc<AudioRecordingManager>>()
                .is_some_and(|recorder| recorder.is_recording());
        if !recording {
            debug!("Reveal of '{binding_id}' did not go on recording; dropped");
            if let Some(recorder) = self.app.try_state::<Arc<AudioRecordingManager>>() {
                recorder.cancel_recording();
            }
            drop(
                crate::app_ports::dictation_state(&self.app)
                    .recording_hold()
                    .take(),
            );
        } else {
            crate::app_ports::offered_recording::started(&self.app, binding_id);
        }
        recording
    }

    /// DanyWhere: the key was tapped and went to the app: the recording goes
    /// without a trace.
    fn discard_secret(&mut self, binding_id: &str) {
        debug!("Tap of '{binding_id}': its secret recording is dropped");
        crate::app_ports::held_key::key_let_go(&self.app);
        self.drop_secret_silently();
    }

    /// DanyWhere: what follows the dictation's phase. While a recording
    /// shows, its own shortcuts (Escape, the end and instruction
    /// shortcuts) are registered and a hold shortcut's press is the
    /// shortcut's at once (`handy_keys`); a locked recording releases the
    /// dictation shortcuts (`dictation_key_inserts`); the end of the
    /// dictation gives them back, however it came about; the tray shows the
    /// phase.
    fn phase_changed(&mut self, from: DictationPhase, to: DictationPhase) {
        debug!("Dictation phase {from:?} -> {to:?}");
        // DanyWhere: a sign that the dictation moves, for "Forward typed
        // keys"' refreshing of what it holds (`typed_keys::Keeper::on_sign`).
        if let Some(typed) = crate::shortcut::typed_keys::of(&self.app) {
            typed.on_sign(matches!(
                to,
                DictationPhase::Starting | DictationPhase::Recording { .. }
            ));
        }
        let change = PhaseChange::between(from, to);
        if let Some(locked) = change.locked {
            crate::app_dictation_keys::recording_locked_changed(&self.app, locked);
            // DanyWhere: a locked recording no longer holds on its start
            // or hold shortcut; an instruction key that cut it still does.
            if locked {
                crate::app_ports::held_key::key_locked(&self.app);
            }
        }
        if let Some(shown) = change.recording_shown {
            if shown {
                crate::shortcut::register_cancel_shortcut(&self.app);
            } else {
                crate::shortcut::unregister_cancel_shortcut(&self.app);
            }
            crate::shortcut::handy_keys::set_tap_through_paused(&self.app, shown);
        }
        if change.went_idle {
            crate::app_ports::held_key::key_let_go(&self.app);
            crate::app_dictation_keys::dictation_went_idle(&self.app);
            // DanyWhere: an update waiting for the dictation's end goes on.
            crate::app_ports::update_install::dictation_ended(&self.app);
            // DanyWhere: no dictation's signs stay on the overlay that
            // nothing holds any more (`server_sign::told`).
            crate::dictation_place::dictations_over(&self.app);
            // DanyWhere: the workflow's state comes back, also after a
            // dictation that hid no overlay (`circle_sign`).
            crate::app_ports::workflow_circle::overlay_free(&self.app);
        }
        // DanyWhere: an update waits for a dictation's end and a minute.
        crate::app_ports::update_announce::phase_changed(&self.app, from, to);
        // DanyWhere: the tray shows the phase (`DictationPhase::tray`).
        if change.tray.is_some() {
            crate::tray::refresh_tray_icon(&self.app);
        }
    }

    fn phase(&mut self, phase: RecordingPhase) {
        if phase == RecordingPhase::StartFailed {
            crate::app_ports::held_key::key_let_go(&self.app);
        }
        // DanyWhere: "Forward typed keys" holds from the start, marks the
        // end and lets go on a cancel (`shortcut::typed_keys`).
        if let Some(typed) = crate::shortcut::typed_keys::of(&self.app) {
            typed.on_phase(phase);
        }
        // DanyWhere: a window that takes every key is told while it records.
        crate::app_ports::key_lock::on_phase(&self.app, phase);
        // DanyWhere: why it shows no words is said while it records.
        crate::app_ports::preview_hint::on_phase(&self.app, phase);
        emit_recording_phase(&self.app, phase);
    }

    /// DanyWhere: a recording that came to count as tapped shows what the
    /// end on its key's combination does (`dictation_start::plan_tapped`):
    /// ➤ for its text, the speech bubble and the paperclip, in the
    /// dictation's profile, while it is the newest session.
    fn tapped(&mut self, binding_id: &str) {
        let state = crate::app_ports::dictation_state(&self.app);
        // While no key ends it, its text goes to nobody.
        if state.offered_recording().stands().is_none() {
            crate::app_ports::offered_recording::as_planned(&self.app, binding_id);
        }
    }

    fn roles(&mut self, binding_id: &str) -> Roles {
        let (now, kept) = self.keys_now.take().unwrap_or_else(|| self.read_keys_now());
        // DanyWhere: while another app holds the keys and what ends the
        // recording doesn't get through, a start shortcut ends too.
        let uncovered = crate::app_ports::secure_input::uncovered(&self.app);
        let does = crate::shortcut::profile_sync::done_in_recording(
            &uncovered,
            &now,
            &kept,
            danywhere_core::delivery::INSERT_SERVICE_AVAILABLE,
            &crate::shortcut::profile_sync::kept_workflows(&self.app),
        );
        Roles {
            way_out: danywhere_core::key_lock::way_out(&uncovered, &does, binding_id),
            // DanyWhere: as the workflow of the profile whose keys apply
            // now (`app_profiles::HeldKey`) has it, kept since the last
            // change of the settings (`workflow::roles`).
            ..danywhere_core::workflow::roles::roles(&kept, &now, binding_id)
        }
    }

    fn workflow(&mut self) -> Option<Arc<Kept>> {
        let (now, kept, layer) = self.read_keys_and_layer();
        self.keys_now = Some((now, Arc::clone(&kept)));
        self.layer_now = Some(layer);
        Some(kept)
    }

    fn workflow_layer(&mut self) -> Option<String> {
        self.layer_now.take()
    }

    fn is_followed(&mut self, before: &Kept) -> bool {
        let settings = crate::settings_store::get_settings(&self.app);
        crate::shortcut::profile_sync::kept_workflows(&self.app).is_followed(
            &settings,
            danywhere_core::append_text::KeyPlatform::current(),
            settings.keyboard_implementation,
            before,
        )
    }

    fn workflow_followed(&mut self, followed: Option<danywhere_core::workflow::Followed>) {
        // The shortcuts registered during the recording follow the same
        // workflow as the run (`shortcut::profile_sync::desired_during`).
        if crate::shortcut::profile_sync::kept_workflows(&self.app).follow(followed) {
            crate::shortcut::profile_sync::sync_now(&self.app);
        }
    }

    /// DanyWhere: the shortcuts registered follow the circle the workflow is
    /// in and the keys down.
    fn stands(&mut self, standing: &danywhere_core::transcription_coordinator::Standing) {
        crate::shortcut::profile_sync::kept_workflows(&self.app).stand(standing.clone());
        crate::shortcut::profile_sync::sync_now(&self.app);
    }

    fn records(&mut self) -> Option<bool> {
        let recorder = self.app.try_state::<Arc<AudioRecordingManager>>()?;
        Some(recorder.is_recording())
    }

    fn insert_offered(&mut self, offer: Option<u32>, binding_id: &str, before: bool) {
        crate::app_ports::offered_recording::told(&self.app, offer, binding_id, before);
    }

    /// DanyWhere: none on Wayland with the system's shortcuts, as the page
    /// "Workflow" says of the keys there (`workflow::view::keys_unheard`).
    fn keys_are_heard(&self) -> bool {
        #[cfg(target_os = "linux")]
        let wayland = danywhere_platform::utils::is_wayland();
        #[cfg(not(target_os = "linux"))]
        let wayland = false;
        let settings = crate::settings_store::get_settings(&self.app);
        danywhere_core::workflow::view::keys_unheard(
            settings.keyboard_implementation,
            danywhere_core::append_text::KeyPlatform::current(),
            wayland,
        )
        .is_none()
    }

    fn recording_cancelled(&mut self) {
        drop(
            crate::app_ports::dictation_state(&self.app)
                .recording_hold()
                .take(),
        );
    }

    fn start_held(&mut self, binding_id: &str) {
        // DanyWhere: an update is being installed and DanyWhere starts
        // again or quits; nothing was recorded. A hold shortcut's
        // tap-through press comes here only once it turned out a hold, when
        // it would have shown on the overlay.
        log::info!("Start of '{binding_id}' refused: an update is being installed");
        danywhere_core::notices::raise(
            &crate::app_ports::AppSide::of(&self.app),
            danywhere_core::notices::Notice::new(
                danywhere_core::notices::NoticeCode::RestartingForUpdate,
                danywhere_core::notices::NoticeSource::Dictation,
            ),
        );
    }

    /// DanyWhere: a step of the coordinator panicked (review finding 25):
    /// whatever the take still holds is dropped, as a cancel would, and the
    /// overlay says the dictation was interrupted; the next shortcut starts
    /// a new one.
    fn panicked(&mut self) {
        // A secret start goes with the take; the cancel below ends its
        // profile.
        self.secret = None;
        crate::app_ports::cancel::clean_up(&self.app, crate::app_ports::cancel::CleanUp::Discard);
        danywhere_core::notices::raise(
            &crate::app_ports::AppSide::of(&self.app),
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
    fn begin_instruction(
        &mut self,
        binding_id: &str,
        instruction_id: &str,
        pressed_at: std::time::Instant,
    ) -> bool {
        let settings = crate::settings_store::get_settings(&self.app);
        let frontmost = danywhere_core::app_profiles::frontmost_if_choosing(
            &settings,
            &crate::app_ports::AppSide::of(&self.app),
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
            .app
            .state::<danywhere_core::app_profiles::CurrentDictation>()
            .settings(&settings);
        crate::app_ports::dictation_flow::begin_instruction(
            &self.app,
            dictation,
            binding_id,
            instruction_id,
            pressed_at,
        )
    }

    /// DanyWhere: a workflow's exit at rest that starts the spoken
    /// instruction (A8): a start as every start, its microphone, sound and
    /// profile, whose recording is the instruction from its first moment.
    fn start_instruction(&mut self, binding_id: &str, hotkey: &str) -> bool {
        if !self.start(binding_id, hotkey) {
            return false;
        }
        let settings = crate::settings_store::get_settings(&self.app);
        let dictation = self
            .app
            .state::<danywhere_core::app_profiles::CurrentDictation>()
            .settings(&settings);
        // What becomes of the pieces is the rule of the exit at rest that
        // started it, in the workflow the keys followed at its press.
        let kept = self
            .keys_now
            .as_ref()
            .map(|(_, kept)| Arc::clone(kept))
            .unwrap_or_else(|| self.read_keys_now().1);
        let pieces =
            danywhere_core::workflow::decide::pieces_at_instruction_start(&kept.made, binding_id);
        crate::app_ports::dictation_flow::begin_from_rest(
            &self.app, dictation, binding_id, &pieces,
        );
        true
    }

    /// DanyWhere: the instruction key's release still reaches the dictation
    /// where the application in front changes to a profile in which it means
    /// nothing (A239, 4).
    fn instruction_key_holds(&mut self, instruction_id: &str) {
        crate::app_ports::held_key::instruction_key_holds(&self.app, instruction_id);
    }

    /// DanyWhere: a tapped instruction key holds the recording no longer:
    /// the keys follow the profile in front again (A239, 4).
    fn instruction_key_let_go(&mut self) {
        crate::app_ports::held_key::instruction_key_let_go(&self.app);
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
        // taken on DanyWhere's input source ends now.
        drop(
            crate::app_ports::dictation_state(app)
                .recording_hold()
                .take(),
        );
    }
    recording
}

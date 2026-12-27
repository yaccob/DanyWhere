//! DanyWhere: the app as the ports of a dictation's start
//! (`dictation_start::StartPorts`): each port does what Handy's
//! `TranscribeAction::start` did there. Moved here from `dictation_start` in
//! step 1g of the backend rework.

use crate::app_ports::AppSide;
use std::sync::Arc;

use tauri::{AppHandle, Manager};

use danywhere_audio::audio_feedback::play_feedback_sound_blocking;
use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::app_profiles::{CurrentDictation, OverlayProfile};
use danywhere_core::dictation_start::{
    discard_secret_start, reveal_dictation, secret_start_opens_microphone, start_dictation,
    start_secretly, ProfileStart, SecretStart, StartModel, StartNotice, StartOutcome, StartOverlay,
    StartPorts, StartProfile, StartReport, StartSession,
};
use danywhere_core::insertion::InputMethod;
use danywhere_core::notices;
use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};
use danywhere_core::preview_hint::PreviewHint;
use danywhere_core::settings::AppSettings;
use danywhere_core::sound_type::SoundType;
use danywhere_core::speech_failure::{SpeechFailed, SpeechFailure};
use danywhere_transcription::model::ModelManager;
use danywhere_transcription::transcription::TranscriptionManager;

/// Starts a dictation with start shortcut `binding_id` in the app.
pub(crate) fn start(app: &AppHandle, binding_id: &str) -> StartOutcome {
    // DanyWhere: a spoken instruction left from an earlier recording that
    // never ended goes; this one starts without (`dictation_flow::instruction`).
    danywhere_core::dictation_flow::instruction::discard_pending(
        super::dictation_state(app).instruction(),
    );
    with_ports(app, |ports| start_dictation(binding_id, ports))
}

/// DanyWhere: [`start`] secretly, for a hold shortcut's tap-through press
/// (`dictation_start::start_secretly`): only the microphone runs, and not
/// even that for a Bluetooth microphone that isn't on anyway.
pub(crate) fn start_secret(app: &AppHandle, binding_id: &str) -> SecretStart {
    danywhere_core::dictation_flow::instruction::discard_pending(
        super::dictation_state(app).instruction(),
    );
    let always_on = crate::settings_store::get_settings(app).always_on_microphone;
    let open = secret_start_opens_microphone(
        always_on,
        !always_on
            && app
                .state::<Arc<AudioRecordingManager>>()
                .wanted_microphone_is_bluetooth(),
    );
    with_ports(app, |ports| start_secretly(binding_id, ports, open))
}

/// DanyWhere: the secret start of `binding_id` is a hold: everything else a
/// start does (`dictation_start::reveal_dictation`).
pub(crate) fn reveal(app: &AppHandle, binding_id: &str, secret: SecretStart) -> StartOutcome {
    with_ports(app, |ports| reveal_dictation(binding_id, secret, ports))
}

/// DanyWhere: the secret start's key was tapped: its profile ends
/// (`dictation_start::discard_secret_start`); the caller drops the
/// recording.
pub(crate) fn discard_secret(app: &AppHandle, secret: SecretStart) {
    with_ports(app, |ports| discard_secret_start(secret, ports));
}

/// The ports of a dictation's start in the app, for `run`.
fn with_ports<R>(app: &AppHandle, run: impl FnOnce(&StartPorts) -> R) -> R {
    let rm = Arc::clone(app.state::<Arc<AudioRecordingManager>>().inner());
    let tm = Arc::clone(app.state::<Arc<TranscriptionManager>>().inner());
    let ports = AppStart {
        app: app.clone(),
        tm: Arc::clone(&tm),
    };
    let report = AppReport {
        app: app.clone(),
        tm,
        rm: Arc::clone(&rm),
    };
    run(&StartPorts {
        profile: &ports,
        model: &ports,
        microphone: rm,
        report: Arc::new(report),
        session: &ports,
    })
}

/// The dictation's profile, the speech model and the session in the app.
struct AppStart {
    app: AppHandle,
    tm: Arc<TranscriptionManager>,
}

impl StartProfile for AppStart {
    /// The profile of the application in front, chosen from the stored
    /// settings, and kept as the dictation's until it ends.
    fn begin(&self) -> ProfileStart {
        let stored = crate::settings_store::get_settings(&self.app);
        let frontmost = danywhere_core::app_profiles::frontmost_if_choosing(
            &stored,
            &crate::app_ports::AppSide::of(&self.app),
        );
        let choice = danywhere_core::app_profiles::choose_at_start(&stored, frontmost.as_deref());
        self.app.state::<CurrentDictation>().set(choice.own.clone());
        ProfileStart::new(&stored, choice)
    }

    fn end(&self) {
        self.app.state::<CurrentDictation>().end();
    }
}

impl StartModel for AppStart {
    /// DanyWhere: a Sharplight server's link asks first where its
    /// last ask is old, and sets an old failure aside until it has the
    /// answer, before the load and the checks read it; the dictation finds
    /// what the server offers now and a connection open for its pieces and
    /// its post-processing (284 a). Nothing while no Sharplight server is in
    /// use. And nothing of this dictation's audio has gone to a server yet,
    /// as the overlay's sign is told (`danywhere_core::server_sign`).
    fn before_checks(&self) {
        self.tm.dictation_begins();
        crate::chosen_server::about_to_use(&self.app);
    }

    fn initiate_load(&self, model: &str) -> bool {
        self.tm.initiate_model_load(model, true)
    }

    /// DanyWhere: a model the server alone holds counts only while the
    /// server takes it, which the start asks (`through_server`).
    fn loaded(&self) -> Option<String> {
        self.tm.loaded_for_start()
    }

    /// DanyWhere: on a computer that runs no speech models its files count
    /// for nothing (`danywhere_core::speech_here`).
    fn files(&self, model: &str) -> Result<(), String> {
        if !self.tm.speech_runs_here() {
            return Err("this computer runs no speech models".to_string());
        }
        self.app
            .state::<Arc<ModelManager>>()
            .get_model_path(model)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn through_server(
        &self,
        model: &str,
    ) -> Option<Result<(), danywhere_core::server_dictation::ServerNeeded>> {
        crate::chosen_server::without_files(&self.app, &self.tm, model)
    }

    fn streams(&self, model: &str) -> bool {
        self.app
            .state::<Arc<ModelManager>>()
            .get_model_info(model)
            .is_some_and(|m| m.supports_streaming)
    }

    fn previews_beside_model(&self, settings: &AppSettings) -> bool {
        self.tm.previews_beside_model(settings)
    }

    fn preview_hint(&self, settings: &AppSettings) -> Option<PreviewHint> {
        self.tm.preview_hint(settings)
    }

    fn start_stream(&self, settings: &AppSettings) {
        self.tm.start_stream(settings.clone());
    }

    fn cancel_stream(&self) {
        self.tm.cancel_stream();
    }
}

impl StartSession for AppStart {
    /// DanyWhere: and the dictation under way is this session's from now
    /// on, as the overlay's sign asks about it (`danywhere_core::server_sign`).
    fn begin(&self) {
        let session = crate::actions::begin_recording_session(&self.app);
        self.tm.dictation_named(session);
    }

    fn prime_title_query(&self, settings: &AppSettings) {
        danywhere_platform::window_capture::prime_title_query(settings);
    }

    fn warm_up(&self, settings: &AppSettings, post_process: bool) {
        // DanyWhere: a server that post-processes the dictation reads ahead
        // instead, or has nothing read ahead (`model_warmup::start_through`).
        let server = crate::chosen_server::PostProcessServer::of(&self.app, settings);
        crate::model_warmup::start_through(
            server
                .as_ref()
                .map(crate::chosen_server::PostProcessServer::port),
            settings,
            post_process,
        );
    }

    fn input_method(&self) -> Arc<dyn InputMethod> {
        danywhere_platform::input_method::current()
    }

    fn keep_input_source(&self, hold: danywhere_core::delivery::InputSourceHold) {
        super::dictation_state(&self.app)
            .recording_hold()
            .keep(hold);
    }
}

/// Tray, overlay, sounds, the system's sound and notices in the app.
struct AppReport {
    app: AppHandle,
    tm: Arc<TranscriptionManager>,
    rm: Arc<AudioRecordingManager>,
}

impl StartReport for AppReport {
    fn profile(
        &self,
        settings: &AppSettings,
        shown: Option<OverlayProfile>,
        run: danywhere_core::server_sign::SignRun<'_>,
    ) {
        crate::overlay::set_dictation_profile(&self.app, settings, shown, Some(run));
    }

    fn context_bubble(&self, sends: bool) {
        danywhere_core::send_context::begin_dictation(&AppSide::of(&self.app), sends);
    }

    fn collected_context(&self, goes: danywhere_core::collected_pill::Goes) {
        // The recording session began before (`StartSession::begin`).
        let state = super::dictation_state(&self.app);
        let collection = self
            .app
            .try_state::<Arc<danywhere_core::context_collection::ContextCollection>>();
        state.collected_pill().begin(
            &AppSide::of(&self.app),
            state.sessions().current(),
            match &collection {
                Some(collection) => collection.inner().as_ref(),
                None => &danywhere_core::context_collection::NoCollection,
            },
            goes,
        );
    }

    fn preview_hint(&self, settings: &AppSettings, hint: Option<PreviewHint>) {
        super::preview_hint::begin(&self.app, &self.tm, settings, hint);
    }

    fn overlay(&self, overlay: StartOverlay) {
        match overlay {
            StartOverlay::Streaming => crate::overlay::show_streaming_overlay(&self.app),
            StartOverlay::Recording => crate::overlay::show_recording_overlay(&self.app),
            // DanyWhere: switched off, it shows only while no key ends the
            // recording (`offered_recording`); else `show_overlay_state`
            // does nothing.
            StartOverlay::Hidden => crate::overlay::show_recording_overlay(&self.app),
        }
    }

    fn ready(&self) {
        crate::overlay::emit_recording_ready(&self.app);
    }

    fn start_sound(&self, settings: &AppSettings) -> bool {
        // The helper returns immediately when feedback is disabled.
        play_feedback_sound_blocking(
            &self.app.state::<danywhere_core::app_paths::AppPaths>(),
            settings,
            SoundType::Start,
        )
    }

    fn mute(&self) {
        self.rm.mute_for_recording();
    }

    fn unmute(&self) {
        self.rm.remove_mute();
    }

    fn lift_mute(&self) {
        self.rm.lift_mute();
    }

    fn put_mute_back(&self) {
        self.rm.put_mute_back();
    }

    fn notice(&self, notice: StartNotice) {
        match notice {
            // Not over the overlay of a dictation still in progress.
            StartNotice::NoModelSelected => self.tm.raise_no_model_selected(),
            StartNotice::ModelLoadFailed { model, error } => {
                let error = if self.tm.speech_runs_here() {
                    anyhow::anyhow!(error)
                } else {
                    anyhow::Error::new(SpeechFailed::new(SpeechFailure::NotThisComputer, error))
                };
                self.tm.raise_model_load_failed(&model, &error);
            }
            StartNotice::RecordingFailed {
                code,
                detail,
                origin,
            } => notices::raise(
                &AppSide::of(&self.app),
                Notice::new(code, NoticeSource::Dictation)
                    .with_detail(detail)
                    .with_origin(origin),
            ),
            // DanyWhere: over the overlay of the recording that starts, so
            // it is seen at once (`dictation_start`).
            StartNotice::ServerNeededForDictation { reason, .. } => notices::raise(
                &AppSide::of(&self.app),
                Notice::new(
                    NoticeCode::ServerNeededForDictation,
                    NoticeSource::Dictation,
                )
                .with_detail(reason.detail(self.tm.speech_runs_here())),
            ),
        }
    }
}

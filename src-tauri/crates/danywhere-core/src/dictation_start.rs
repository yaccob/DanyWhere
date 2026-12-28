//! DanyWhere: the start of a dictation, from a start shortcut's press to a
//! running recording (test redesign, strand B4). [`check_model`] and
//! [`plan_start`] decide without the app; [`start_dictation`] acts on their
//! answers through small ports ([`StartPorts`]), so a test runs the whole
//! start with the real `AudioRecordingManager` over a fake microphone and
//! records what the user would see and hear (`dictation_tests::start`).
//! The app's ports are in the app module `app_ports::dictation_start`.

use std::fmt;
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::Instant;

use log::debug;

use crate::app_profiles::{OverlayProfile, StartChoice};
use crate::decode_policy::{live_decode, LiveDecode, VadPolicy};
use crate::delivery::InputSourceHold;
use crate::dictation_flow::after_start_sound::StartSound;
use crate::insertion::InputMethod;
use crate::notices::NoticeCode;
use crate::preview_hint::PreviewHint;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, OverlayStyle};
use crate::workflow::stored::check_names::End;

/// One recording session's first-sample notification. Waiting on this never
/// blocks the shortcut coordinator: callers hand it to a dedicated worker.
pub struct RecordingReadiness {
    receiver: mpsc::Receiver<()>,
    generation: u64,
}

impl RecordingReadiness {
    /// The notification the recording `generation` sends on `receiver` with
    /// its first samples.
    pub fn new(receiver: mpsc::Receiver<()>, generation: u64) -> Self {
        Self {
            receiver,
            generation,
        }
    }

    pub fn wait(self) -> bool {
        self.receiver.recv().is_ok()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }
}

/// Why the microphone didn't start, as the start's notice says it: `code`
/// from the recorder's error (`managers::audio::recording_notice_code`),
/// `detail` the error with its causes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicrophoneFailure {
    pub code: NoticeCode,
    pub detail: String,
    /// DanyWhere: the device or DanyWhere's own recorder, which sorts a
    /// `RecordingFailed` (`notices::NoticeCode::cause`).
    pub origin: Option<crate::notices::NoticeOrigin>,
}

impl fmt::Display for MicrophoneFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.detail)
    }
}

/// A notice the start of a dictation raises.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartNotice {
    /// The dictation's profile has no model selected.
    NoModelSelected,
    /// The selected model's files can't be found, and no load reports it.
    ModelLoadFailed { model: String, error: String },
    /// The microphone didn't start (`recording_notice_code`); `detail` is
    /// the error with its causes, `origin` the device or our recorder.
    RecordingFailed {
        code: NoticeCode,
        detail: String,
        origin: Option<crate::notices::NoticeOrigin>,
    },
    /// DanyWhere: the model has no files on this computer, and the server
    /// in use can't take the dictation now, for `reason`
    /// (`server_dictation`). The dictation records all the same, for
    /// "Transcribe Again".
    ServerNeededForDictation {
        model: String,
        reason: crate::server_dictation::ServerNeeded,
    },
}

/// What the state of the speech model says about recording now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelCheck {
    /// The model is loaded, or its files are there to load while recording,
    /// or the server in use takes it (`server_dictation`).
    Record,
    /// DanyWhere: it records, though nothing can transcribe it now: the
    /// model has no files here and the server can't take it. The notice
    /// says why as the recording starts; the recording waits in History.
    RecordWithNotice(StartNotice),
    /// Nothing could transcribe the recording, so the microphone stays
    /// closed; with the notice to raise, if any.
    Refuse(Option<StartNotice>),
}

/// Whether a dictation with model `selected` may open the microphone.
/// `loaded`: the model loaded now, if any. `load_started`: the start began
/// loading it, and that load reports its own failure. `files` looks for the
/// model's files (`ModelManager::get_model_path`, which tidies up as it
/// looks), only when the model isn't loaded. DanyWhere: `server` says, only
/// when there are no files, whether the server in use takes the model
/// (`server_dictation::without_files`; `None` for a model no server knows).
pub fn check_model(
    selected: &str,
    loaded: Option<&str>,
    load_started: bool,
    files: impl FnOnce() -> Result<(), String>,
    server: impl FnOnce() -> Option<Result<(), crate::server_dictation::ServerNeeded>>,
) -> ModelCheck {
    // Also when another model than this dictation's is loaded.
    if loaded == Some(selected) {
        return ModelCheck::Record;
    }
    if selected.is_empty() {
        // DanyWhere: on the server's way the server says why it writes
        // nothing yet, and the recording waits in History (227).
        if let Some(Err(reason)) = server() {
            log::warn!(
                "No model is selected, and the server in use writes nothing now ({}); recording for History",
                reason.id()
            );
            return ModelCheck::RecordWithNotice(StartNotice::ServerNeededForDictation {
                model: String::new(),
                reason,
            });
        }
        log::warn!("Not starting recording: no model is selected");
        return ModelCheck::Refuse(Some(StartNotice::NoModelSelected));
    }
    let error = match files() {
        Ok(()) => return ModelCheck::Record,
        Err(error) => error,
    };
    let named = crate::model_choice::for_log(selected);
    // DanyWhere: no files here; the server in use may hold the model alone
    // (`server_dictation`).
    match server() {
        Some(Ok(())) => {
            log::info!("The model '{named}' has no files here ({error}); the server in use takes the dictation");
            ModelCheck::Record
        }
        Some(Err(reason)) => {
            log::warn!(
                "The model '{named}' has no files here ({error}) and the server can't take it ({}); \
                 recording for History",
                reason.id()
            );
            ModelCheck::RecordWithNotice(StartNotice::ServerNeededForDictation {
                model: selected.to_string(),
                reason,
            })
        }
        None => {
            log::warn!("Not starting recording: no model can transcribe it ({error})");
            // A load the start began reports its own failure.
            ModelCheck::Refuse((!load_started).then(|| StartNotice::ModelLoadFailed {
                model: selected.to_string(),
                error,
            }))
        }
    }
}

/// The overlay a recording starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartOverlay {
    /// The live overlay, for a model that streams.
    Streaming,
    /// The compact recording pill.
    Recording,
    /// None ("Overlay: None").
    Hidden,
}

/// How a recording starts, decided before the microphone opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartPlan {
    pub vad_policy: VadPolicy,
    /// A worker decodes the recording while it runs
    /// (`TranscriptionManager::start_stream`).
    pub live_decode: bool,
    pub overlay: StartOverlay,
    /// The recording is expected to post-process (its profile always does,
    /// or it was started with a hold shortcut that has the box
    /// "Post-process"; no instruction key was pressed yet), so a local
    /// post-processing model warms up (`model_warmup`).
    pub post_process: bool,
    /// That end also sends context: the pill shows the speech bubble
    /// (`send_context`).
    pub sends_context: bool,
    /// DanyWhere: that end also sends the collected context: the pill's
    /// paperclip is plain, not crossed out (`collected_pill`).
    pub sends_collected: bool,
    /// DanyWhere: that end's text rule takes the text pieces along
    /// (`workflow::PieceRule::along`): the pill's page is plain, not
    /// crossed out.
    pub text_goes: bool,
}

impl StartPlan {
    /// What the pill shows of the pieces from the start on.
    pub fn goes(&self) -> crate::collected_pill::Goes {
        crate::collected_pill::Goes {
            text: self.text_goes,
            context: self.sends_collected,
        }
    }

    /// The plan of a dictation whose words the preview's model shows
    /// beside its own ([`StartModel::previews_beside_model`],
    /// `live_preview`).
    /// The worker runs to feed the preview, even when the model has
    /// nothing to decode while the recording runs, and the overlay is the
    /// live one (the engine previews only dictations that have it). The
    /// voice detection stays the model's, whose text is inserted.
    pub fn with_preview_beside_model(self) -> Self {
        Self {
            live_decode: true,
            overlay: StartOverlay::Streaming,
            ..self
        }
    }
}

/// How a dictation started with `binding_id` records: `settings` are the
/// dictation's ([`ProfileStart::settings`]), `values` its profile's
/// values (its own, or the one in use), and `model_streams` whether its
/// model says it streams (unknown counts as not, until the model registry
/// knows better).
pub fn plan_start(
    settings: &AppSettings,
    values: &ProfileValues,
    binding_id: &str,
    model_streams: bool,
) -> StartPlan {
    let vad_policy = if !settings.vad_enabled {
        VadPolicy::Disabled
    } else if model_streams {
        VadPolicy::Streaming
    } else {
        VadPolicy::Offline
    };
    let live_decode = live_decode(model_streams, settings.long_form_chunking) != LiveDecode::None;
    // Sizing the overlay follows the same advertised capability. A model that
    // doesn't stream (or whose capability is not known yet) gets the compact
    // pill instead of an oversized transparent live window.
    let overlay = match settings.overlay_style {
        OverlayStyle::Live if model_streams => StartOverlay::Streaming,
        OverlayStyle::Live | OverlayStyle::Minimal => StartOverlay::Recording,
        OverlayStyle::None => StartOverlay::Hidden,
    };
    // The end the recording is expected to take (`end_keys::expected_end`).
    let expected_end = crate::end_keys::expected_end(values, binding_id);
    // A hold shortcut ends with its own values when released, so its box
    // "Post-process" counts from its press on; a start shortcut leaves it to
    // the end the recording will take (user, 2026-12-06).
    let end_box =
        crate::start_keys::hold_id_of(binding_id).is_some() && expected_end.post_processes;
    let post_process = crate::dictation_snapshot::wants_post_processing(values, false, end_box);
    // Whether earlier dictations and the collected context go along: as
    // the expected end's steps say (`workflow::step_values`), else the
    // workflow's defaults.
    let taken = crate::end_steps::ExitSteps::of_end(&expected_end, values.post_process_mode)
        .values_in(
            values,
            &crate::workflow::stored::defaults_for(settings, values),
        );
    StartPlan {
        vad_policy,
        live_decode,
        overlay,
        post_process,
        sends_context: post_process && taken.earlier_dictations,
        sends_collected: post_process && taken.collected_context,
        text_goes: taken.pieces.text.along,
    }
}

/// DanyWhere: what a recording expects once it counts as tapped by a key
/// (`transcription_coordinator::EffectRunner::tapped`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TappedPlan {
    /// Its text is expected to be post-processed: the overlay's ➤.
    pub post_process: bool,
    /// Earlier dictations go along: the speech bubble.
    pub sends_context: bool,
    /// The collected pieces go along: the paperclip, plain.
    pub sends_collected: bool,
    /// The text pieces go along: the page, plain.
    pub text_goes: bool,
}

impl TappedPlan {
    /// What the pill shows of the pieces from now on.
    pub fn goes(&self) -> crate::collected_pill::Goes {
        crate::collected_pill::Goes {
            text: self.text_goes,
            context: self.sends_collected,
        }
    }

    /// The same where the text goes to no language model.
    pub fn to_nobody(self) -> Self {
        Self {
            post_process: false,
            sends_context: false,
            sends_collected: false,
            ..self
        }
    }
}

/// What a recording started with `binding_id` expects once it counts as
/// tapped (`settings` and `values` as for [`plan_start`]).
///
/// At its press a start shortcut leaves the box "Post-process" to the end
/// the recording will take ([`plan_start`]); once it counts as tapped, that
/// end is the one on its combination ([`crate::end_keys::expected_end`]),
/// as in a new installation, whose end there post-processes. Decided as
/// the end decides it (`dictation_snapshot::build`), a new installation's
/// end that goes in as dictated without a setup included
/// (`not_set_up_notice::stays_quiet`).
pub fn plan_tapped(settings: &AppSettings, values: &ProfileValues, binding_id: &str) -> TappedPlan {
    let end = crate::end_keys::expected_end(values, binding_id);
    let post_process =
        crate::dictation_snapshot::wants_post_processing(values, false, end.post_processes)
            && !crate::not_set_up_notice::stays_quiet(settings, false, &end.id);
    let taken = crate::end_steps::ExitSteps::of_end(&end, values.post_process_mode).values_in(
        values,
        &crate::workflow::stored::defaults_for(settings, values),
    );
    TappedPlan {
        post_process,
        sends_context: post_process && taken.earlier_dictations,
        sends_collected: post_process && taken.collected_context,
        text_goes: taken.pieces.text.along,
    }
}

/// DanyWhere: `plan`, with a preview beside the model when the preview's
/// model shows the words of a dictation with `settings` (`live_preview`).
fn with_preview(plan: StartPlan, model: &dyn StartModel, settings: &AppSettings) -> StartPlan {
    if model.previews_beside_model(settings) {
        plan.with_preview_beside_model()
    } else {
        plan
    }
}

// ---------------------------------------------------------------- ports

/// The profile a dictation starts with ([`StartProfile::begin`]): what
/// everything its start does runs with.
#[derive(Debug, Clone)]
pub struct ProfileStart {
    /// The stored settings with the values of the dictation's profile over
    /// them. Never store these.
    pub settings: AppSettings,
    /// The values of the dictation's profile: its own, or the one in use.
    pub values: ProfileValues,
    /// The values of its own profile, when it isn't the one in use: the
    /// recording takes its microphone and its switch for muting from them
    /// (`AudioRecordingManager::try_start_recording`).
    pub own_values: Option<ProfileValues>,
    /// What its pills show of it (from two profiles on).
    pub shown: Option<OverlayProfile>,
}

impl ProfileStart {
    /// The start of a dictation with the `stored` settings and the profile
    /// its start chose (`app_profiles::choose_at_start`), with the steps
    /// of a start (`end_steps::ExitSteps::of_start`).
    pub fn new(stored: &AppSettings, choice: StartChoice) -> Self {
        Self::with_steps(stored, choice, &crate::end_steps::ExitSteps::of_start())
    }

    /// [`ProfileStart::new`] with the steps `start` of the exit that starts
    /// the recording: what they run with is the profile's values with a
    /// step's own laid over them (`workflow::step_values`), the
    /// microphone and the switch for muting included.
    pub fn with_steps(
        stored: &AppSettings,
        choice: StartChoice,
        start: &crate::end_steps::ExitSteps,
    ) -> Self {
        let own_values = choice.own.map(|profile| profile.values);
        let layer = own_values
            .clone()
            .unwrap_or_else(|| ProfileValues::from_settings(stored));
        // A start takes nothing along, so no default of the workflow counts.
        let taken = start.values_in(&layer, &crate::workflow::Defaults::factory());
        if taken.own {
            return Self {
                settings: crate::app_profiles::with_values(stored, Some(&taken.values)),
                own_values: Some(taken.values.clone()),
                values: taken.values,
                shown: choice.shown,
            };
        }
        Self {
            settings: crate::app_profiles::with_values(stored, own_values.as_ref()),
            values: layer,
            own_values,
            shown: choice.shown,
        }
    }
}

/// The dictation's profile (`app_profiles`).
pub trait StartProfile {
    /// Chooses the dictation's profile from the application in front and
    /// keeps it for the dictation's other steps (`app_profiles::CurrentDictation`).
    fn begin(&self) -> ProfileStart;
    /// Ends the dictation's own profile: the active one applies again.
    fn end(&self);
}

/// The speech model (`TranscriptionManager`, `ModelManager`).
pub trait StartModel {
    /// DanyWhere: a dictation starts and is about to read what the server
    /// in use offers; before the load and the checks, so that a failure the
    /// link found long ago doesn't decide this dictation
    /// (`sharplight_client::SharplightClient::before_use`); and before its
    /// live preview begins, so that what the transcription notes of a
    /// dictation (audio that went to a server, `server_sign`) starts
    /// afresh. Nothing by default.
    fn before_checks(&self) {}
    /// Starts loading `model`, the dictation's, unless it is loaded or
    /// loading already; whether it did (that load then reports its own
    /// failure).
    fn initiate_load(&self, model: &str) -> bool;
    /// The model loaded now, if any.
    fn loaded(&self) -> Option<String>;
    /// Looks for `model`'s files.
    fn files(&self, model: &str) -> Result<(), String>;
    /// DanyWhere: whether the server in use takes a dictation with `model`,
    /// whose files aren't on this computer, and why not
    /// (`server_dictation::without_files`); `None` for a model no server
    /// knows.
    fn through_server(
        &self,
        model: &str,
    ) -> Option<Result<(), crate::server_dictation::ServerNeeded>>;
    /// Whether `model` says it streams; unknown counts as not.
    fn streams(&self, model: &str) -> bool;
    /// Whether the preview's model shows this dictation's words beside its
    /// model (`live_preview`); `settings` are the dictation's. `false`
    /// whenever it can't run now: the dictation is then planned as without
    /// its setting. No preview unless the app has one.
    fn previews_beside_model(&self, _settings: &AppSettings) -> bool {
        false
    }
    /// DanyWhere: what the overlay says of a dictation with `settings` that
    /// shows no words only because the preview's model isn't downloaded
    /// (`preview_hint`). Nothing by default.
    fn preview_hint(&self, _settings: &AppSettings) -> Option<PreviewHint> {
        None
    }
    /// Starts the worker that decodes the recording while it runs, with the
    /// dictation's `settings`.
    fn start_stream(&self, settings: &AppSettings);
    fn cancel_stream(&self);
}

/// The microphone (`AudioRecordingManager`).
pub trait Microphone: Send + Sync {
    /// Loads the VAD in the background, so the recording needn't wait.
    fn preload_vad_in_background(&self);
    /// Starts recording for `binding_id`, with the values of the dictation's
    /// own profile, if any (`own_values`); the readiness comes with its
    /// first audio; why not, as the notice says it, when it didn't start.
    fn try_start(
        &self,
        binding_id: &str,
        vad_policy: VadPolicy,
        own_values: Option<ProfileValues>,
    ) -> Result<RecordingReadiness, MicrophoneFailure>;
    /// Whether the recording that got readiness `generation` still runs.
    fn readiness_current(&self, generation: u64) -> bool;
    /// Whether a recording runs now (a cancel on another thread may have
    /// stopped the one this start began).
    fn is_recording(&self) -> bool;
    /// DanyWhere: raises the input level of the microphone the recording
    /// that got readiness `generation` records from, without delaying it;
    /// its end puts the level back. Asked only when the dictation's
    /// settings raise it (`raise_microphone_level`), once its recording
    /// runs.
    fn raise_input_level(&self, generation: u64);
    /// DanyWhere: notes how the start sound of the recording that got
    /// readiness `generation` stands, for the cut of an instruction
    /// (`dictation_flow::after_start_sound`); nothing once another began.
    fn note_start_sound(&self, _generation: u64, _sound: StartSound) {}
}

/// What the user sees and hears of a dictation that starts: overlay,
/// sounds, the system's sound and notices. The tray follows the
/// coordinator's phase.
pub trait StartReport: Send + Sync {
    /// The dictation's profile on its pills (from two profiles on); the
    /// pills take their look from the dictation's `settings`. `run`: the
    /// run of audio the overlay's sign of a server asks about
    /// (`server_sign::told`), the dictation's, transcribed with the same
    /// `settings` its model loads with.
    fn profile(
        &self,
        settings: &AppSettings,
        shown: Option<OverlayProfile>,
        run: crate::server_sign::SignRun<'_>,
    );
    /// The speech bubble while the expected end sends context.
    fn context_bubble(&self, sends: bool);
    /// DanyWhere: the collected context's paperclip in the pill of the
    /// recording that starts, and its page of the text pieces, each plain
    /// while the expected end sends them (`goes`), crossed out otherwise
    /// (`collected_pill`).
    fn collected_context(&self, goes: crate::collected_pill::Goes);
    /// DanyWhere: why the recording that starts shows no words, if the
    /// overlay is to say so, or nothing; `settings` are the dictation's.
    /// Before [`overlay`](Self::overlay), which then has the room at once.
    /// Nothing again where the recording then doesn't begin.
    fn preview_hint(&self, _settings: &AppSettings, _hint: Option<PreviewHint>) {}
    fn overlay(&self, overlay: StartOverlay);
    /// The microphone delivers: the overlay stops arming.
    fn ready(&self);
    /// The start sound, as the dictation's `settings` say; returns once it
    /// has played. `true`: it played whole (`false`: sounds off, no file, a
    /// device that failed or stopped taking it).
    fn start_sound(&self, settings: &AppSettings) -> bool;
    /// Mutes the system's sound for the recording that starts, before its
    /// microphone opens; asked only when the dictation's settings mute
    /// while recording.
    fn mute(&self);
    /// DanyWhere: takes back the mute of a start that doesn't go on
    /// recording (`mute`); nothing when nothing was muted.
    fn unmute(&self);
    /// DanyWhere: lifts the start's mute for the start sound, which the
    /// user hears although the output is muted (user, 2026-12-11, question
    /// 266); [`put_mute_back`](Self::put_mute_back) after it.
    fn lift_mute(&self);
    /// DanyWhere: mutes again after [`lift_mute`](Self::lift_mute), unless
    /// the recording ended meanwhile.
    fn put_mute_back(&self);
    fn notice(&self, notice: StartNotice);
}

/// The rest of the app around a recording that starts.
pub trait StartSession {
    /// A new recording session begins (`actions::current_recording_session`).
    fn begin(&self);
    /// Asks the app in front for its window title ahead, so its answer
    /// comes in time when the recording ends (`window_capture`), unless the
    /// dictation's `settings` exclude it.
    fn prime_title_query(&self, settings: &AppSettings);
    /// Warms up a local post-processing model, if the dictation needs one.
    fn warm_up(&self, settings: &AppSettings, post_process: bool);
    /// DanyWhere's input method (`input_method::current`), whose source the
    /// recording selects when its text is to go through it.
    fn input_method(&self) -> Arc<dyn InputMethod>;
    /// Keeps the recording's hold on that source until its stop hands it to
    /// the dictation or a cancel drops it (`delivery::RecordingHold::keep`).
    fn keep_input_source(&self, hold: InputSourceHold);
}

/// Everything the start of a dictation acts on. The microphone and the
/// report go on to the thread that waits for the microphone.
pub struct StartPorts<'a> {
    pub profile: &'a dyn StartProfile,
    pub model: &'a dyn StartModel,
    pub microphone: Arc<dyn Microphone>,
    pub report: Arc<dyn StartReport>,
    pub session: &'a dyn StartSession,
}

/// How the start of a dictation ended.
#[derive(Debug)]
pub enum StartOutcome {
    /// No model could transcribe it: the microphone stayed closed.
    NoModel,
    /// The microphone didn't start; the start was taken back.
    RecordingFailed,
    /// It records. The thread waits for the microphone's first audio and
    /// then gives the cues (ready, start sound); tests wait for it,
    /// the app lets it run.
    Recording(#[cfg_attr(not(test), allow(dead_code))] JoinHandle<()>),
}

/// Starts a dictation with start shortcut `binding_id` (Handy's
/// `TranscribeAction::start`).
pub fn start_dictation(binding_id: &str, ports: &StartPorts) -> StartOutcome {
    let start_time = Instant::now();
    debug!("TranscribeAction::start called for binding: {}", binding_id);

    // DanyWhere: the profile of the app in front, when it has one of its
    // own (`app_profiles`); its values apply until the dictation ends, and
    // everything below runs with them. What the overlay shows of the
    // dictation's profile comes with them.
    let profile = ports.profile.begin();
    let settings = &profile.settings;

    // Load the ASR model and the VAD in parallel. An empty selection has
    // nothing to load; the check below says so.
    let kickoff_started = Instant::now();
    let selected_model = settings.selected_model.clone();
    // DanyWhere: the link to the server hears of the dictation before the
    // load and the checks read it, so a failure it found long ago decides
    // nothing (`StartModel::before_checks`).
    ports.model.before_checks();
    let load_started = !selected_model.is_empty() && ports.model.initiate_load(&selected_model);
    ports.microphone.preload_vad_in_background();
    let kickoff_elapsed = kickoff_started.elapsed();

    // Don't open the mic if nothing can transcribe the recording.
    // DanyWhere: unless it only can't now, for want of the server; then it
    // records for later, and says so once the overlay shows.
    let said_at_start = match check_model(
        &selected_model,
        ports.model.loaded().as_deref(),
        load_started,
        || ports.model.files(&selected_model),
        || ports.model.through_server(&selected_model),
    ) {
        ModelCheck::Record => None,
        ModelCheck::RecordWithNotice(notice) => Some(notice),
        ModelCheck::Refuse(notice) => {
            ports.profile.end();
            if let Some(notice) = notice {
                ports.report.notice(notice);
            }
            return StartOutcome::NoModel;
        }
    };

    let muted = mute_before_the_microphone(settings, &*ports.report);

    // DanyWhere: the dictation's window is captured when its recording ends
    // (`stop_transcription`), as its profile is chosen then.
    ports.session.begin();
    // DanyWhere: the tray shows the recording since the coordinator
    // published `DictationPhase::Starting`, before this start ran.

    // DanyWhere: with the values of the dictation's own profile, if any.
    let plan_started = Instant::now();
    let plan = with_preview(
        plan_start(
            settings,
            &profile.values,
            binding_id,
            ports.model.streams(&settings.selected_model),
        ),
        ports.model,
        settings,
    );
    if plan.live_decode {
        ports.model.start_stream(settings);
    }
    let plan_elapsed = plan_started.elapsed();

    // DanyWhere: from two profiles on, the overlay names the dictation's
    // profile with the glyph of choosing it by application, and shows a
    // speech bubble while the end it is expected to take sends context.
    let overlay_started = Instant::now();
    ports.report.profile(
        settings,
        profile.shown.clone(),
        crate::server_sign::SignRun::dictation(settings, Some(plan.post_process)),
    );
    ports.report.context_bubble(plan.sends_context);
    ports.report.collected_context(plan.goes());
    tell_preview_hint(&plan, settings, ports);
    ports.report.overlay(plan.overlay);
    // DanyWhere: after the overlay, which it takes the place of; nothing of
    // the start shows on the overlay after it (the cues only arm it).
    if let Some(notice) = said_at_start {
        ports.report.notice(notice);
    }
    // Everything above runs before capture can begin, so each span here is
    // added keypress->capture latency.
    debug!(
        "start-path pre-recording steps: model_kickoff={:?} settings+stream_plan={:?} overlay={:?}",
        kickoff_elapsed,
        plan_elapsed,
        overlay_started.elapsed()
    );
    debug!(
        "Microphone mode - always_on: {}",
        settings.always_on_microphone
    );

    let recording_start_time = Instant::now();
    let outcome =
        match ports
            .microphone
            .try_start(binding_id, plan.vad_policy, profile.own_values.clone())
        {
            Ok(readiness) => {
                debug!(
                    "Recording request accepted in {:?}; waiting for first microphone samples",
                    recording_start_time.elapsed()
                );
                raise_input_level(settings, &readiness, &*ports.microphone);
                sign_by_the_end(&profile, binding_id, plan.post_process, &*ports.report);
                // DanyWhere: an app that answers its first Apple event slowly is
                // asked now, so the window title comes in time when the recording
                // ends (`window_capture`, macOS without Accessibility).
                ports.session.prime_title_query(settings);
                let cues = give_cues_when_ready(
                    readiness,
                    Arc::clone(&ports.microphone),
                    Arc::clone(&ports.report),
                    settings.clone(),
                    muted,
                );
                // DanyWhere: the cancel shortcut and the end shortcuts are
                // registered once the coordinator publishes the recording
                // (`transcription_coordinator::PhaseChange`).
                // DanyWhere: a post-processing model on this computer starts
                // loading now, so its cold start falls into the speaking time.
                ports.session.warm_up(settings, plan.post_process);
                // DanyWhere: DanyWhere's input source while the recording runs,
                // when its text is to go through the input method (user,
                // 2026-11-23). The recording keeps its hold: its stop hands it
                // to the dictation, which ends it once the text is in; a cancel
                // drops it (the coordinator).
                if let Some(hold) =
                    crate::delivery::begin_input_source(settings, &ports.session.input_method())
                {
                    ports.session.keep_input_source(hold);
                }
                // DanyWhere: a recorder that stopped while the microphone
                // opened records nothing: the app tells the coordinator so
                // (`coordinator_effects::start`), which then registers no
                // keys, and the cues' thread ends without cues. A cancel
                // can't come in between any more: it runs on the
                // coordinator's thread, after this start.
                if !ports.microphone.is_recording() {
                    debug!("The recording stopped while it started");
                    ports.report.preview_hint(settings, None);
                    if muted {
                        ports.report.unmute();
                    }
                }
                StartOutcome::Recording(cues)
            }
            Err(failure) => {
                // Starting failed (for example due to blocked microphone
                // permissions). Revert UI state so we don't stay stuck in the
                // recording overlay.
                debug!("Failed to start recording: {}", failure);
                if muted {
                    ports.report.unmute();
                }
                ports.model.cancel_stream();
                ports.profile.end();
                ports.report.notice(StartNotice::RecordingFailed {
                    code: failure.code,
                    detail: failure.detail,
                    origin: failure.origin,
                });
                ports.report.preview_hint(settings, None);
                StartOutcome::RecordingFailed
            }
        };
    debug!(
        "TranscribeAction::start completed in {:?}",
        start_time.elapsed()
    );
    outcome
}

/// DanyWhere: tells the overlay why the recording that starts shows no words
/// (`preview_hint`), asked only where it gets the pill without them: a Live
/// panel shows words.
fn tell_preview_hint(plan: &StartPlan, settings: &AppSettings, ports: &StartPorts) {
    let hint = match plan.overlay {
        StartOverlay::Recording => ports.model.preview_hint(settings),
        StartOverlay::Streaming | StartOverlay::Hidden => None,
    };
    ports.report.preview_hint(settings, hint);
}

/// DanyWhere: a dictation started secretly by a hold shortcut's
/// tap-through press ([`start_secretly`]): the profile is chosen and the
/// microphone may run, nothing else happened. [`reveal_dictation`] goes on
/// from it once the press is a hold, [`discard_secret_start`] drops it.
pub struct SecretStart {
    profile: ProfileStart,
    plan: StartPlan,
    /// The microphone's readiness; `Ok(None)` while it waits for the
    /// reveal; why it didn't start, reported at the reveal.
    microphone: Result<Option<RecordingReadiness>, MicrophoneFailure>,
}

/// DanyWhere: starts a dictation secretly (user, 2026-12-06, T1 (2)): only
/// the profile and, with `open_microphone`, the microphone, so that what is
/// said from the key-down on is kept. Nothing shows, sounds or loads, no
/// app is asked anything. Without `open_microphone` (a Bluetooth
/// microphone that isn't on anyway, B (a)) the microphone opens at the
/// reveal.
pub fn start_secretly(binding_id: &str, ports: &StartPorts, open_microphone: bool) -> SecretStart {
    let profile = ports.profile.begin();
    let plan = with_preview(
        plan_start(
            &profile.settings,
            &profile.values,
            binding_id,
            ports.model.streams(&profile.settings.selected_model),
        ),
        ports.model,
        &profile.settings,
    );
    let microphone = if open_microphone {
        ports
            .microphone
            .try_start(binding_id, plan.vad_policy, profile.own_values.clone())
            .map(Some)
    } else {
        Ok(None)
    };
    debug!(
        "Secret start for '{binding_id}': microphone {}",
        match &microphone {
            Ok(Some(_)) => "open",
            Ok(None) => "waits for the hold",
            Err(_) => "failed",
        }
    );
    SecretStart {
        profile,
        plan,
        microphone,
    }
}

/// DanyWhere: the secret dictation's press is a hold: everything else
/// [`start_dictation`] does happens now, in its order, and the microphone
/// opens now if it waited. A refused start leaves the microphone to the
/// caller, who drops the recording.
pub fn reveal_dictation(binding_id: &str, secret: SecretStart, ports: &StartPorts) -> StartOutcome {
    let SecretStart {
        profile,
        plan,
        microphone,
    } = secret;
    let settings = &profile.settings;

    let selected_model = settings.selected_model.clone();
    // DanyWhere: as in `start_dictation`, before the load and the checks.
    ports.model.before_checks();
    let load_started = !selected_model.is_empty() && ports.model.initiate_load(&selected_model);
    ports.microphone.preload_vad_in_background();
    let said_at_start = match check_model(
        &selected_model,
        ports.model.loaded().as_deref(),
        load_started,
        || ports.model.files(&selected_model),
        || ports.model.through_server(&selected_model),
    ) {
        ModelCheck::Record => None,
        ModelCheck::RecordWithNotice(notice) => Some(notice),
        ModelCheck::Refuse(notice) => {
            ports.profile.end();
            if let Some(notice) = notice {
                ports.report.notice(notice);
            }
            return StartOutcome::NoModel;
        }
    };

    let muted = mute_before_the_microphone(settings, &*ports.report);

    ports.session.begin();
    if plan.live_decode {
        ports.model.start_stream(settings);
    }
    ports.report.profile(
        settings,
        profile.shown.clone(),
        crate::server_sign::SignRun::dictation(settings, Some(plan.post_process)),
    );
    ports.report.context_bubble(plan.sends_context);
    ports.report.collected_context(plan.goes());
    tell_preview_hint(&plan, settings, ports);
    ports.report.overlay(plan.overlay);
    if let Some(notice) = said_at_start {
        ports.report.notice(notice);
    }

    let microphone = match microphone {
        Ok(Some(readiness)) => Ok(readiness),
        Ok(None) => {
            ports
                .microphone
                .try_start(binding_id, plan.vad_policy, profile.own_values.clone())
        }
        Err(failure) => Err(failure),
    };
    match microphone {
        Ok(readiness) => {
            raise_input_level(settings, &readiness, &*ports.microphone);
            sign_by_the_end(&profile, binding_id, plan.post_process, &*ports.report);
            ports.session.prime_title_query(settings);
            ports.session.warm_up(settings, plan.post_process);
            if let Some(hold) =
                crate::delivery::begin_input_source(settings, &ports.session.input_method())
            {
                ports.session.keep_input_source(hold);
            }
            if !ports.microphone.is_recording() {
                ports.report.preview_hint(settings, None);
            }
            // Last: the microphone may have delivered long ago, and its
            // cues follow everything else, as at a start.
            StartOutcome::Recording(give_cues_when_ready(
                readiness,
                Arc::clone(&ports.microphone),
                Arc::clone(&ports.report),
                settings.clone(),
                muted,
            ))
        }
        Err(failure) => {
            debug!("Failed to start recording at the reveal: {}", failure);
            if muted {
                ports.report.unmute();
            }
            ports.model.cancel_stream();
            ports.profile.end();
            ports.report.notice(StartNotice::RecordingFailed {
                code: failure.code,
                detail: failure.detail,
                origin: failure.origin,
            });
            // The coordinator reports no phase that would take it back.
            ports.report.preview_hint(settings, None);
            StartOutcome::RecordingFailed
        }
    }
}

/// DanyWhere: whether a tap-through press opens the microphone at once
/// (user, 2026-12-06, B (a)): not a Bluetooth microphone that isn't on
/// anyway (`always_on_microphone`), which would switch a headset into its
/// call mode at every tapped key; that one opens at the reveal.
pub fn secret_start_opens_microphone(always_on: bool, bluetooth: bool) -> bool {
    always_on || !bluetooth
}

/// DanyWhere: the secret dictation's key was tapped: its profile ends. The
/// caller drops the recording without a sound.
pub fn discard_secret_start(secret: SecretStart, ports: &StartPorts) {
    drop(secret);
    ports.profile.end();
}

/// DanyWhere: where a person changed the workflow, the overlay's signs ask
/// whether the end the recording is expected to take checks the names of
/// the word lists (`words_go::with_end_s_check`), which the layer's switch
/// doesn't say there. Only once the microphone runs: working it out reads
/// the whole workflow, which must not hold the first words up. In the
/// lists' workflow the run told at the start is right, and nothing is told.
fn sign_by_the_end(
    profile: &ProfileStart,
    binding_id: &str,
    post_process: bool,
    report: &dyn StartReport,
) {
    let settings = &profile.settings;
    let expected = crate::end_keys::expected_end(&profile.values, binding_id);
    let checks = crate::words_go::with_end_s_check(settings, End::Id(&expected.id));
    if checks.word_list_llm_check == settings.word_list_llm_check {
        return;
    }
    report.profile(
        settings,
        profile.shown.clone(),
        crate::server_sign::SignRun {
            text: &checks,
            ..crate::server_sign::SignRun::dictation(settings, Some(post_process))
        },
    );
}

/// DanyWhere: mutes the system's sound as soon as the dictation's key is
/// known and a recording follows, before the microphone opens, when the
/// dictation's `settings` mute while recording (user, 2026-12-11, question
/// 262: "Genau ab dem Moment soll der Lautsprecher stumm sein"), so nothing
/// from the speaker reaches the recording. Until then it muted only after
/// the microphone's first audio and the start sound. A hold shortcut whose
/// short press reaches the app mutes at the reveal, once its press is a
/// hold: a tapped key never mutes. Whether it muted, so a start that
/// doesn't record takes it back.
fn mute_before_the_microphone(settings: &AppSettings, report: &dyn StartReport) -> bool {
    if settings.mute_while_recording {
        report.mute();
    }
    settings.mute_while_recording
}

/// DanyWhere: raises the microphone's input level once the dictation's
/// recording runs, when the dictation's `settings` say so
/// (`raise_microphone_level`): after the microphone opened, so the raise,
/// on a thread of the recorder's own, never delays it, and only for a
/// dictation that shows itself: a hold shortcut's secret start raises at
/// the reveal, a tapped key never.
fn raise_input_level(
    settings: &AppSettings,
    readiness: &RecordingReadiness,
    microphone: &dyn Microphone,
) {
    if settings.raise_microphone_level {
        microphone.raise_input_level(readiness.generation());
    }
}

/// Waits on its own thread for the microphone's first audio, then gives the
/// cues: ready, the start sound (as the dictation's `settings` say). Each
/// only while the recording that got `readiness` still runs, so a stop
/// before it gets none. When the start `muted` the output
/// ([`mute_before_the_microphone`]), the mute is lifted for the start
/// sound and comes back after it (user, 2026-12-11, question 266: "Der
/// Startton, na, der sollte nicht stumm sein"), and only when a sound
/// plays.
fn give_cues_when_ready(
    readiness: RecordingReadiness,
    microphone: Arc<dyn Microphone>,
    report: Arc<dyn StartReport>,
    settings: AppSettings,
    muted: bool,
) -> JoinHandle<()> {
    let generation = readiness.generation();
    std::thread::spawn(move || {
        if !readiness.wait() {
            debug!("Microphone readiness wait ended without receiving samples");
            return;
        }

        // Development-only preview hook for evaluating the brief arming
        // animation on hardware that normally starts too fast to make it
        // visible.
        #[cfg(debug_assertions)]
        if let Ok(delay_ms) = crate::env_vars::env_var("DANYWHERE_DEBUG_MIC_READY_DELAY_MS")
            .unwrap_or_default()
            .parse::<u64>()
        {
            let delay_ms = delay_ms.min(10_000);
            if delay_ms > 0 {
                debug!("Delaying microphone-ready cue by {delay_ms}ms for UI preview");
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            }
        }

        if !microphone.readiness_current(generation) {
            debug!("Microphone became ready for an inactive recording");
            return;
        }

        debug!("Microphone is receiving samples; recording is ready");
        report.ready();

        // The start chime is a readiness cue, so it must follow the first
        // real input callback rather than Stream::play() or a fixed delay.
        // The helper returns immediately when feedback is disabled.
        if microphone.readiness_current(generation) {
            let heard = muted && settings.audio_feedback;
            if heard {
                report.lift_mute();
            }
            // DanyWhere: its end by the monotonic clock, taken the moment
            // the player returns, before the mute comes back
            // (`after_start_sound`).
            let asked = Instant::now();
            if settings.audio_feedback {
                microphone.note_start_sound(generation, StartSound::Playing { asked });
            }
            let played = report.start_sound(&settings);
            microphone.note_start_sound(
                generation,
                if played {
                    StartSound::Ended {
                        asked,
                        ended: Instant::now(),
                    }
                } else {
                    StartSound::NotPlayed
                },
            );
            if heard {
                report.put_mute_back();
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_dictation::ServerNeeded;
    use std::cell::Cell;
    use std::sync::Mutex;

    #[test]
    fn a_bluetooth_microphone_opens_at_the_press_only_when_it_is_on_anyway() {
        assert!(secret_start_opens_microphone(false, false));
        assert!(!secret_start_opens_microphone(false, true));
        assert!(secret_start_opens_microphone(true, true));
        assert!(secret_start_opens_microphone(true, false));
    }
    /// A new installation's settings with the two built-in ends these tests
    /// are written against (`end_keys::with_builtin_ends`): macOS has other
    /// factory ends since 2026-11-24.
    fn get_default_settings() -> crate::settings::AppSettings {
        crate::end_keys::with_builtin_ends(crate::settings::get_default_settings())
    }

    const MODEL: &str = "parakeet-tdt-0.6b-v3";
    /// The factory start shortcut and hold shortcuts (`start_keys`).
    const START: &str = "start_key:start";
    const HOLD_NO_SPACE: &str = "hold_key:hold_no_space";

    // check_model

    #[test]
    fn a_loaded_model_records_without_looking_for_its_files() {
        let looked = Cell::new(false);
        let check = check_model(
            MODEL,
            Some(MODEL),
            false,
            || {
                looked.set(true);
                Ok(())
            },
            no_server_knows_it,
        );
        assert_eq!(check, ModelCheck::Record);
        assert!(!looked.get());
    }

    #[test]
    fn no_model_selected_refuses_with_its_notice() {
        let looked = Cell::new(false);
        let check = check_model(
            "",
            None,
            false,
            || {
                looked.set(true);
                Ok(())
            },
            no_server_knows_it,
        );
        assert_eq!(
            check,
            ModelCheck::Refuse(Some(StartNotice::NoModelSelected))
        );
        assert!(!looked.get());
    }

    #[test]
    fn a_model_not_loaded_records_when_its_files_are_there() {
        assert_eq!(
            check_model(MODEL, None, true, || Ok(()), no_server_knows_it),
            ModelCheck::Record
        );
    }

    #[test]
    fn another_loaded_model_makes_the_start_look_for_this_ones_files() {
        let looked = Cell::new(false);
        let check = check_model(
            MODEL,
            Some("whisper-small"),
            false,
            || {
                looked.set(true);
                Err("Model not available".to_string())
            },
            no_server_knows_it,
        );
        assert!(looked.get());
        assert_eq!(
            check,
            ModelCheck::Refuse(Some(StartNotice::ModelLoadFailed {
                model: MODEL.to_string(),
                error: "Model not available".to_string(),
            }))
        );
    }

    #[test]
    fn missing_files_refuse_silently_when_the_started_load_reports_them() {
        assert_eq!(
            check_model(
                MODEL,
                None,
                true,
                || Err("gone".to_string()),
                no_server_knows_it
            ),
            ModelCheck::Refuse(None)
        );
    }

    /// What `check_model` hears of a model no server knows.
    fn no_server_knows_it() -> Option<Result<(), ServerNeeded>> {
        None
    }

    // DanyWhere: a model without files on this computer (`server_dictation`).

    #[test]
    fn a_model_without_files_records_when_the_server_takes_it() {
        for load_started in [false, true] {
            assert_eq!(
                check_model(
                    MODEL,
                    None,
                    load_started,
                    || Err("Model not downloaded".to_string()),
                    || Some(Ok(()))
                ),
                ModelCheck::Record,
                "load started: {load_started}"
            );
        }
    }

    /// Finding 4 of the sidecar's
    /// qa/2026-12-11_1606_auftrag-onboarding-fehler-beheben.md: on the
    /// server's way a dictation without a model records for History and
    /// says why the server writes nothing (227), instead of "No Model
    /// Selected" with a way to Models that leads nowhere.
    #[test]
    fn no_model_on_the_server_s_way_records_and_says_why() {
        for reason in ServerNeeded::ALL {
            assert_eq!(
                check_model("", None, false, || Ok(()), || Some(Err(reason))),
                ModelCheck::RecordWithNotice(StartNotice::ServerNeededForDictation {
                    model: String::new(),
                    reason,
                }),
                "{reason:?}"
            );
        }
    }

    #[test]
    fn a_model_without_files_records_and_says_why_when_the_server_cannot_take_it() {
        for reason in ServerNeeded::ALL {
            assert_eq!(
                check_model(
                    MODEL,
                    None,
                    false,
                    || Err("Model not downloaded".to_string()),
                    || Some(Err(reason))
                ),
                ModelCheck::RecordWithNotice(StartNotice::ServerNeededForDictation {
                    model: MODEL.to_string(),
                    reason,
                }),
                "{reason:?}"
            );
        }
    }

    #[test]
    fn the_server_is_asked_only_when_the_files_are_missing() {
        let asked = Cell::new(false);
        let ask = || {
            asked.set(true);
            Some(Err(ServerNeeded::Unreachable))
        };
        assert_eq!(
            check_model(MODEL, None, false, || Ok(()), ask),
            ModelCheck::Record
        );
        assert!(!asked.get());
        let ask = || {
            asked.set(true);
            Some(Err(ServerNeeded::Unreachable))
        };
        assert_eq!(
            check_model(MODEL, Some(MODEL), false, || Ok(()), ask),
            ModelCheck::Record
        );
        assert!(!asked.get());
    }

    // plan_start

    fn settings() -> AppSettings {
        let mut settings = get_default_settings();
        settings.vad_enabled = true;
        settings.overlay_style = OverlayStyle::Live;
        settings.long_form_chunking = false;
        settings
    }

    fn plan(settings: &AppSettings, binding: &str, streams: bool) -> StartPlan {
        let values = ProfileValues::from_settings(settings);
        plan_start(settings, &values, binding, streams)
    }

    #[test]
    fn vad_follows_the_setting_and_whether_the_model_streams() {
        let mut settings = settings();
        assert_eq!(plan(&settings, START, false).vad_policy, VadPolicy::Offline);
        assert_eq!(
            plan(&settings, START, true).vad_policy,
            VadPolicy::Streaming
        );
        settings.vad_enabled = false;
        assert_eq!(plan(&settings, START, true).vad_policy, VadPolicy::Disabled);
    }

    #[test]
    fn a_streaming_model_decodes_while_recording() {
        assert!(plan(&settings(), START, true).live_decode);
        assert!(!plan(&settings(), START, false).live_decode);
    }

    #[test]
    fn long_audio_is_cut_while_recording_when_chunking_is_on() {
        let mut settings = settings();
        settings.long_form_chunking = true;
        // Before it loads, a model counts as losing accuracy on long audio.
        assert!(plan(&settings, START, false).live_decode);
    }

    #[test]
    fn the_live_overlay_needs_a_streaming_model() {
        let mut settings = settings();
        assert_eq!(
            plan(&settings, START, true).overlay,
            StartOverlay::Streaming
        );
        assert_eq!(
            plan(&settings, START, false).overlay,
            StartOverlay::Recording
        );
        settings.overlay_style = OverlayStyle::Minimal;
        assert_eq!(
            plan(&settings, START, true).overlay,
            StartOverlay::Recording
        );
        settings.overlay_style = OverlayStyle::None;
        assert_eq!(plan(&settings, START, true).overlay, StartOverlay::Hidden);
    }

    /// `live_preview`: the preview's model shows the words of a dictation
    /// whose model doesn't stream.
    #[test]
    fn a_preview_beside_the_model_shows_the_live_overlay_and_starts_the_worker() {
        let plain = plan(&settings(), START, false);
        assert_eq!(plain.overlay, StartOverlay::Recording);
        assert!(!plain.live_decode);

        let previewed = plain.with_preview_beside_model();
        assert_eq!(previewed.overlay, StartOverlay::Streaming);
        // The worker feeds the preview, even with nothing to decode live.
        assert!(previewed.live_decode);
    }

    #[test]
    fn a_preview_beside_the_model_leaves_the_rest_of_the_plan_to_the_model() {
        let plain = plan(&settings(), START, false);
        let previewed = plain.with_preview_beside_model();
        // The inserted text is still the model's, so its voice detection
        // stays.
        assert_eq!(previewed.vad_policy, VadPolicy::Offline);
        assert_eq!(previewed.post_process, plain.post_process);
        assert_eq!(previewed.sends_context, plain.sends_context);
    }

    /// Variant b (user, 2026-11-26): at its start no instruction key was
    /// pressed yet, so a dictation expects post-processing (a model warming
    /// up, the speech bubble) only where its profile always post-processes.
    #[test]
    fn at_its_start_a_dictation_expects_post_processing_only_where_it_always_does() {
        use crate::settings::PostProcessMode::*;
        for (mode, expected) in [(Never, false), (WithInstructionKey, false), (Always, true)] {
            let mut settings = settings();
            settings.post_process_mode = mode;
            let mut values = ProfileValues::from_settings(&settings);
            for end in values
                .end_keys
                .iter_mut()
                .chain(values.hold_keys.iter_mut())
            {
                end.send_context = true;
            }
            let held = format!("hold_key:{}", values.hold_keys[0].id);
            for binding in [START, held.as_str()] {
                let plan = plan_start(&settings, &values, binding, false);
                assert_eq!(plan.post_process, expected, "{mode:?}, {binding}");
                assert_eq!(plan.sends_context, expected, "{mode:?}, {binding}");
            }
        }
    }

    #[test]
    fn an_own_profile_without_post_processing_expects_none() {
        // Its own mode counts, not that of the profile in use.
        let mut settings = settings();
        settings.post_process_mode = crate::settings::PostProcessMode::Always;
        let mut own = ProfileValues::from_settings(&settings);
        own.post_process_mode = crate::settings::PostProcessMode::Never;
        let plan = plan_start(&settings, &own, HOLD_NO_SPACE, false);
        assert!(!plan.post_process);
        own.post_process_mode = crate::settings::PostProcessMode::WithInstructionKey;
        assert!(!plan_start(&settings, &own, HOLD_NO_SPACE, false).post_process);
    }

    #[test]
    fn the_speech_bubble_shows_when_the_expected_end_post_processes_with_context() {
        let mut settings = settings();
        settings.post_process_mode = crate::settings::PostProcessMode::Always;
        let mut values = ProfileValues::from_settings(&settings);
        for end in values
            .end_keys
            .iter_mut()
            .chain(values.hold_keys.iter_mut())
        {
            end.send_context = true;
        }
        let with_context = plan_start(&settings, &values, HOLD_NO_SPACE, false);
        assert!(with_context.sends_context);
        // The end a press of the start shortcut takes says whether context
        // goes along.
        for end in &mut values.end_keys {
            end.send_context = false;
        }
        let plain = plan_start(&settings, &values, START, false);
        assert!(plain.post_process);
        assert!(!plain.sends_context);
        // Context goes only with post-processing.
        settings.post_process_mode = crate::settings::PostProcessMode::WithInstructionKey;
        values.post_process_mode = crate::settings::PostProcessMode::WithInstructionKey;
        assert!(!plan_start(&settings, &values, HOLD_NO_SPACE, false).sends_context);
    }

    /// A hold shortcut `id` on F13, sending context if `send_context`.
    fn hold_key(id: &str, send_context: bool) -> crate::end_keys::EndKey {
        crate::end_keys::EndKey {
            id: id.to_string(),
            name: String::new(),
            shortcut: "f13".to_string(),
            append_text: String::new(),
            send_context,
            post_processes: false,
            prompt_id: String::new(),
            send_collected_context: true,
        }
    }

    #[test]
    fn a_hold_shortcut_expects_its_own_end() {
        let mut settings = settings();
        settings.post_process_mode = crate::settings::PostProcessMode::Always;
        let mut values = ProfileValues::from_settings(&settings);
        values.hold_keys = vec![hold_key("quiet", false), hold_key("talking", true)];
        values.start_keys.clear();
        let talking = plan_start(&settings, &values, "hold_key:talking", false);
        assert!(talking.post_process);
        assert!(talking.sends_context);
        assert!(!plan_start(&settings, &values, "hold_key:quiet", false).sends_context);
    }

    /// The box "Post-process" (user, 2026-12-06, question 1 (a) of sidecar
    /// qa 2026-12-06_0545): a hold shortcut that has it ends with it, so
    /// the speech bubble shows and a model warms up from its press on.
    #[test]
    fn a_hold_shortcut_with_the_box_expects_post_processing_from_its_press() {
        use crate::settings::PostProcessMode::*;
        let mut settings = settings();
        settings.post_process_mode = WithInstructionKey;
        let mut values = ProfileValues::from_settings(&settings);
        values.hold_keys = vec![
            crate::end_keys::EndKey {
                post_processes: true,
                ..hold_key("polish", true)
            },
            hold_key("plain", true),
        ];
        values.start_keys.clear();
        let polish = plan_start(&settings, &values, "hold_key:polish", false);
        assert!(polish.post_process);
        assert!(polish.sends_context);
        let plain = plan_start(&settings, &values, "hold_key:plain", false);
        assert!(!plain.post_process);
        assert!(!plain.sends_context);
        values.post_process_mode = Never;
        assert!(!plan_start(&settings, &values, "hold_key:polish", false).post_process);
    }

    /// A start shortcut leaves it to the end it will take: the box of the
    /// end with its combination doesn't count at the start.
    #[test]
    fn a_start_shortcut_leaves_the_box_to_its_end() {
        let mut settings = settings();
        settings.post_process_mode = crate::settings::PostProcessMode::WithInstructionKey;
        let mut values = ProfileValues::from_settings(&settings);
        values.start_keys = vec![crate::start_keys::StartKey {
            id: "s".to_string(),
            shortcut: "f13".to_string(),
        }];
        values.hold_keys.clear();
        values.end_keys = vec![crate::end_keys::EndKey {
            post_processes: true,
            ..hold_key("e", true)
        }];
        let plan = plan_start(&settings, &values, "start_key:s", false);
        assert!(!plan.post_process);
        assert!(!plan.sends_context);
    }

    #[test]
    fn a_start_shortcut_expects_the_end_with_its_combination() {
        let mut settings = settings();
        settings.post_process_mode = crate::settings::PostProcessMode::Always;
        let mut values = ProfileValues::from_settings(&settings);
        values.start_keys = vec![crate::start_keys::StartKey {
            id: "s".to_string(),
            shortcut: "f13".to_string(),
        }];
        values.hold_keys.clear();
        values.end_keys = vec![crate::end_keys::EndKey {
            send_context: false,
            ..hold_key("e", true)
        }];
        let plan = plan_start(&settings, &values, "start_key:s", false);
        assert!(plan.post_process);
        assert!(!plan.sends_context);
    }

    /// DanyWhere: the collected context's paperclip in the pill
    /// (`collected_pill`): plain while the expected end sends the pieces
    /// and the dictation post-processes, by the two boxes of that end.
    #[test]
    fn the_paperclip_goes_along_where_the_expected_end_sends_the_pieces_and_post_processes() {
        use crate::settings::PostProcessMode::*;
        for mode in [Never, WithInstructionKey, Always] {
            for send_context in [false, true] {
                for send_collected in [false, true] {
                    let mut settings = settings();
                    settings.post_process_mode = mode;
                    let mut values = ProfileValues::from_settings(&settings);
                    values.start_keys = vec![crate::start_keys::StartKey {
                        id: "s".to_string(),
                        shortcut: "f13".to_string(),
                    }];
                    let end = crate::end_keys::EndKey {
                        send_collected_context: send_collected,
                        ..hold_key("e", send_context)
                    };
                    values.end_keys = vec![end.clone()];
                    values.hold_keys = vec![crate::end_keys::EndKey {
                        id: "h".to_string(),
                        post_processes: true,
                        ..end
                    }];
                    let case =
                        format!("{mode:?}, context {send_context}, collected {send_collected}");
                    let started = plan_start(&settings, &values, "start_key:s", false);
                    assert_eq!(
                        started.sends_collected,
                        mode == Always && send_collected,
                        "{case}, start shortcut"
                    );
                    // The bubble is the other box's, apart from this one.
                    assert_eq!(
                        started.sends_context,
                        mode == Always && send_context,
                        "{case}"
                    );
                    // A held shortcut ends with its own values when released,
                    // its box "Post-process" with them.
                    let held = plan_start(&settings, &values, "hold_key:h", false);
                    assert_eq!(
                        held.sends_collected,
                        mode != Never && send_collected,
                        "{case}, hold shortcut"
                    );
                }
            }
        }
    }

    // DanyWhere: a Sharplight server's link asks only with a reason, so its
    // last failure may be old. Such a failure doesn't decide a dictation's
    // start; the link hears of the start before its checks.

    /// A link whose last failure is old: it says "unreachable" until the
    /// start tells it a dictation starts, and nothing after.
    struct OldFailure {
        told: std::sync::atomic::AtomicBool,
        /// What the start did, in order.
        did: Mutex<Vec<&'static str>>,
        notices: Mutex<Vec<StartNotice>>,
        settings: AppSettings,
    }

    impl OldFailure {
        fn new() -> Arc<Self> {
            let mut settings = get_default_settings();
            settings.selected_model = MODEL.to_string();
            Arc::new(Self {
                told: std::sync::atomic::AtomicBool::new(false),
                did: Mutex::new(Vec::new()),
                notices: Mutex::new(Vec::new()),
                settings,
            })
        }

        fn note(&self, did: &'static str) {
            self.did.lock().unwrap().push(did);
        }

        fn server_notices(&self) -> usize {
            self.notices
                .lock()
                .unwrap()
                .iter()
                .filter(|notice| matches!(notice, StartNotice::ServerNeededForDictation { .. }))
                .count()
        }
    }

    impl StartProfile for OldFailure {
        fn begin(&self) -> ProfileStart {
            ProfileStart::new(
                &self.settings,
                crate::app_profiles::StartChoice {
                    own: None,
                    shown: None,
                },
            )
        }
        fn end(&self) {}
    }

    impl StartModel for OldFailure {
        fn before_checks(&self) {
            self.note("told");
            self.told.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        fn initiate_load(&self, _model: &str) -> bool {
            self.note("load");
            true
        }
        fn loaded(&self) -> Option<String> {
            None
        }
        fn files(&self, _model: &str) -> Result<(), String> {
            Err("no files here".to_string())
        }
        fn through_server(&self, _model: &str) -> Option<Result<(), ServerNeeded>> {
            self.note("checked");
            Some(if self.told.load(std::sync::atomic::Ordering::SeqCst) {
                Ok(())
            } else {
                Err(ServerNeeded::Unreachable)
            })
        }
        fn streams(&self, _model: &str) -> bool {
            false
        }
        fn start_stream(&self, _settings: &AppSettings) {}
        fn cancel_stream(&self) {}
    }

    impl Microphone for OldFailure {
        fn preload_vad_in_background(&self) {}
        fn try_start(
            &self,
            _binding_id: &str,
            _vad_policy: VadPolicy,
            _own_values: Option<ProfileValues>,
        ) -> Result<RecordingReadiness, MicrophoneFailure> {
            // The test ends here: what counts happened before.
            Err(MicrophoneFailure {
                code: NoticeCode::RecordingFailed,
                detail: "a test".to_string(),
                origin: None,
            })
        }
        fn readiness_current(&self, _generation: u64) -> bool {
            false
        }
        fn is_recording(&self) -> bool {
            false
        }
        fn raise_input_level(&self, _generation: u64) {}
    }

    impl StartReport for OldFailure {
        fn profile(
            &self,
            _settings: &AppSettings,
            _shown: Option<OverlayProfile>,
            _run: crate::server_sign::SignRun<'_>,
        ) {
        }
        fn context_bubble(&self, _sends: bool) {}
        fn collected_context(&self, _goes: crate::collected_pill::Goes) {}
        fn overlay(&self, _overlay: StartOverlay) {}
        fn ready(&self) {}
        fn start_sound(&self, _settings: &AppSettings) -> bool {
            false
        }
        fn mute(&self) {}
        fn unmute(&self) {}
        fn lift_mute(&self) {}
        fn put_mute_back(&self) {}
        fn notice(&self, notice: StartNotice) {
            self.notices.lock().unwrap().push(notice);
        }
    }

    impl StartSession for OldFailure {
        fn begin(&self) {}
        fn prime_title_query(&self, _settings: &AppSettings) {}
        fn warm_up(&self, _settings: &AppSettings, _post_process: bool) {}
        fn input_method(&self) -> Arc<dyn InputMethod> {
            Arc::new(crate::insertion::testing::FakeInputMethod::new(
                false,
                Err(crate::insertion::InsertFailure::NotAdded),
                |_| {},
            ))
        }
        fn keep_input_source(&self, _hold: InputSourceHold) {}
    }

    fn ports_of(app: &Arc<OldFailure>) -> StartPorts<'_> {
        StartPorts {
            profile: app.as_ref(),
            model: app.as_ref(),
            microphone: Arc::clone(app) as Arc<dyn Microphone>,
            report: Arc::clone(app) as Arc<dyn StartReport>,
            session: app.as_ref(),
        }
    }

    #[test]
    fn a_start_tells_the_link_before_its_load_and_its_checks_read_it() {
        let app = OldFailure::new();
        start_dictation(START, &ports_of(&app));
        assert_eq!(*app.did.lock().unwrap(), ["told", "load", "checked"]);
        assert_eq!(app.server_notices(), 0, "an old failure says nothing");
    }

    #[test]
    fn a_revealed_hold_tells_the_link_before_its_load_and_its_checks_read_it() {
        let app = OldFailure::new();
        let secret = start_secretly(HOLD_NO_SPACE, &ports_of(&app), false);
        reveal_dictation(HOLD_NO_SPACE, secret, &ports_of(&app));
        assert_eq!(*app.did.lock().unwrap(), ["told", "load", "checked"]);
        assert_eq!(app.server_notices(), 0, "an old failure says nothing");
    }
}

//! The manager over its engines as fakes: the helper and a server, each with
//! a note of every call in one journal. Here are the fakes and what the
//! helper does; the rest by subject in the modules below.

// DanyWhere: a model without files on this computer, which only a
// server holds (`danywhere_core::server_dictation`).
mod without_files;
// DanyWhere: a model a server holds that is to be told the language
// (`danywhere_core::recognition::Loaded::needs_language`).
mod needs_language;
// DanyWhere: the own stream of a model the helper holds
// (`danywhere_core::recognition::OWN_STREAM_IN_HELPER`).
mod own_stream;
// DanyWhere: Whisper in Sharplight gets a recording of up to nine
// minutes whole (`decode_policy::PieceLimits::SHARPLIGHT_WHISPER`).
mod whisper_pieces;
// DanyWhere: the piece being spoken, sent to the server before the
// recording ends (`super::super::ahead`).
mod ahead;
// DanyWhere: a piece a server took and doesn't answer, run here beside it
// (`super::here_too`).
mod here_too;
// DanyWhere: a text nobody can have said in its recording's time counts as
// nothing said (`danywhere_core::speech_pace`).
mod beyond_speech;
// DanyWhere: the sentence a model makes up for the quiet moment at a
// recording's end (`danywhere_core::made_up_ending`).
mod made_up_ending;
// DanyWhere: a recording that isn't to be cut and is longer than the
// helper takes in one frame (`decode_policy::PieceLimits::SHARPLIGHT_LONGEST`).
mod long_whole;
// DanyWhere: a model file that is none of the catalog's default files
// (`family_of`).
mod own_files;
// A model the helper isn't prepared for on the GPU: the CPU runs it until
// then.
mod bridge;
// DanyWhere: settings that a version with transcribe.cpp stored.
mod older_stores;
// DanyWhere: what follows when the helper fails a load or a run
// (`danywhere_core::helper_rescue`).
mod rescue;
mod server;
// DanyWhere: what a dictation loses to a Sharplight server that is away,
// with the offer kept from before the start (`sharplight_client`).
mod sharplight_away;
// DanyWhere: a computer that runs no speech models
// (`danywhere_core::speech_here`).
mod server_only;
// DanyWhere: each way DanyWhere's service can't take a dictation, and what
// the person reads then.
mod service_states;
mod word_lists;
// DanyWhere: the word lists of a dictation a Sharplight server writes, from
// the settings to the request the server gets.
mod word_lists_at_server;
// DanyWhere: the recording's final text in the live overlay once its
// recording ended, whatever showed its words while it ran.
mod final_text;
// DanyWhere: "Unload Model" after its time without use, and a dictation
// that starts as that time ends.
mod idle_unload;
// DanyWhere: an unload nobody asked for while a recording's preview runs.
mod unasked_unload;
// DanyWhere: the overlay's sign is one dictation's: a server back in the
// middle, and runs of other dictations or of History.
mod dictation_sign;
// DanyWhere: a server shows the words only of a recording it transcribes.
mod preview_stays_here;
// DanyWhere: a failed transcription whose recording a server got
// (`danywhere_core::sent_recording`).
mod sent_recording;
// DanyWhere: each load and run tells its limit (`Surface::work_step`).
mod work_steps;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::engine_types::{EngineError, RunOptions};
use danywhere_core::catalog::CATALOG;
use danywhere_core::decode_policy::PieceLimits;
use danywhere_core::helper_rescue::Failure;
use danywhere_core::notice_board::testing::{NoticeCall, RecordingNotices};
use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};
use danywhere_core::recognition::testing::{FakeHost, RecordingRuns};
use danywhere_core::recognition::{
    Engine, LoadError, LoadRequest, Loaded, Preparation, RunAhead, RunEngine, RunError, RunRequest,
    RunText, SharplightRecognition,
};
use danywhere_core::settings::AppSettings;
use danywhere_core::speech_engine::{SpeechStream, StreamRequest, StreamSink};
use danywhere_core::speech_failure::{notice_detail, SpeechFailed, SpeechFailure};
use danywhere_core::speech_server::testing::{offered, FakeLink};
use danywhere_core::speech_server::ServerRecognition;
use tempfile::TempDir;

use super::super::testing::{
    manager_with_recognition, manager_with_recognition_and_preview,
    manager_with_server_and_preview, Fakes,
};
use super::super::TranscriptionManager;
use super::helper::{CPU_LOAD_LIMIT, MAX_RUN_SAMPLES, PREPARED_LOAD_LIMIT};
use super::{lock, LOAD_LIMIT};

/// Parakeet Ultra, which runs whole recordings.
const ULTRA: &str = "handy-computer/parakeet-ultra-gguf/";
/// Another model that does.
const CANARY: &str = "handy-computer/canary-1b-v2-gguf/";
/// Nemotron 3.5, whose own stream writes the text and runs in the helper too.
const NEMOTRON: &str = "handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/";
/// Parakeet Unified: the other model whose own stream writes the text and
/// runs in the helper too, at an update interval of its own.
const UNIFIED: &str = "handy-computer/parakeet-unified-en-0.6b-gguf/";
/// A model DanyWhere doesn't offer for download: Parakeet TDT 0.6B v3, which
/// runs whole recordings only. [`Setup::other`] lists it.
const OTHER: &str = "handy-computer/parakeet-tdt-0.6b-v3-gguf/";
/// The catalog's models the tests use that DanyWhere doesn't offer, by
/// their prefix and their catalog id.
const NOT_OFFERED: [(&str, &str); 1] = [(OTHER, "parakeet-tdt-0.6b-v3")];
/// Whisper, which takes the word lists when it decodes.
const TURBO: &str = "handy-computer/whisper-large-v3-turbo-gguf/";
/// The smaller Whisper, which also translates into English.
const SMALL: &str = "handy-computer/whisper-small-gguf/";
/// What the fake server answers a run with that no test has an answer for;
/// the helper's is [`RecordingRuns::TEXT`].
const SERVER_TEXT: &str = "from the server";
/// One second of audio.
const SECOND: usize = 16_000;

/// What both engines did, in the order they did it.
type Journal = Arc<Mutex<Vec<&'static str>>>;

/// The core's recording engine as the helper, with a note of every call
/// in the journal it shares with the server, something that happens in
/// the middle of a run, and the limit of every load.
#[derive(Default)]
struct Helper {
    runs: RecordingRuns,
    journal: Journal,
    during_run: Mutex<Option<Box<dyn FnMut() + Send>>>,
    /// Something that happens in the middle of a load.
    during_load: Mutex<Option<Box<dyn FnMut() + Send>>>,
    /// The limit each load was given, in order.
    load_limits: Mutex<Vec<Duration>>,
    /// The limit each run was given, in order.
    run_limits: Mutex<Vec<Duration>>,
    /// A test said so: every load hangs.
    hangs_on_load: AtomicBool,
    /// How long the loads that hung kept their callers waiting, had the
    /// time passed: each all of its limit.
    waited: Mutex<Duration>,
}

impl Helper {
    /// The limit each load was given, in order.
    fn load_limits(&self) -> Vec<Duration> {
        lock(&self.load_limits).clone()
    }

    /// From now on every load hangs, as a helper that never answers:
    /// it takes all the time it is given and fails then. No time passes
    /// in a test; [`Self::waited`] adds it up.
    fn hang_on_load(&self) {
        self.hangs_on_load.store(true, Ordering::SeqCst);
    }

    /// How long the loads that hung kept their callers waiting.
    fn waited(&self) -> Duration {
        *lock(&self.waited)
    }
}

impl RunEngine for Helper {
    fn load(&self, request: &LoadRequest, limit: Duration) -> Result<Loaded, LoadError> {
        lock(&self.journal).push("Sharplight loads");
        lock(&self.load_limits).push(limit);
        if let Some(happens) = lock(&self.during_load).as_mut() {
            happens();
        }
        if self.hangs_on_load.load(Ordering::SeqCst) {
            *lock(&self.waited) += limit;
            // What the engine says of a load that passed its limit.
            self.runs.answer_load(Err(LoadError::new(
                Failure::TimedOut,
                "the helper took too long to load the model",
            )));
        }
        self.runs.load(request, limit)
    }

    fn run(&self, pcm: &[f32], request: &RunRequest, limit: Duration) -> Result<RunText, RunError> {
        lock(&self.journal).push("Sharplight runs");
        lock(&self.run_limits).push(limit);
        if let Some(happens) = lock(&self.during_run).as_mut() {
            happens();
        }
        self.runs.run(pcm, request, limit)
    }

    fn cancel(&self) {
        lock(&self.journal).push("Sharplight is cancelled");
        self.runs.cancel();
    }

    fn unload(&self) {
        lock(&self.journal).push("Sharplight lets go");
        self.runs.unload();
    }

    fn failing(&self) -> bool {
        self.runs.failing()
    }

    fn rests(&self, on_cpu: bool) -> bool {
        self.runs.rests(on_cpu)
    }

    fn forget_failures(&self) {
        self.runs.forget_failures();
    }

    fn begin_stream(
        &self,
        request: &StreamRequest,
        updates: StreamSink,
    ) -> Option<Box<dyn SpeechStream>> {
        self.runs.begin_stream(request, updates)
    }
}

/// A manager whose models are on disk, with the helper as a fake.
struct Setup {
    manager: TranscriptionManager,
    /// What the helper was asked, and what it answers.
    runs: RecordingRuns,
    helper: Arc<Helper>,
    host: FakeHost,
    journal: Journal,
    settings: AppSettings,
    data: TempDir,
}

impl Setup {
    fn journal(&self) -> Vec<&'static str> {
        lock(&self.journal).clone()
    }

    /// The file of the catalog's model whose id begins with `prefix`.
    fn file(&self, prefix: &str) -> PathBuf {
        self.data.path().join("models").join(filename(prefix))
    }

    /// Transcribes `seconds` of audio with the stored settings, as a run of
    /// the dictation under way.
    fn dictate(&self, seconds: usize) -> anyhow::Result<String> {
        let _runs = self.manager.runs_for(self.manager.dictation_under_way());
        self.manager
            .transcribe(vec![0.0; seconds * SECOND], &self.settings)
    }

    /// [`OTHER`], which DanyWhere doesn't offer for download, listed as
    /// the models' list knows a model it doesn't offer, with its file
    /// here; its id.
    fn other(&self) -> String {
        let other = id(OTHER);
        self.manager
            .model_manager
            .know_for_server(&other)
            .expect("the catalog's model");
        std::fs::write(self.file(OTHER), b"a model file").unwrap();
        // Finds the file: the list counts it as downloaded.
        self.manager.model_manager.rescan_local_models().unwrap();
        other
    }
}

/// The app's id of the catalog's model whose id begins with `prefix`.
fn id(prefix: &str) -> String {
    descriptor(prefix).id
}

fn filename(prefix: &str) -> String {
    descriptor(prefix)
        .default_file()
        .expect("a default file")
        .filename
        .clone()
}

/// The catalog's model whose id begins with `prefix`: one it offers, or
/// one of [`NOT_OFFERED`].
fn descriptor(prefix: &str) -> danywhere_core::model_spec::ModelDescriptor {
    CATALOG
        .iter()
        .find(|descriptor| descriptor.id.starts_with(prefix))
        .cloned()
        .or_else(|| {
            let (_, catalog_id) = NOT_OFFERED.iter().find(|(known, _)| *known == prefix)?;
            danywhere_core::catalog::descriptor_of(danywhere_core::catalog::app_model_id(
                catalog_id,
            )?)
        })
        .unwrap_or_else(|| panic!("the catalog has {prefix}"))
}

/// German dictations with Parakeet Ultra.
fn settings() -> AppSettings {
    let mut settings = danywhere_core::settings::get_default_settings();
    settings.selected_model = id(ULTRA);
    settings.selected_language = "de".to_string();
    settings.long_form_chunking = true;
    settings
}

/// [`setup_with`] German dictations with Parakeet Ultra.
fn setup() -> Setup {
    setup_with(settings())
}

/// The models on disk, a computer and an app with everything
/// Sharplight's recognition needs, and `settings` stored.
fn setup_with(settings: AppSettings) -> Setup {
    setup_on(settings, None, Journal::default()).0
}

/// [`setup_with`], with `server` as a DanyWhere server's recognition if
/// there is one and `journal` as what the engines of this computer write
/// their calls to; also what the manager was given, to look at.
fn setup_on(
    settings: AppSettings,
    server: Option<Arc<ServerRecognition>>,
    journal: Journal,
) -> (Setup, Fakes) {
    setup_on_missing(settings, server, journal, &[])
}

/// [`setup_on`], without the files of the models whose ids begin with
/// one of `missing`.
fn setup_on_missing(
    settings: AppSettings,
    server: Option<Arc<ServerRecognition>>,
    journal: Journal,
    missing: &[&str],
) -> (Setup, Fakes) {
    setup_previewed(settings, server, journal, missing, None)
}

/// [`setup_on_missing`], with `preview` as the engine that shows a
/// dictation's words beside its model, if there is one.
fn setup_previewed(
    settings: AppSettings,
    server: Option<Arc<ServerRecognition>>,
    journal: Journal,
    missing: &[&str],
    preview: Option<Arc<dyn danywhere_core::live_preview::PreviewEngine>>,
) -> (Setup, Fakes) {
    let data = tempfile::tempdir().unwrap();
    let models = data.path().join("models");
    std::fs::create_dir_all(&models).unwrap();
    for prefix in [ULTRA, CANARY, NEMOTRON, UNIFIED, TURBO, SMALL] {
        if missing.contains(&prefix) {
            continue;
        }
        std::fs::write(models.join(filename(prefix)), b"a model file").unwrap();
    }
    let runs = RecordingRuns::default();
    let helper = Arc::new(Helper {
        runs: runs.clone(),
        journal: journal.clone(),
        ..Default::default()
    });
    let host = FakeHost::default();
    let recognition = Arc::new(SharplightRecognition::new(
        helper.clone(),
        Arc::new(host.clone()),
    ));
    let (manager, fakes) = match (server, preview) {
        (Some(server), preview) => {
            manager_with_server_and_preview(data.path(), &settings, recognition, server, preview)
        }
        (None, Some(preview)) => {
            manager_with_recognition_and_preview(data.path(), &settings, recognition, preview)
        }
        (None, None) => manager_with_recognition(data.path(), &settings, recognition),
    };
    let setup = Setup {
        manager,
        runs,
        helper,
        host,
        journal,
        settings,
        data,
    };
    (setup, fakes)
}

/// The core's recording engine as a DanyWhere server, with a note of
/// every call in the journal the engines of this computer write too, and
/// something that happens in the middle of a run.
struct Remote {
    runs: RecordingRuns,
    journal: Journal,
    during_run: Mutex<Option<Box<dyn FnMut() + Send>>>,
    /// A test set it: a load is taken only while this link says that the
    /// server offers the model, as a real server's is.
    offers_by: Mutex<Option<FakeLink>>,
}

impl RunEngine for Remote {
    fn load(&self, request: &LoadRequest, limit: Duration) -> Result<Loaded, LoadError> {
        lock(&self.journal).push("the server is asked");
        if let Some(link) = lock(&self.offers_by).as_ref() {
            use danywhere_core::speech_server::ServerLink;
            let file = request.model.file_name().and_then(|name| name.to_str());
            let model = file.and_then(danywhere_core::catalog::catalog_id_of_file);
            let offered = link.offer().unwrap_or_default();
            if !offered
                .iter()
                .any(|offered| offered.whole && Some(offered.id.as_str()) == model)
            {
                return Err("the server doesn't take the model".to_string().into());
            }
        }
        self.runs.load(request, limit)
    }

    fn run(&self, pcm: &[f32], request: &RunRequest, limit: Duration) -> Result<RunText, RunError> {
        lock(&self.journal).push("the server runs");
        if let Some(happens) = lock(&self.during_run).as_mut() {
            happens();
        }
        let text = self.runs.run(pcm, request, limit)?;
        Ok(match text.text == RecordingRuns::TEXT {
            true => RunText {
                text: SERVER_TEXT.to_string(),
                ..text
            },
            false => text,
        })
    }

    fn cancel(&self) {
        self.runs.cancel();
    }

    fn unload(&self) {
        lock(&self.journal).push("the server lets go");
        self.runs.unload();
    }

    fn failing(&self) -> bool {
        self.runs.failing()
    }

    fn begin_run(&self, longest: usize) -> Option<Box<dyn RunAhead>> {
        self.runs.begin_run(longest)
    }
}

/// A [`Setup`] whose manager also has a DanyWhere server.
struct WithServer {
    test: Setup,
    /// What the server was asked, and what it answers.
    remote: RecordingRuns,
    engine: Arc<Remote>,
    /// What the app knows of the server: none is set until a test says
    /// so.
    link: FakeLink,
    notices: Arc<RecordingNotices>,
    /// The tray and the overlay as the manager asks them.
    surface: Arc<danywhere_core::surface::testing::RecordingSurface>,
}

impl WithServer {
    /// The notices about the server raised since the last look.
    fn server_notices(&self) -> Vec<NoticeCall> {
        self.notices
            .take()
            .into_iter()
            .filter(|call| match call {
                NoticeCall::Raise(notice) | NoticeCall::RaiseWithoutOverlay(notice) => {
                    notice.code == NoticeCode::ServerDidNotTranscribe
                }
                NoticeCall::Clear(_, code) => *code == Some(NoticeCode::ServerDidNotTranscribe),
            })
            .collect()
    }

    /// A session is open with a server that writes text with Parakeet
    /// Ultra.
    fn server_is_there(&self) {
        self.link
            .connected(vec![offered("parakeet-ultra", false, true)]);
    }
}

/// The notice that the server didn't transcribe, as the manager raises
/// it: beside the overlay, which shows the dictation it is about, with the
/// reason the link knows; the fake link here knows none
/// (`ServerRecognition::reason`).
fn said_so() -> NoticeCall {
    said_so_for(danywhere_core::server_dictation::ServerNeeded::Unknown)
}

/// [`said_so`], with `reason`.
fn said_so_for(reason: danywhere_core::server_dictation::ServerNeeded) -> NoticeCall {
    NoticeCall::RaiseWithoutOverlay(
        Notice::new(NoticeCode::ServerDidNotTranscribe, NoticeSource::Model)
            .with_detail(reason.id().to_string()),
    )
}

/// [`setup`] with a DanyWhere server's recognition; no server is set
/// yet.
fn with_server() -> WithServer {
    with_server_and(settings())
}

/// [`setup_with`] `settings` and a DanyWhere server's recognition; no
/// server is set yet.
fn with_server_and(settings: AppSettings) -> WithServer {
    with_server_missing(settings, &[])
}

/// [`with_server_and`], without the files of the models whose ids begin
/// with one of `missing`.
fn with_server_missing(settings: AppSettings, missing: &[&str]) -> WithServer {
    with_server_previewed(settings, missing, None)
}

/// [`with_server_missing`], with `preview` as the engine that shows a
/// dictation's words beside its model, if there is one.
fn with_server_previewed(
    settings: AppSettings,
    missing: &[&str],
    preview: Option<Arc<dyn danywhere_core::live_preview::PreviewEngine>>,
) -> WithServer {
    with_server_linked(settings, missing, FakeLink::default(), preview)
}

/// [`with_server_previewed`], with `link` as what the app knows of the
/// server.
fn with_server_linked(
    settings: AppSettings,
    missing: &[&str],
    link: FakeLink,
    preview: Option<Arc<dyn danywhere_core::live_preview::PreviewEngine>>,
) -> WithServer {
    let journal = Journal::default();
    let remote = RecordingRuns::default();
    let engine = Arc::new(Remote {
        runs: remote.clone(),
        journal: journal.clone(),
        during_run: Mutex::new(None),
        offers_by: Mutex::new(None),
    });
    let server = Arc::new(ServerRecognition::new(
        engine.clone(),
        Arc::new(link.clone()),
    ));
    // One journal for both engines: the server's calls go where the
    // helper's do.
    let (test, fakes) = setup_previewed(settings, Some(server), journal, missing, preview);
    WithServer {
        test,
        remote,
        engine,
        link,
        notices: fakes.notices,
        surface: fakes.surface,
    }
}

/// Waits until `done`, two seconds at most; whether it came.
/// How long a test waits for what must come: long, since only a failing
/// test waits that long, and a busy machine takes its time.
const WAIT: Duration = Duration::from_secs(30);

fn wait_until(done: impl Fn() -> bool) -> bool {
    let limit = Instant::now() + WAIT;
    while !done() {
        if Instant::now() > limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

fn cancelled(result: &anyhow::Result<String>) -> bool {
    matches!(
        result
            .as_ref()
            .err()
            .and_then(|e| e.downcast_ref::<EngineError>()),
        Some(EngineError::Cancelled)
    )
}

#[test]
fn the_helper_holds_the_model_and_runs_the_dictation() {
    let test = setup();
    assert_eq!(test.manager.holding_engine(), None);

    test.manager.load_model(&id(ULTRA)).unwrap();

    assert_eq!(
        test.runs.loads(),
        vec![LoadRequest {
            model: test.file(ULTRA),
            cpu_only: false,
            live: false
        }]
    );
    assert!(test.manager.is_model_loaded());
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(
        test.manager.current_backend().as_deref(),
        Some("sharplight-fake")
    );

    assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);
    assert_eq!(
        test.runs.runs(),
        vec![(
            2 * SECOND,
            RunRequest {
                language: Some("de".to_string()),
                ..Default::default()
            }
        )]
    );
}

/// A model DanyWhere doesn't offer for download (an older choice, a file of
/// the person's own) is the helper's as every other.
#[test]
fn a_model_danywhere_does_not_offer_is_held_by_the_helper_too() {
    let test = setup();
    test.manager.load_model(&test.other()).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(
        test.runs.loads(),
        vec![LoadRequest {
            model: test.file(OTHER),
            cpu_only: false,
            // DanyWhere: no stream of its own (`tests/own_stream.rs`
            // has the models whose stream runs in the helper).
            live: false
        }]
    );
}

/// On the GPU a helper that isn't prepared for a model compiles first, and
/// on the CPU it compiles nothing but reads slowly on an old processor.
#[test]
fn a_load_gets_the_time_it_may_take_where_the_helper_loads_it() {
    let limits = |preparation: Preparation, cpu_chosen: bool| {
        let mut settings = settings();
        if cpu_chosen {
            settings.transcribe_accelerator =
                danywhere_core::settings::TranscribeAcceleratorSetting::Cpu;
        }
        let test = setup_with(settings);
        test.host.prepared_as(preparation);
        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
        test.helper.load_limits()
    };
    use Preparation::*;
    assert_eq!(limits(Done, false), vec![PREPARED_LOAD_LIMIT]);
    assert_eq!(limits(AtLoad, false), vec![LOAD_LIMIT]);
    // Without a GPU the helper loads on the CPU, whatever it is asked for.
    assert_eq!(limits(NoGpu, false), vec![CPU_LOAD_LIMIT]);
    for preparation in [Done, NoGpu, Pending, AtLoad] {
        assert_eq!(limits(preparation, true), vec![CPU_LOAD_LIMIT]);
    }
}

#[test]
fn a_cancelled_run_is_cancelled_and_nobody_runs_it_again() {
    let test = setup();
    test.manager.load_model(&id(ULTRA)).unwrap();
    test.runs.answer_run(Err(RunError::Cancelled));

    let result = test.dictate(2);

    assert!(cancelled(&result), "{result:?}");
    // The model stays Sharplight's: the next dictation runs there.
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);
}

#[test]
fn a_cancel_ends_the_helpers_run() {
    let test = setup();
    test.manager.load_model(&id(ULTRA)).unwrap();

    test.manager.cancel_transcription();

    assert_eq!(test.runs.cancels(), 1);
}

#[test]
fn a_cancel_is_seen_from_a_mark_taken_before_it() {
    let test = setup();
    let before = test.manager.cancels.mark();
    assert!(!test.manager.cancels.since(before));

    test.manager.cancel_transcription();

    assert!(test.manager.cancels.since(before));
    let after = test.manager.cancels.mark();
    assert!(!test.manager.cancels.since(after));
}

#[test]
fn a_cancel_before_a_run_stops_it_and_one_during_it_drops_its_text() {
    let test = setup();
    test.manager.load_model(&id(ULTRA)).unwrap();
    let run = RunOptions::default();

    // Before: Sharplight is not even asked.
    let mark = test.manager.cancels.mark();
    test.manager.cancel_transcription();
    let stopped = test
        .manager
        .run_batch(mark, vec![0.0; SECOND], &run, &id(ULTRA));
    assert!(
        matches!(stopped, Err(EngineError::Cancelled)),
        "{stopped:?}"
    );
    assert!(test.runs.runs().is_empty(), "{:?}", test.runs.runs());

    // During, too late to stop it: its text is dropped.
    let manager = test.manager.clone();
    *lock(&test.helper.during_run) = Some(Box::new(move || manager.cancel_transcription()));
    let mark = test.manager.cancels.mark();
    let dropped = test
        .manager
        .run_batch(mark, vec![0.0; SECOND], &run, &id(ULTRA));
    assert!(
        matches!(dropped, Err(EngineError::Cancelled)),
        "{dropped:?}"
    );
    assert_eq!(test.runs.runs().len(), 1);
}

#[test]
fn a_failure_after_a_cancel_is_a_cancel_and_nothing_is_tried_again() {
    let test = setup();
    test.manager.load_model(&id(ULTRA)).unwrap();
    let manager = test.manager.clone();
    *lock(&test.helper.during_run) = Some(Box::new(move || manager.cancel_transcription()));
    test.runs
        .answer_run(Err(RunError::Failed("the helper ended".to_string())));

    let result = test.dictate(2);

    assert!(cancelled(&result), "{result:?}");
    assert_eq!(test.runs.loads().len(), 1, "{:?}", test.runs.loads());
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
}

#[test]
fn unloading_lets_the_helper_go_of_the_model() {
    let test = setup();
    test.manager.load_model(&id(ULTRA)).unwrap();

    test.manager.unload_model().unwrap();

    assert_eq!(test.runs.unloads(), 1);
    assert!(!test.manager.is_model_loaded());
    assert_eq!(test.manager.holding_engine(), None);
}

/// DanyWhere: what the helper last ran the model on is still known once the
/// model was let go (after five minutes out of the box), so "Report a
/// problem" can say it while the app runs.
#[test]
fn the_helpers_last_backend_outlives_the_unload() {
    let test = setup();
    assert_eq!(test.manager.last_helper_backend(), None);
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(
        test.manager.last_helper_backend().as_deref(),
        Some("sharplight-fake")
    );

    test.manager.unload_model().unwrap();

    assert_eq!(test.manager.current_backend(), None);
    assert_eq!(
        test.manager.last_helper_backend().as_deref(),
        Some("sharplight-fake")
    );
}

#[test]
fn an_unload_during_a_run_waits_for_the_run() {
    let test = setup();
    test.manager.load_model(&id(ULTRA)).unwrap();
    let manager = test.manager.clone();
    *lock(&test.helper.during_run) = Some(Box::new(move || manager.request_unload()));

    // The run keeps its process and its text.
    assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);

    assert!(
        wait_until(|| test.runs.unloads() == 1),
        "{:?}",
        test.journal()
    );
    assert_eq!(
        test.journal(),
        vec![
            "Sharplight loads",
            "Sharplight runs",
            // The unload, asked for in the middle of the run.
            "Sharplight lets go"
        ]
    );
    assert!(!test.manager.is_model_loaded());
}

#[test]
fn a_long_recording_reaches_the_helper_in_pieces_it_takes_whole() {
    let test = setup();
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.manager.piece_limits(), PieceLimits::SHARPLIGHT);

    test.dictate(100).unwrap();

    let pieces: Vec<usize> = test.runs.runs().iter().map(|(len, _)| *len).collect();
    assert!(pieces.len() >= 4, "{pieces:?}");
    assert!(pieces.iter().all(|len| *len <= 480_000), "{pieces:?}");
    assert_eq!(pieces.iter().sum::<usize>(), 100 * SECOND);
}

/// The helper ends its process on a longer frame. Every recording is cut
/// before; this is the last guard.
#[test]
fn a_piece_longer_than_the_helper_takes_is_refused_unasked() {
    let test = setup();
    test.manager.load_model(&id(ULTRA)).unwrap();
    let mark = test.manager.cancels.mark();

    let refused = test.manager.run_batch(
        mark,
        vec![0.0; MAX_RUN_SAMPLES + 1],
        &RunOptions::default(),
        &id(ULTRA),
    );

    assert!(
        matches!(refused, Err(EngineError::Failed(_))),
        "{refused:?}"
    );
    assert!(test.runs.runs().is_empty(), "{:?}", test.runs.runs());
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
}

#[test]
fn the_cpu_chosen_for_speech_recognition_is_the_helpers_too() {
    let mut settings = settings();
    settings.transcribe_accelerator = danywhere_core::settings::TranscribeAcceleratorSetting::Cpu;
    let test = setup_with(settings);

    test.manager.load_model(&id(ULTRA)).unwrap();

    assert_eq!(
        test.runs.loads(),
        vec![LoadRequest {
            model: test.file(ULTRA),
            cpu_only: true,
            live: false
        }]
    );
}

// DanyWhere: since its own stream runs in the helper too
// (`danywhere_core::recognition::OWN_STREAM_IN_HELPER`), Parakeet
// Unified reads as streaming there; a model that doesn't stream there
// never does (`tests/own_stream.rs`).
#[test]
fn a_model_the_helper_holds_reads_as_streaming_where_its_own_stream_runs_there() {
    let test = setup();
    let unified = id(UNIFIED);
    let streams = |manager: &TranscriptionManager| {
        manager
            .model_manager
            .get_model_info(&unified)
            .unwrap()
            .supports_streaming
    };
    assert!(streams(&test.manager), "the catalog says it streams");

    test.manager.load_model(&unified).unwrap();

    let info = test.manager.loaded_info().unwrap();
    assert!(info.capabilities.supports_streaming);
    assert!(!info.supports_vocabulary);
    assert_eq!(
        (info.arch.as_str(), info.variant.as_str()),
        ("parakeet", "parakeet-unified-en-0.6b")
    );
    assert_eq!(info.backend, "sharplight-fake");
    assert!(info.on_gpu, "anything but the CPU counts as a GPU");
    // The models' list keeps what the catalog says of the model.
    assert!(streams(&test.manager));
}

/// The words of the user's word list.
fn words() -> Vec<String> {
    vec!["Okonkwo".to_string(), "Brehmer".to_string()]
}

/// German dictations with the model whose id begins with `prefix` and the
/// user's word list.
fn settings_with_words(prefix: &str) -> AppSettings {
    let mut settings = settings();
    settings.selected_model = id(prefix);
    settings.custom_words = words();
    settings
}

/// What today's helper answers a load with: it passes a run's word
/// lists on, and says whether the model translates.
fn loaded_by_todays_helper(translates: bool) -> Loaded {
    Loaded {
        provider: "fake".to_string(),
        device: "a test".to_string(),
        takes_vocabulary: true,
        translates,
        needs_language: false,
    }
}

/// The [`SpeechFailed`] in `result`, whose notice has its id.
fn speech_failure<T: std::fmt::Debug>(result: &anyhow::Result<T>) -> Option<SpeechFailure> {
    let error = result.as_ref().err()?;
    let failed = error.downcast_ref::<SpeechFailed>()?;
    assert_eq!(notice_detail(error), failed.why.id());
    Some(failed.why)
}

// DanyWhere: what History says of a text a DanyWhere server had to do
// with (`danywhere_core::history_versions::VersionStep::server`).

use danywhere_core::history_versions::{ServerPart, StepServer};
use danywhere_core::speech_server::testing::SERVER_NAME;

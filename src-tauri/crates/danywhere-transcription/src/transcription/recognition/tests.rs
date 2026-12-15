//! The manager over its engines as fakes: the transcription worker, the
//! helper and a server, each with a note of every call in one journal. Here
//! are the fakes and what this computer's engines do; the rest by subject in
//! the modules below.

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
// DanyWhere: a recording that isn't to be cut and is longer than the
// helper takes in one frame (`decode_policy::whole_limits`).
mod long_whole;
// DanyWhere: a model file that is none of the catalog's default files
// (`family_of`).
mod own_files;
mod server;
mod settings_lines;
mod word_lists;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::engine_types::{Capabilities, RunOptions, Transcript};
use danywhere_core::catalog::CATALOG;
use danywhere_core::decode_policy::PieceLimits;
use danywhere_core::notice_board::testing::{NoticeCall, RecordingNotices};
use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};
use danywhere_core::recognition::testing::{FakeHost, RecordingRuns};
use danywhere_core::recognition::{
    Engine, LoadRequest, Loaded, RunAhead, RunEngine, RunError, RunRequest, RunText,
    SharplightRecognition, Unavailable,
};
use danywhere_core::settings::{AppSettings, VadBackend};
use danywhere_core::speech_engine::{SpeechStream, StreamRequest, StreamSink};
use danywhere_core::speech_server::testing::{offered, FakeLink};
use danywhere_core::speech_server::ServerRecognition;
use tempfile::TempDir;

use super::super::testing::{manager, manager_with_recognition, manager_with_server, Fakes};
use super::super::worker::WorkerEngine;
use super::super::TranscriptionManager;
use super::helper::{MAX_RUN_SAMPLES, PREPARED_LOAD_LIMIT};
use super::{lock, RecognitionState, LOAD_LIMIT};
use crate::engine_supervisor::{CancelMark, Decoded, EngineError, LoadSpec, LoadedInfo, Unloading};

/// A model of the rule's rows.
const ULTRA: &str = "handy-computer/parakeet-ultra-gguf/";
/// Another model of the rule's rows.
const CANARY: &str = "handy-computer/canary-1b-v2-gguf/";
/// Nemotron 3.5: a model of the rule's rows on Apple silicon, whose own
/// stream writes the text and runs in the helper too.
const NEMOTRON: &str = "handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/";
/// Parakeet Unified: the other model of the rule's rows on Apple silicon
/// whose own stream writes the text and runs in the helper too, at an
/// update interval of its own.
const UNIFIED: &str = "handy-computer/parakeet-unified-en-0.6b-gguf/";
/// A model without a row that isn't Whisper: Parakeet TDT 0.6B v3, which
/// runs whole recordings only. Every model DanyWhere offers for download
/// has a row on Apple silicon or Whisper's switch, so this one isn't on
/// offer; [`Setup::other`] lists it.
const OTHER: &str = "handy-computer/parakeet-tdt-0.6b-v3-gguf/";
/// The catalog's models the tests use that DanyWhere doesn't offer, by
/// their prefix and their catalog id.
const NOT_OFFERED: [(&str, &str); 1] = [(OTHER, "parakeet-tdt-0.6b-v3")];
/// Whisper, which takes the word lists when it decodes.
const TURBO: &str = "handy-computer/whisper-large-v3-turbo-gguf/";
/// The smaller Whisper, which also translates into English.
const SMALL: &str = "handy-computer/whisper-small-gguf/";
/// What the fake worker answers every run with.
const WORKER_TEXT: &str = "from the worker";
/// One second of audio.
const SECOND: usize = 16_000;

/// What both engines did, in the order they did it.
type Journal = Arc<Mutex<Vec<&'static str>>>;

#[derive(Default)]
struct WorkerSeen {
    loads: Vec<LoadSpec>,
    /// The samples and the language of every run.
    runs: Vec<(usize, Option<String>)>,
    unloads: usize,
    loaded: Option<LoadedInfo>,
}

/// The transcription worker without a process: keeps what it was asked,
/// loads whatever it is given and answers every run with
/// [`WORKER_TEXT`].
#[derive(Clone, Default)]
struct FakeWorker {
    seen: Arc<Mutex<WorkerSeen>>,
    journal: Journal,
}

impl FakeWorker {
    fn loads(&self) -> Vec<PathBuf> {
        lock(&self.seen)
            .loads
            .iter()
            .map(|spec| spec.path.clone())
            .collect()
    }

    fn runs(&self) -> Vec<(usize, Option<String>)> {
        lock(&self.seen).runs.clone()
    }
}

impl WorkerEngine for FakeWorker {
    fn load(&self, spec: LoadSpec) -> Result<LoadedInfo, EngineError> {
        lock(&self.journal).push("the worker loads");
        let info = LoadedInfo {
            arch: "test".to_string(),
            variant: "test".to_string(),
            backend: "worker".to_string(),
            device: "a test".to_string(),
            on_gpu: false,
            capabilities: Capabilities {
                languages: vec!["de".to_string(), "en".to_string()],
                supports_language_detect: true,
                supports_translate: false,
                supports_streaming: false,
            },
            supports_initial_prompt: false,
            supports_long_form: false,
            supports_vocabulary: false,
        };
        let mut seen = lock(&self.seen);
        seen.loads.push(spec);
        seen.loaded = Some(info.clone());
        Ok(info)
    }

    fn loaded(&self) -> Option<LoadedInfo> {
        lock(&self.seen).loaded.clone()
    }

    fn unload(&self) -> Unloading {
        lock(&self.journal).push("the worker lets go");
        let mut seen = lock(&self.seen);
        seen.unloads += 1;
        seen.loaded = None;
        Unloading::finished()
    }

    fn transcribe_since(
        &self,
        _mark: CancelMark,
        pcm: Vec<f32>,
        run: RunOptions,
    ) -> Result<Decoded, EngineError> {
        lock(&self.journal).push("the worker runs");
        let mut seen = lock(&self.seen);
        if seen.loaded.is_none() {
            return Err(EngineError::Failed("no model is loaded".to_string()));
        }
        seen.runs.push((pcm.len(), run.language));
        Ok(Decoded {
            transcript: Transcript {
                text: WORKER_TEXT.to_string(),
                ..Default::default()
            },
            cut_short: None,
            server: None,
        })
    }
}

/// The core's recording engine as the helper, with a note of every call
/// in the journal it shares with the worker, something that happens in
/// the middle of a run, and the limit of every load.
#[derive(Default)]
struct Helper {
    runs: RecordingRuns,
    journal: Journal,
    during_run: Mutex<Option<Box<dyn FnMut() + Send>>>,
    /// The limit each load was given, in order.
    load_limits: Mutex<Vec<Duration>>,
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
    fn load(&self, request: &LoadRequest, limit: Duration) -> Result<Loaded, String> {
        lock(&self.journal).push("Sharplight loads");
        lock(&self.load_limits).push(limit);
        if self.hangs_on_load.load(Ordering::SeqCst) {
            *lock(&self.waited) += limit;
            // What the engine says of a load that passed its limit.
            self.runs
                .answer_load(Err("the helper took too long to load the model".to_string()));
        }
        self.runs.load(request, limit)
    }

    fn run(&self, pcm: &[f32], request: &RunRequest, limit: Duration) -> Result<RunText, RunError> {
        lock(&self.journal).push("Sharplight runs");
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

    fn begin_stream(
        &self,
        request: &StreamRequest,
        updates: StreamSink,
    ) -> Option<Box<dyn SpeechStream>> {
        self.runs.begin_stream(request, updates)
    }
}

/// A manager whose models are on disk, with both engines as fakes.
struct Setup {
    manager: TranscriptionManager,
    /// What the helper was asked, and what it answers.
    runs: RecordingRuns,
    helper: Arc<Helper>,
    host: FakeHost,
    worker: FakeWorker,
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

    /// Transcribes `seconds` of audio with the stored settings.
    fn dictate(&self, seconds: usize) -> anyhow::Result<String> {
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

/// German dictations with Parakeet Ultra, the setting of the table's
/// models as `switch` says and Whisper's off: both said here, because
/// what they are as the settings come depends on the computer the
/// tests run on.
fn settings(switch: bool) -> AppSettings {
    let mut settings = danywhere_core::settings::get_default_settings();
    settings.selected_model = id(ULTRA);
    settings.selected_language = "de".to_string();
    settings.long_form_chunking = true;
    // Scores audio without a model file.
    settings.vad_backend = VadBackend::Earshot;
    settings.recognition_through_sharplight = switch;
    settings.whisper_through_sharplight = false;
    settings
}

/// [`setup_with`] German dictations with Parakeet Ultra and the setting
/// as `switch` says.
fn setup(switch: bool) -> Setup {
    setup_with(settings(switch))
}

/// Three models on disk, a computer and an app with everything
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
    let (mut manager, fakes) = match server {
        Some(server) => manager_with_server(data.path(), &settings, recognition, server),
        None => manager_with_recognition(data.path(), &settings, recognition),
    };
    let worker = FakeWorker {
        seen: Arc::default(),
        journal: journal.clone(),
    };
    manager.worker = Arc::new(worker.clone());
    let setup = Setup {
        manager,
        runs,
        helper,
        host,
        worker,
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
}

impl RunEngine for Remote {
    fn load(&self, request: &LoadRequest, limit: Duration) -> Result<Loaded, String> {
        lock(&self.journal).push("the server is asked");
        self.runs.load(request, limit)
    }

    fn run(&self, pcm: &[f32], request: &RunRequest, limit: Duration) -> Result<RunText, RunError> {
        lock(&self.journal).push("the server runs");
        if let Some(happens) = lock(&self.during_run).as_mut() {
            happens();
        }
        self.runs.run(pcm, request, limit)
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
/// it: beside the overlay, which shows the dictation it is about.
fn said_so() -> NoticeCall {
    NoticeCall::RaiseWithoutOverlay(Notice::new(
        NoticeCode::ServerDidNotTranscribe,
        NoticeSource::Model,
    ))
}

/// [`setup`] with a DanyWhere server's recognition; no server is set
/// yet.
fn with_server(switch: bool) -> WithServer {
    with_server_and(settings(switch))
}

/// [`setup_with`] `settings` and a DanyWhere server's recognition; no
/// server is set yet.
fn with_server_and(settings: AppSettings) -> WithServer {
    with_server_missing(settings, &[])
}

/// [`with_server_and`], without the files of the models whose ids begin
/// with one of `missing`.
fn with_server_missing(settings: AppSettings, missing: &[&str]) -> WithServer {
    let journal = Journal::default();
    let remote = RecordingRuns::default();
    let engine = Arc::new(Remote {
        runs: remote.clone(),
        journal: journal.clone(),
        during_run: Mutex::new(None),
    });
    let link = FakeLink::default();
    let server = Arc::new(ServerRecognition::new(
        engine.clone(),
        Arc::new(link.clone()),
    ));
    // One journal for all three engines: the server's calls go where
    // this computer's do.
    let (test, fakes) = setup_on_missing(settings, Some(server), journal, missing);
    WithServer {
        test,
        remote,
        engine,
        link,
        notices: fakes.notices,
    }
}

/// Waits until `done`, two seconds at most; whether it came.
fn wait_until(done: impl Fn() -> bool) -> bool {
    let limit = Instant::now() + Duration::from_secs(2);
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
fn with_the_setting_sharplight_holds_the_model_and_runs_the_dictation() {
    let test = setup(true);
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
    assert!(test.worker.loads().is_empty(), "{:?}", test.worker.loads());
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
    assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
}

#[test]
fn the_worker_has_let_go_of_its_model_before_sharplight_loads() {
    let test = setup(true);
    test.manager.force_engine(Some(Engine::Worker));
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
    lock(&test.journal).clear();

    // The next load is Sharplight's.
    test.manager.force_engine(None);
    test.manager.load_model(&id(ULTRA)).unwrap();

    assert_eq!(
        test.journal(),
        vec!["the worker lets go", "Sharplight loads"]
    );
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    assert!(test.worker.loaded().is_none());
}

#[test]
fn without_the_setting_the_worker_does_everything_and_sharplight_nothing() {
    let test = setup(false);

    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.dictate(2).unwrap(), WORKER_TEXT);

    assert_eq!(test.worker.loads(), vec![test.file(ULTRA)]);
    assert_eq!(
        test.worker.runs(),
        vec![(2 * SECOND, Some("de".to_string()))]
    );
    assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
    assert_eq!(test.manager.current_backend().as_deref(), Some("worker"));
    assert_eq!(test.journal(), vec!["the worker loads", "the worker runs"]);
}

#[test]
fn a_model_sharplight_does_not_load_is_loaded_by_the_worker() {
    let test = setup(true);
    test.runs
        .answer_load(Err("it refused the model".to_string()));

    test.manager.load_model(&id(ULTRA)).unwrap();

    assert_eq!(test.runs.loads().len(), 1);
    assert_eq!(test.worker.loads(), vec![test.file(ULTRA)]);
    assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
    assert_eq!(test.dictate(2).unwrap(), WORKER_TEXT);
    assert!(test.runs.runs().is_empty(), "{:?}", test.runs.runs());
}

#[test]
fn a_load_by_the_settings_gives_the_helper_the_short_limit_and_a_named_one_the_long() {
    // By the settings: the rule admitted the model, so the helper is
    // prepared for it and compiles nothing.
    let test = setup(true);
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(test.helper.load_limits(), vec![PREPARED_LOAD_LIMIT]);

    // Named by a run without a window, for a model without a row the
    // helper was never prepared for: its first load there compiles.
    let test = setup(false);
    test.host.not_prepared();
    test.manager.force_engine(Some(Engine::Sharplight));
    test.manager.load_model(&test.other()).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(test.helper.load_limits(), vec![LOAD_LIMIT]);

    // And the short one again, once no engine is named.
    let test = setup(true);
    test.manager.force_engine(Some(Engine::Sharplight));
    test.manager.load_model(&id(ULTRA)).unwrap();
    test.manager.force_engine(None);
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(
        test.helper.load_limits(),
        vec![LOAD_LIMIT, PREPARED_LOAD_LIMIT]
    );
}

#[test]
fn a_load_the_helper_hangs_on_costs_a_dictation_the_short_limit_and_the_worker_writes_it() {
    let test = setup(true);
    test.helper.hang_on_load();

    // The dictation's model, loaded as its recording starts: the helper
    // hangs until its limit, then the worker loads the model.
    test.manager.load_model(&id(ULTRA)).unwrap();
    // The same dictation gets its text, from the worker.
    assert_eq!(test.dictate(2).unwrap(), WORKER_TEXT);

    assert_eq!(
        test.helper.waited(),
        PREPARED_LOAD_LIMIT,
        "what the dictation waited for the helper"
    );
    assert_eq!(
        test.journal(),
        vec![
            "the worker lets go",
            "Sharplight loads",
            "the worker loads",
            "the worker runs"
        ]
    );
    assert_eq!(
        test.worker.runs(),
        vec![(2 * SECOND, Some("de".to_string()))]
    );
    assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
    assert!(test.runs.runs().is_empty(), "{:?}", test.runs.runs());
}

#[test]
fn a_run_sharplight_fails_is_run_by_the_worker_with_the_same_audio_and_so_are_the_next() {
    let test = setup(true);
    test.manager.load_model(&id(ULTRA)).unwrap();
    test.runs
        .answer_run(Err(RunError::Failed("the helper ended".to_string())));

    // The dictation gets its text all the same, from the worker.
    assert_eq!(test.dictate(3).unwrap(), WORKER_TEXT);

    assert_eq!(test.runs.runs().len(), 1);
    assert_eq!(test.runs.unloads(), 1);
    assert_eq!(test.worker.loads(), vec![test.file(ULTRA)]);
    assert_eq!(
        test.worker.runs(),
        vec![(3 * SECOND, Some("de".to_string()))]
    );
    assert_eq!(
        test.journal(),
        vec![
            "the worker lets go",
            "Sharplight loads",
            "Sharplight runs",
            "Sharplight lets go",
            "the worker loads",
            "the worker runs"
        ]
    );
    assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
    assert!(test.manager.is_model_loaded());

    // Until the model is loaded again, Sharplight is not asked.
    assert_eq!(test.dictate(1).unwrap(), WORKER_TEXT);
    assert_eq!(test.runs.runs().len(), 1);
    assert_eq!(test.worker.runs().len(), 2);
}

#[test]
fn a_cancelled_run_is_cancelled_and_nobody_runs_it_again() {
    let test = setup(true);
    test.manager.load_model(&id(ULTRA)).unwrap();
    test.runs.answer_run(Err(RunError::Cancelled));

    let result = test.dictate(2);

    assert!(cancelled(&result), "{result:?}");
    assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
    assert!(test.worker.loads().is_empty(), "{:?}", test.worker.loads());
    // The model stays Sharplight's: the next dictation runs there.
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
    assert_eq!(test.dictate(2).unwrap(), RecordingRuns::TEXT);
}

#[test]
fn a_cancel_ends_sharplights_run_too() {
    let test = setup(true);
    test.manager.load_model(&id(ULTRA)).unwrap();

    test.manager.cancel_transcription();

    assert_eq!(test.runs.cancels(), 1);
}

#[test]
fn a_cancel_is_seen_from_a_mark_taken_before_it() {
    let test = setup(false);
    let before = test.manager.engine.cancel_mark();
    assert!(!test.manager.engine.cancelled_since(before));

    test.manager.cancel_transcription();

    assert!(test.manager.engine.cancelled_since(before));
    let after = test.manager.engine.cancel_mark();
    assert!(!test.manager.engine.cancelled_since(after));
}

#[test]
fn a_cancel_before_a_run_stops_it_and_one_during_it_drops_its_text() {
    let test = setup(true);
    test.manager.load_model(&id(ULTRA)).unwrap();
    let run = RunOptions::default();

    // Before: Sharplight is not even asked.
    let mark = test.manager.engine.cancel_mark();
    test.manager.cancel_transcription();
    let stopped = test
        .manager
        .run_batch(mark, vec![0.0; SECOND], &run, &id(ULTRA));
    assert!(
        matches!(stopped, Err(EngineError::Cancelled)),
        "{stopped:?}"
    );
    assert!(test.runs.runs().is_empty(), "{:?}", test.runs.runs());

    // During, too late to stop it: its text is dropped, as the worker's.
    let manager = test.manager.clone();
    *lock(&test.helper.during_run) = Some(Box::new(move || manager.cancel_transcription()));
    let mark = test.manager.engine.cancel_mark();
    let dropped = test
        .manager
        .run_batch(mark, vec![0.0; SECOND], &run, &id(ULTRA));
    assert!(
        matches!(dropped, Err(EngineError::Cancelled)),
        "{dropped:?}"
    );
    assert_eq!(test.runs.runs().len(), 1);
    assert!(test.worker.runs().is_empty(), "{:?}", test.worker.runs());
}

#[test]
fn a_failure_after_a_cancel_is_a_cancel_and_the_worker_is_not_asked() {
    let test = setup(true);
    test.manager.load_model(&id(ULTRA)).unwrap();
    let manager = test.manager.clone();
    *lock(&test.helper.during_run) = Some(Box::new(move || manager.cancel_transcription()));
    test.runs
        .answer_run(Err(RunError::Failed("the helper ended".to_string())));

    let result = test.dictate(2);

    assert!(cancelled(&result), "{result:?}");
    assert!(test.worker.loads().is_empty(), "{:?}", test.worker.loads());
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
}

#[test]
fn unloading_lets_sharplight_go_of_the_model() {
    let test = setup(true);
    test.manager.load_model(&id(ULTRA)).unwrap();

    test.manager.unload_model().unwrap();

    assert_eq!(test.runs.unloads(), 1);
    assert!(!test.manager.is_model_loaded());
    assert_eq!(test.manager.holding_engine(), None);
    assert_eq!(test.manager.piece_limits(), PieceLimits::WORKER);
}

#[test]
fn unloading_a_model_the_worker_holds_leaves_sharplight_alone() {
    let test = setup(false);
    test.manager.load_model(&id(ULTRA)).unwrap();

    test.manager.unload_model().unwrap();

    assert_eq!(test.runs.unloads(), 0);
    assert_eq!(test.manager.holding_engine(), None);
}

#[test]
fn an_unload_during_a_run_waits_for_the_run() {
    let test = setup(true);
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
            "the worker lets go",
            "Sharplight loads",
            "Sharplight runs",
            // The unload, asked for in the middle of the run: the worker
            // at once, the helper after the run.
            "the worker lets go",
            "Sharplight lets go"
        ]
    );
    assert!(test.worker.loads().is_empty(), "{:?}", test.worker.loads());
    assert!(!test.manager.is_model_loaded());
}

#[test]
fn a_long_recording_reaches_sharplight_in_pieces_it_takes_whole() {
    let test = setup(true);
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.manager.piece_limits(), PieceLimits::SHARPLIGHT);

    test.dictate(100).unwrap();

    let pieces: Vec<usize> = test.runs.runs().iter().map(|(len, _)| *len).collect();
    assert!(pieces.len() >= 4, "{pieces:?}");
    assert!(pieces.iter().all(|len| *len <= 480_000), "{pieces:?}");
    assert_eq!(pieces.iter().sum::<usize>(), 100 * SECOND);
}

#[test]
fn the_workers_pieces_of_a_long_recording_are_what_they_were() {
    let test = setup(false);
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.manager.piece_limits(), PieceLimits::WORKER);

    test.dictate(100).unwrap();

    let pieces: Vec<usize> = test.worker.runs().iter().map(|(len, _)| *len).collect();
    assert!(pieces.iter().all(|len| *len <= 640_000), "{pieces:?}");
    assert_eq!(pieces.iter().sum::<usize>(), 100 * SECOND);
    assert!(test.runs.runs().is_empty());
}

#[test]
fn a_piece_longer_than_the_helper_takes_goes_to_the_worker_unasked() {
    let test = setup(true);
    test.manager.load_model(&id(ULTRA)).unwrap();
    let mark = test.manager.engine.cancel_mark();

    let decoded = test
        .manager
        .run_batch(
            mark,
            vec![0.0; MAX_RUN_SAMPLES + 1],
            &RunOptions::default(),
            &id(ULTRA),
        )
        .unwrap();

    assert_eq!(decoded.transcript.text, WORKER_TEXT);
    assert!(test.runs.runs().is_empty(), "{:?}", test.runs.runs());
    assert_eq!(test.worker.runs(), vec![(MAX_RUN_SAMPLES + 1, None)]);
    assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
}

#[test]
fn a_run_that_names_its_engine_gets_it_whatever_the_setting_and_the_rule_say() {
    // Sharplight, without the setting, for a model without a row that
    // was never prepared.
    let test = setup(false);
    test.host.not_prepared();
    test.manager.force_engine(Some(Engine::Sharplight));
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

    // The worker, with the setting, for the model of the rule.
    let test = setup(true);
    test.manager.force_engine(Some(Engine::Worker));
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
    assert!(test.runs.loads().is_empty(), "{:?}", test.runs.loads());

    // And the setting and the rule again, once no engine is named.
    test.manager.force_engine(None);
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
}

#[test]
fn a_load_that_names_its_device_and_a_model_without_a_row_stay_with_the_worker() {
    let test = setup(true);

    test.manager
        .load_model_with_device(&id(ULTRA), Some(0))
        .unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));

    test.manager.load_model(&test.other()).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));

    assert!(test.runs.loads().is_empty(), "{:?}", test.runs.loads());
    assert_eq!(
        test.worker.loads(),
        vec![test.file(ULTRA), test.file(OTHER)]
    );
}

#[test]
fn the_cpu_chosen_for_speech_recognition_is_sharplights_too() {
    let mut settings = settings(true);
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

#[test]
fn the_worker_loading_another_model_ends_the_helper_that_held_one() {
    let test = setup(true);
    test.manager.load_model(&id(ULTRA)).unwrap();
    assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));

    test.manager.load_model(&test.other()).unwrap();

    assert_eq!(test.runs.unloads(), 1);
    assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
    assert_eq!(
        test.journal()[2..],
        ["Sharplight lets go", "the worker loads"]
    );
}

// DanyWhere: since its own stream runs in the helper too
// (`danywhere_core::recognition::OWN_STREAM_IN_HELPER`), Parakeet
// Unified reads as streaming there; a model that doesn't stream there
// never does (`tests/own_stream.rs`).
#[test]
fn a_model_sharplight_holds_reads_as_streaming_where_its_own_stream_runs_there() {
    let test = setup(false);
    let unified = id(UNIFIED);
    let streams = |manager: &TranscriptionManager| {
        manager
            .model_manager
            .get_model_info(&unified)
            .unwrap()
            .supports_streaming
    };
    assert!(streams(&test.manager), "the catalog says it streams");

    test.manager.force_engine(Some(Engine::Sharplight));
    test.manager.load_model(&unified).unwrap();

    let info = test.manager.loaded_info().unwrap();
    assert!(info.capabilities.supports_streaming);
    assert!(!info.supports_long_form && !info.supports_vocabulary);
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

/// German dictations with the model whose id begins with `prefix`, the
/// user's word list and no setting on.
fn settings_with_words(prefix: &str) -> AppSettings {
    let mut settings = settings(false);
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

/// German dictations with the model whose id begins with `prefix`, the
/// user's word list and the two settings as said.
fn settings_with_switches(prefix: &str, measured: bool, whisper: bool) -> AppSettings {
    let mut settings = settings_with_words(prefix);
    settings.recognition_through_sharplight = measured;
    settings.whisper_through_sharplight = whisper;
    settings
}

// A DanyWhere server as the model's third holder.

// DanyWhere: what History says of a text a DanyWhere server had to do
// with (`danywhere_core::history_versions::VersionStep::server`).

use danywhere_core::history_versions::{ServerPart, StepServer};
use danywhere_core::speech_server::testing::SERVER_NAME;

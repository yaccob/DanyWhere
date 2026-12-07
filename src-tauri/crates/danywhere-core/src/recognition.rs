//! DanyWhere: which engine recognizes a recording's speech once it has
//! ended. Every model runs in the transcription worker (transcribe.cpp,
//! `danywhere_transcription::engine_supervisor`). With the setting
//! `recognition_through_sharplight` the helper `danywhere-live-host` on
//! Sharplight holds a dictation's model instead, where a row of
//! [`SHARPLIGHT_RECOGNIZES`] says it is at least as good there.
//!
//! This module decides ([`SharplightRecognition::engine_for`]), says why
//! Sharplight can't take a model now ([`Unavailable`]) and holds the port
//! for whole recordings ([`RunEngine`]), beside the port for streams
//! ([`crate::speech_engine`]): the transcription worker's `Load` and `Run`.
//!
//! Only one engine holds a model at a time, so the memory a dictation needs
//! doesn't grow. The way back is silent: a model Sharplight can't take is
//! loaded by the worker as it always was, and a run that fails there is run
//! again by the worker with the same audio
//! (`danywhere_transcription::transcription`). A cancel is no failure.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;

/// The engine that holds a dictation's model and runs its recordings. The
/// settings and a run without a window name it (`worker`, `sharplight`,
/// `server`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Engine {
    /// The transcription worker (transcribe.cpp).
    Worker,
    /// The helper `danywhere-live-host` on Sharplight.
    Sharplight,
    /// A DanyWhere server the app holds a session with
    /// ([`crate::speech_server`]); this computer loads nothing meanwhile.
    Server,
}

/// The system and processor a build runs on, as `std::env::consts` names
/// them (`macos`, `aarch64`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Computer {
    pub os: &'static str,
    pub arch: &'static str,
}

impl Computer {
    /// The one this build is for.
    pub fn this() -> Self {
        Self {
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
        }
    }
}

/// One row of [`SHARPLIGHT_RECOGNIZES`]: a model of the catalog, by its
/// catalog id, on one kind of computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub model: &'static str,
    pub computer: Computer,
}

/// Where Sharplight recognizes a recording: only what was measured to be at
/// least as fast with the same texts (sidecar note
/// `qa/2026-12-07_0138_auftrag-stufe-2-erkennung-ueber-sharplight.md`).
///
/// - Parakeet Ultra on Apple silicon: 35 to 44 % faster on Metal, 84 to
///   90 % of the worker's time on the CPU.
///
/// Not here, each for its reason: Parakeet Unified (its stream writes the
/// inserted text, which needs the stream in Sharplight too), Canary
/// (Sharplight loses words where it joins the pieces of a long recording),
/// Whisper (slower on Apple's M1 to M4), and everything on Windows and Linux
/// (slower on the CPU, never measured on a GPU).
pub const SHARPLIGHT_RECOGNIZES: [Row; 1] = [Row {
    model: "parakeet-ultra",
    computer: Computer {
        os: "macos",
        arch: "aarch64",
    },
}];

/// Whether [`SHARPLIGHT_RECOGNIZES`] has a row for the catalog's model
/// `catalog_id` on `computer`. A model that isn't the catalog's (`None`: a
/// file the user put into the models folder) has none.
pub fn has_row(catalog_id: Option<&str>, computer: Computer) -> bool {
    catalog_id.is_some_and(|id| {
        SHARPLIGHT_RECOGNIZES
            .iter()
            .any(|row| row.model == id && row.computer == computer)
    })
}

/// A model the helper is prepared for ahead of any dictation: a row's, on
/// the computer it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedModel {
    /// Names the preparation's marker among the helper's.
    pub key: String,
    /// The model's id in the app (the catalog's default file of it).
    pub model_id: &'static str,
}

/// The marker's name of the catalog's model `catalog_id` among the helper's
/// preparations.
pub fn prepared_key(catalog_id: &str) -> String {
    format!("recognition-{catalog_id}")
}

/// The models of [`SHARPLIGHT_RECOGNIZES`] on `computer`, for the helper's
/// preparation in the background: Sharplight takes a model only once the
/// helper has run with it here ([`Unavailable::NotPrepared`]).
pub fn models_to_prepare(computer: Computer) -> Vec<PreparedModel> {
    SHARPLIGHT_RECOGNIZES
        .iter()
        .filter(|row| row.computer == computer)
        .filter_map(|row| {
            Some(PreparedModel {
                key: prepared_key(row.model),
                model_id: crate::catalog::app_model_id(row.model)?,
            })
        })
        .collect()
}

/// What decides the engine of one load.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    /// The setting `recognition_through_sharplight`.
    Setting(bool),
    /// One run without a window names its engine (`--engine`), for
    /// measuring: neither the setting nor the table counts, nor whether
    /// Sharplight is prepared for the model.
    Forced(Engine),
}

/// Why Sharplight doesn't take a model now. The settings say so under the
/// switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Unavailable {
    /// This computer doesn't run the helper: an Intel Mac, or a processor
    /// without the instructions the helper is built for.
    NotThisComputer,
    /// This build has no helper.
    NoHelper,
    /// The model has no row for this computer ([`SHARPLIGHT_RECOGNIZES`]).
    OtherModel,
    /// The helper hasn't run with this model on this system yet: its first
    /// start compiles for a quarter of a minute, which no dictation should
    /// wait for. A preparation in the background does it.
    NotPrepared,
    /// The helper keeps failing to start, to load or to run.
    Failing,
}

/// What Sharplight's recognition needs of the computer and the app.
pub trait RecognitionHost: Send + Sync {
    /// The computer this build runs on, for the table.
    fn computer(&self) -> Computer;
    /// Whether this computer runs the helper (not an Intel Mac, a processor
    /// with the instructions it is built for).
    fn runs_here(&self) -> bool;
    /// Whether this build has the helper.
    fn has_helper(&self) -> bool;
    /// Whether the helper has run with `model` on this system before, so
    /// that loading it takes a second and not a quarter of a minute.
    fn prepared(&self, model: &Path) -> bool;
}

/// What a model is loaded with (the worker's `Load`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadRequest {
    pub model: PathBuf,
    /// The user chose the CPU for speech recognition; else the engine takes
    /// its system's GPU, and the CPU where that has no device.
    pub cpu_only: bool,
}

/// What an engine loaded a model on (the worker's `Loaded`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Loaded {
    /// The compute backend, as the engine names it (`metal`, `cpu`).
    pub provider: String,
    /// The device's label.
    pub device: String,
}

/// What a whole recording is run with (the worker's `Run`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunRequest {
    /// The language spoken, as the model names it; `None` leaves it to the
    /// model.
    pub language: Option<String>,
}

/// A whole recording's text (the worker's `Transcript`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunText {
    pub text: String,
    /// The language the model detected, when it reports one.
    pub language: Option<String>,
}

/// How a run ended without a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// [`RunEngine::cancel`] stopped it. No failure: nothing runs it again.
    Cancelled,
    /// The engine failed, ended or took too long. The worker runs the same
    /// audio.
    Failed(String),
}

/// A speech engine in a process of its own that runs whole recordings.
pub trait RunEngine: Send + Sync {
    /// `Load`: starts the engine's process unless it runs, has it load the
    /// model unless it holds it, and waits until it is loaded, `limit` at
    /// most. `Err` says why it isn't: the process didn't start, refused the
    /// model or didn't answer in time.
    fn load(&self, request: &LoadRequest, limit: Duration) -> Result<Loaded, String>;

    /// `Run`: transcribes `pcm` (16 kHz mono) with the loaded model and
    /// waits for its text, `limit` at most. A process that ended since the
    /// load (a cancel) is started again first.
    fn run(&self, pcm: &[f32], request: &RunRequest, limit: Duration) -> Result<RunText, RunError>;

    /// Stops the run in progress by ending the process, as a cancel ends
    /// the worker; the run reports [`RunError::Cancelled`]. Nothing to stop
    /// is nothing done.
    fn cancel(&self);

    /// Lets the model go and ends the process.
    fn unload(&self);

    /// Whether the engine keeps failing: asking it again would only make a
    /// dictation wait for nothing. It says so until the app ends.
    fn failing(&self) -> bool;
}

/// Sharplight's recognition of whole recordings: its engine, and what says
/// whether it takes a model.
pub struct SharplightRecognition {
    engine: Arc<dyn RunEngine>,
    host: Arc<dyn RecognitionHost>,
}

impl SharplightRecognition {
    /// The recognition that holds its model in `engine`, on what `host`
    /// says of the computer and the app. Nothing starts before the first
    /// model it takes.
    pub fn new(engine: Arc<dyn RunEngine>, host: Arc<dyn RecognitionHost>) -> Self {
        Self { engine, host }
    }

    /// The engine itself, for the transcription to load and run with.
    pub fn engine(&self) -> &dyn RunEngine {
        self.engine.as_ref()
    }

    /// Whether Sharplight takes the model at `model`, the catalog's
    /// `catalog_id`, now; else why not. Cheap, and it starts nothing: every
    /// load asks. In the order a user can do something about it: nothing
    /// on another computer or build, another model, waiting for the
    /// preparation.
    ///
    /// `forced` (one run names its engine) leaves out the table and the
    /// preparation: the run is there to measure what they don't admit yet.
    pub fn ready(
        &self,
        catalog_id: Option<&str>,
        model: &Path,
        forced: bool,
    ) -> Result<(), Unavailable> {
        if !self.host.runs_here() {
            return Err(Unavailable::NotThisComputer);
        }
        if !self.host.has_helper() {
            return Err(Unavailable::NoHelper);
        }
        if !forced {
            if !has_row(catalog_id, self.host.computer()) {
                return Err(Unavailable::OtherModel);
            }
            if !self.host.prepared(model) {
                return Err(Unavailable::NotPrepared);
            }
        }
        if self.engine.failing() {
            return Err(Unavailable::Failing);
        }
        Ok(())
    }

    /// The engine that loads the model at `model`, the catalog's
    /// `catalog_id`. `pinned_device`: the load names its compute device
    /// (`--device-index`), which only the worker knows.
    ///
    /// Sharplight only where everything holds; whatever is missing leaves
    /// the load as it was without the setting.
    pub fn engine_for(
        &self,
        wish: Wish,
        catalog_id: Option<&str>,
        model: &Path,
        pinned_device: bool,
    ) -> Engine {
        let forced = match wish {
            // A run that names the server and doesn't get it is the
            // worker's: it measures the server, not Sharplight.
            Wish::Setting(false) | Wish::Forced(Engine::Worker | Engine::Server) => {
                return Engine::Worker
            }
            Wish::Setting(true) => false,
            Wish::Forced(Engine::Sharplight) => true,
        };
        if pinned_device {
            return Engine::Worker;
        }
        match self.ready(catalog_id, model, forced) {
            Ok(()) => Engine::Sharplight,
            Err(_) => Engine::Worker,
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::{
        Computer, LoadRequest, Loaded, RecognitionHost, RunEngine, RunError, RunRequest, RunText,
    };
    use std::collections::VecDeque;
    use std::path::Path;
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::time::Duration;

    #[derive(Default)]
    struct Seen {
        loads: Vec<LoadRequest>,
        /// The samples and the request of every run, in order.
        runs: Vec<(usize, RunRequest)>,
        cancels: usize,
        unloads: usize,
        /// What the next loads and runs answer; without one a load
        /// succeeds and a run gives [`RecordingRuns::TEXT`].
        load_answers: VecDeque<Result<Loaded, String>>,
        run_answers: VecDeque<Result<RunText, RunError>>,
        failing: bool,
    }

    /// A run engine that keeps what it was asked and answers what a test
    /// told it to.
    #[derive(Clone, Default)]
    pub struct RecordingRuns(Arc<Mutex<Seen>>);

    impl RecordingRuns {
        /// What a run answers unless a test said otherwise.
        pub const TEXT: &'static str = "from Sharplight";

        fn seen(&self) -> MutexGuard<'_, Seen> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// Every load, in order.
        pub fn loads(&self) -> Vec<LoadRequest> {
            self.seen().loads.clone()
        }

        /// The samples and the request of every run, in order.
        pub fn runs(&self) -> Vec<(usize, RunRequest)> {
            self.seen().runs.clone()
        }

        /// How often a run was cancelled.
        pub fn cancels(&self) -> usize {
            self.seen().cancels
        }

        /// How often the model was let go.
        pub fn unloads(&self) -> usize {
            self.seen().unloads
        }

        /// The next load not answered yet answers `answer`.
        pub fn answer_load(&self, answer: Result<Loaded, String>) {
            self.seen().load_answers.push_back(answer);
        }

        /// The next run not answered yet answers `answer`.
        pub fn answer_run(&self, answer: Result<RunText, RunError>) {
            self.seen().run_answers.push_back(answer);
        }

        /// From now on the engine says it keeps failing.
        pub fn fail(&self) {
            self.seen().failing = true;
        }
    }

    impl RunEngine for RecordingRuns {
        fn load(&self, request: &LoadRequest, _limit: Duration) -> Result<Loaded, String> {
            let mut seen = self.seen();
            seen.loads.push(request.clone());
            seen.load_answers.pop_front().unwrap_or_else(|| {
                Ok(Loaded {
                    provider: "fake".to_string(),
                    device: "a test".to_string(),
                })
            })
        }

        fn run(
            &self,
            pcm: &[f32],
            request: &RunRequest,
            _limit: Duration,
        ) -> Result<RunText, RunError> {
            let mut seen = self.seen();
            seen.runs.push((pcm.len(), request.clone()));
            seen.run_answers.pop_front().unwrap_or_else(|| {
                Ok(RunText {
                    text: Self::TEXT.to_string(),
                    language: None,
                })
            })
        }

        fn cancel(&self) {
            self.seen().cancels += 1;
        }

        fn unload(&self) {
            self.seen().unloads += 1;
        }

        fn failing(&self) -> bool {
            self.seen().failing
        }
    }

    struct Facts {
        computer: Computer,
        runs_here: bool,
        has_helper: bool,
        prepared: bool,
    }

    /// A computer and an app with everything Sharplight's recognition
    /// needs, an Apple silicon Mac, until a test takes something away.
    #[derive(Clone)]
    pub struct FakeHost(Arc<Mutex<Facts>>);

    impl Default for FakeHost {
        fn default() -> Self {
            Self(Arc::new(Mutex::new(Facts {
                computer: Computer {
                    os: "macos",
                    arch: "aarch64",
                },
                runs_here: true,
                has_helper: true,
                prepared: true,
            })))
        }
    }

    impl FakeHost {
        fn facts(&self) -> MutexGuard<'_, Facts> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// The build is for `os` on `arch`.
        pub fn on(&self, os: &'static str, arch: &'static str) {
            self.facts().computer = Computer { os, arch };
        }

        /// This computer doesn't run the helper.
        pub fn on_another_computer(&self) {
            self.facts().runs_here = false;
        }

        /// This build has no helper.
        pub fn without_helper(&self) {
            self.facts().has_helper = false;
        }

        /// The helper hasn't run with the model here yet.
        pub fn not_prepared(&self) {
            self.facts().prepared = false;
        }

        /// The preparation has run.
        pub fn prepared_now(&self) {
            self.facts().prepared = true;
        }
    }

    impl RecognitionHost for FakeHost {
        fn computer(&self) -> Computer {
            self.facts().computer
        }

        fn runs_here(&self) -> bool {
            self.facts().runs_here
        }

        fn has_helper(&self) -> bool {
            self.facts().has_helper
        }

        fn prepared(&self, _model: &Path) -> bool {
            self.facts().prepared
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{FakeHost, RecordingRuns};
    use super::*;

    const ULTRA: Option<&str> = Some("parakeet-ultra");
    const MODEL: &str = "/models/parakeet-ultra-Q8_0.gguf";

    fn recognition() -> (SharplightRecognition, RecordingRuns, FakeHost) {
        let engine = RecordingRuns::default();
        let host = FakeHost::default();
        let recognition =
            SharplightRecognition::new(Arc::new(engine.clone()), Arc::new(host.clone()));
        (recognition, engine, host)
    }

    fn engine_for(recognition: &SharplightRecognition, wish: Wish, model: Option<&str>) -> Engine {
        recognition.engine_for(wish, model, Path::new(MODEL), false)
    }

    #[test]
    fn the_table_holds_only_what_was_measured() {
        // A new row needs its measurement: this test is the place that
        // asks for it.
        assert_eq!(
            SHARPLIGHT_RECOGNIZES,
            [Row {
                model: "parakeet-ultra",
                computer: Computer {
                    os: "macos",
                    arch: "aarch64"
                }
            }]
        );
    }

    #[test]
    fn with_the_setting_sharplight_takes_a_model_of_the_table_on_its_computer() {
        let (recognition, engine, _host) = recognition();
        assert_eq!(
            engine_for(&recognition, Wish::Setting(true), ULTRA),
            Engine::Sharplight
        );
        assert_eq!(recognition.ready(ULTRA, Path::new(MODEL), false), Ok(()));
        // Asking starts nothing.
        assert!(engine.loads().is_empty());
    }

    #[test]
    fn without_the_setting_every_model_stays_with_the_worker() {
        let (recognition, engine, _host) = recognition();
        assert_eq!(
            engine_for(&recognition, Wish::Setting(false), ULTRA),
            Engine::Worker
        );
        assert!(engine.loads().is_empty());
    }

    #[test]
    fn a_model_without_a_row_stays_with_the_worker() {
        let (recognition, _engine, _host) = recognition();
        for model in [
            Some("parakeet-unified-en-0.6b"),
            Some("canary-1b-v2"),
            Some("canary-180m-flash"),
            Some("whisper-large-v3-turbo"),
            Some("whisper-small"),
            Some("nemotron-3.5-asr-streaming-0.6b"),
            // A file of the user's own, which the catalog doesn't know.
            None,
        ] {
            assert_eq!(
                engine_for(&recognition, Wish::Setting(true), model),
                Engine::Worker,
                "{model:?}"
            );
            assert_eq!(
                recognition.ready(model, Path::new(MODEL), false),
                Err(Unavailable::OtherModel),
                "{model:?}"
            );
        }
    }

    #[test]
    fn on_another_system_the_tables_model_stays_with_the_worker() {
        for (os, arch) in [
            ("macos", "x86_64"),
            ("windows", "x86_64"),
            ("windows", "aarch64"),
            ("linux", "x86_64"),
            ("linux", "aarch64"),
        ] {
            let (recognition, _engine, host) = recognition();
            host.on(os, arch);
            assert_eq!(
                engine_for(&recognition, Wish::Setting(true), ULTRA),
                Engine::Worker,
                "{os} {arch}"
            );
        }
    }

    #[test]
    fn what_is_missing_is_said_first_what_the_user_cannot_change() {
        let (recognition, engine, host) = recognition();
        let ready = |model: Option<&str>| recognition.ready(model, Path::new(MODEL), false);

        engine.fail();
        assert_eq!(ready(ULTRA), Err(Unavailable::Failing));
        host.not_prepared();
        assert_eq!(ready(ULTRA), Err(Unavailable::NotPrepared));
        assert_eq!(ready(Some("whisper-small")), Err(Unavailable::OtherModel));
        host.without_helper();
        assert_eq!(ready(Some("whisper-small")), Err(Unavailable::NoHelper));
        host.on_another_computer();
        assert_eq!(ready(ULTRA), Err(Unavailable::NotThisComputer));
        // Whatever is missing, the model is loaded as without the setting.
        assert_eq!(
            engine_for(&recognition, Wish::Setting(true), ULTRA),
            Engine::Worker
        );
    }

    #[test]
    fn once_prepared_sharplight_takes_the_model() {
        let (recognition, _engine, host) = recognition();
        host.not_prepared();
        assert_eq!(
            engine_for(&recognition, Wish::Setting(true), ULTRA),
            Engine::Worker
        );
        host.prepared_now();
        assert_eq!(
            engine_for(&recognition, Wish::Setting(true), ULTRA),
            Engine::Sharplight
        );
    }

    #[test]
    fn a_load_that_names_its_device_stays_with_the_worker() {
        let (recognition, _engine, _host) = recognition();
        assert_eq!(
            recognition.engine_for(Wish::Setting(true), ULTRA, Path::new(MODEL), true),
            Engine::Worker
        );
        assert_eq!(
            recognition.engine_for(
                Wish::Forced(Engine::Sharplight),
                ULTRA,
                Path::new(MODEL),
                true
            ),
            Engine::Worker
        );
    }

    #[test]
    fn a_run_that_names_sharplight_gets_it_for_any_model_prepared_or_not() {
        let (recognition, _engine, host) = recognition();
        host.not_prepared();
        for model in [Some("canary-1b-v2"), ULTRA, None] {
            assert_eq!(
                engine_for(&recognition, Wish::Forced(Engine::Sharplight), model),
                Engine::Sharplight,
                "{model:?}"
            );
        }
    }

    #[test]
    fn a_run_that_names_sharplight_still_needs_a_helper_that_runs_here() {
        let (recognition, engine, host) = recognition();
        engine.fail();
        assert_eq!(
            engine_for(&recognition, Wish::Forced(Engine::Sharplight), ULTRA),
            Engine::Worker
        );
        let (recognition, _engine, host_without) = self::recognition();
        host_without.without_helper();
        assert_eq!(
            engine_for(&recognition, Wish::Forced(Engine::Sharplight), ULTRA),
            Engine::Worker
        );
        drop(host);
    }

    #[test]
    fn a_run_that_names_the_worker_gets_it_whatever_the_table_says() {
        let (recognition, _engine, _host) = recognition();
        assert_eq!(
            engine_for(&recognition, Wish::Forced(Engine::Worker), ULTRA),
            Engine::Worker
        );
    }

    #[test]
    fn a_run_that_names_the_server_is_none_of_sharplights() {
        let (recognition, engine, _host) = recognition();
        assert_eq!(
            engine_for(&recognition, Wish::Forced(Engine::Server), ULTRA),
            Engine::Worker
        );
        assert!(engine.loads().is_empty());
    }

    #[test]
    fn the_engine_is_named_in_snake_case() {
        let named = |engine: Engine| serde_json::to_value(engine).unwrap();
        assert_eq!(named(Engine::Worker), "worker");
        assert_eq!(named(Engine::Sharplight), "sharplight");
        assert_eq!(named(Engine::Server), "server");
        assert_eq!(
            serde_json::from_str::<Engine>("\"sharplight\"").ok(),
            Some(Engine::Sharplight)
        );
    }

    #[test]
    fn the_tables_models_are_prepared_on_their_computer_only() {
        let apple = Computer {
            os: "macos",
            arch: "aarch64",
        };
        assert_eq!(
            models_to_prepare(apple),
            vec![PreparedModel {
                key: "recognition-parakeet-ultra".to_string(),
                model_id: "handy-computer/parakeet-ultra-gguf/parakeet-ultra-Q8_0.gguf",
            }]
        );
        for (os, arch) in [
            ("macos", "x86_64"),
            ("windows", "x86_64"),
            ("linux", "aarch64"),
        ] {
            assert_eq!(models_to_prepare(Computer { os, arch }), Vec::new());
        }
        // One marker per model: the key names it.
        assert_eq!(prepared_key("parakeet-ultra"), "recognition-parakeet-ultra");
    }

    #[test]
    fn the_reason_goes_to_the_frontend_in_snake_case() {
        let named = |reason: Unavailable| serde_json::to_value(reason).unwrap();
        assert_eq!(named(Unavailable::NotThisComputer), "not_this_computer");
        assert_eq!(named(Unavailable::NoHelper), "no_helper");
        assert_eq!(named(Unavailable::OtherModel), "other_model");
        assert_eq!(named(Unavailable::NotPrepared), "not_prepared");
        assert_eq!(named(Unavailable::Failing), "failing");
    }

    #[test]
    fn the_recording_engine_keeps_what_it_was_asked_and_answers_as_told() {
        let engine = RecordingRuns::default();
        let load = LoadRequest {
            model: PathBuf::from(MODEL),
            cpu_only: false,
        };
        let limit = Duration::from_secs(1);
        engine.answer_load(Err("no device".to_string()));
        assert_eq!(engine.load(&load, limit), Err("no device".to_string()));
        assert!(engine.load(&load, limit).is_ok());

        let german = RunRequest {
            language: Some("de".to_string()),
        };
        engine.answer_run(Err(RunError::Failed("it ended".to_string())));
        assert_eq!(
            engine.run(&[0.0; 320], &german, limit),
            Err(RunError::Failed("it ended".to_string()))
        );
        assert_eq!(
            engine.run(&[0.0; 160], &RunRequest::default(), limit),
            Ok(RunText {
                text: RecordingRuns::TEXT.to_string(),
                language: None
            })
        );
        engine.cancel();
        engine.unload();

        assert_eq!(engine.loads(), vec![load.clone(), load]);
        assert_eq!(
            engine.runs(),
            vec![(320, german), (160, RunRequest::default())]
        );
        assert_eq!(engine.cancels(), 1);
        assert_eq!(engine.unloads(), 1);
    }
}

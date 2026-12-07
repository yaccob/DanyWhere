//! DanyWhere: the dictation's model in one of two engines. Every model runs
//! in the transcription worker (transcribe.cpp). With the setting
//! `recognition_through_sharplight` the helper `danywhere-live-host` on
//! Sharplight holds a model the core's rule names instead and runs its
//! recordings (`danywhere_core::recognition`). Here the manager chooses,
//! loads, runs and lets go:
//!
//! - **One engine holds the model.** The worker lets go of its own and has
//!   exited before the helper loads; a helper that still holds a model ends
//!   before the worker loads.
//! - **The way back is silent.** A model the helper doesn't load is loaded by
//!   the worker as it always was. A run the helper fails is run again by the
//!   worker with the same audio, and so is every run after it until the model
//!   is loaded again. Each leaves one line in the log, and no dictation is
//!   lost.
//! - **A cancel is no failure.** It ends the helper's process as it ends the
//!   worker, the run reports that it was cancelled, and nothing runs it again.
//! - **One at a time, in the order they came.** A load, a run and an unload
//!   of the helper never cut into each other, as the worker's queue sees to
//!   for the worker: an unload asked for during a run waits for it instead of
//!   ending its process.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::thread;
use std::time::Duration;

use danywhere_core::decode_policy::{piece_limits, PieceLimits};
use danywhere_core::model_spec::ModelInfo;
use danywhere_core::recognition::{
    Engine, LoadRequest, Loaded, RunError, RunRequest, SharplightRecognition, Unavailable, Wish,
};
use log::warn;
use serde::Serialize;
use specta::Type;
use transcribe_cpp::{Backend, Capabilities, RunOptions, Transcript};

use super::TranscriptionManager;
use crate::engine_supervisor::{
    run_deadline, CancelMark, Decoded, EngineError, EngineSupervisor, LoadSpec, LoadedInfo,
    Unloading,
};

/// How long the helper may take to load a model: the worker's own limit for a
/// load. A first start that compiles its kernels stays far below it, and the
/// rule admits a model only once that is done ahead of any dictation.
const LOAD_LIMIT: Duration = Duration::from_secs(180);

/// The longest piece the helper is asked to run: nine minutes of 16 kHz
/// audio. It ends its process on a frame of ten minutes or more, header
/// included, so a longer piece (only a recording whose profile cuts nothing)
/// goes to the worker without asking.
const MAX_RUN_SAMPLES: usize = 16_000 * 60 * 9;

/// The transcription worker's side of a model: what the manager asks of the
/// [`EngineSupervisor`] to load, hold, let go of and run it. A trait so that
/// the way back from Sharplight (the worker loads the model and runs the same
/// audio) is tested without a worker process; the app's is the supervisor
/// itself, each call passed on unchanged.
pub(super) trait WorkerEngine: Send + Sync {
    /// [`EngineSupervisor::load`].
    fn load(&self, spec: LoadSpec) -> Result<LoadedInfo, EngineError>;
    /// [`EngineSupervisor::loaded`].
    fn loaded(&self) -> Option<LoadedInfo>;
    /// [`EngineSupervisor::unload`].
    fn unload(&self) -> Unloading;
    /// [`EngineSupervisor::transcribe_since`].
    fn transcribe_since(
        &self,
        mark: CancelMark,
        pcm: Vec<f32>,
        run: RunOptions,
    ) -> Result<Decoded, EngineError>;
}

impl WorkerEngine for EngineSupervisor {
    fn load(&self, spec: LoadSpec) -> Result<LoadedInfo, EngineError> {
        EngineSupervisor::load(self, spec)
    }

    fn loaded(&self) -> Option<LoadedInfo> {
        EngineSupervisor::loaded(self)
    }

    fn unload(&self) -> Unloading {
        EngineSupervisor::unload(self)
    }

    fn transcribe_since(
        &self,
        mark: CancelMark,
        pcm: Vec<f32>,
        run: RunOptions,
    ) -> Result<Decoded, EngineError> {
        EngineSupervisor::transcribe_since(self, mark, pcm, run)
    }
}

/// A model in the helper: what it reads as while it is loaded there, and what
/// the worker loads when a run sends it back.
#[derive(Clone)]
struct Held {
    info: LoadedInfo,
    spec: LoadSpec,
}

/// What Sharplight holds for the manager, and whose turn it is to ask it.
#[derive(Default)]
pub(super) struct SharplightSide {
    /// The model the helper holds; `None` while the worker holds the model,
    /// or nobody.
    held: Mutex<Option<Held>>,
    /// The engine one run without a window names for its loads (`--engine`).
    forced: Mutex<Option<Engine>>,
    /// Held for each load, run and unload of the helper: they come one at a
    /// time, in the order they were asked for.
    turn: Mutex<()>,
    /// Counts the loads. An unload that had to wait for its turn leaves the
    /// helper alone when a load came since it was asked for: that load
    /// brought a model of its own.
    loads: AtomicU64,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An unload of both engines under way ([`TranscriptionManager::let_go`]).
/// The model reads as unloaded already; dropping this waits for nothing.
pub(super) struct LettingGo {
    worker: Unloading,
    /// The helper's unload, where it had to wait for a load or run.
    helper: Option<thread::JoinHandle<()>>,
}

impl LettingGo {
    /// Waits until the worker has exited and the helper is let go, which
    /// frees all of the model's memory (e.g. before its file is deleted).
    pub(super) fn wait(self) {
        self.worker.wait();
        if let Some(helper) = self.helper {
            let _ = helper.join();
        }
    }
}

/// What the settings say under the switch `recognition_through_sharplight`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Type)]
pub struct RecognitionState {
    /// The model it is about: the loaded one, else the selected one.
    pub model_id: String,
    /// Why Sharplight wouldn't take that model now, were the setting on;
    /// `None` when it would.
    pub unavailable: Option<Unavailable>,
    /// The engine that holds a model now; `None` while none is loaded.
    pub holding: Option<Engine>,
}

impl TranscriptionManager {
    /// What the settings say under the switch: about the loaded model, or,
    /// while none is loaded, about `selected` (the stored choice).
    pub fn recognition_state(&self, selected: &str) -> RecognitionState {
        let model_id = self
            .get_current_model()
            .unwrap_or_else(|| selected.to_string());
        RecognitionState {
            unavailable: self.sharplight_unavailable(&model_id),
            holding: self.holding_engine(),
            model_id,
        }
    }

    /// The loaded model, whichever engine holds it. A snapshot; never waits.
    pub(super) fn loaded_info(&self) -> Option<LoadedInfo> {
        if let Some(held) = lock(&self.sharplight.held).as_ref() {
            return Some(held.info.clone());
        }
        self.worker.loaded()
    }

    /// Names the engine of the loads that follow, whatever the setting and
    /// the rule say, or with `None` leaves it to them again: for one run
    /// without a window that measures an engine (`--engine`). A model loaded
    /// before stays where it is.
    pub fn force_engine(&self, engine: Option<Engine>) {
        *lock(&self.sharplight.forced) = engine;
    }

    /// The engine that holds the model now; `None` while no model is loaded.
    /// After a run Sharplight failed it is the worker.
    pub fn holding_engine(&self) -> Option<Engine> {
        if lock(&self.sharplight.held).is_some() {
            return Some(Engine::Sharplight);
        }
        self.worker.loaded().map(|_| Engine::Worker)
    }

    /// Why Sharplight wouldn't take the model `model_id` now, were the
    /// setting on; `None` when it would. For the line under the setting.
    pub fn sharplight_unavailable(&self, model_id: &str) -> Option<Unavailable> {
        let Some(recognition) = &self.host.recognition else {
            return Some(Unavailable::NoHelper);
        };
        // A model that isn't downloaded has no file the helper was prepared
        // for.
        let path = self
            .model_manager
            .get_model_path(model_id)
            .unwrap_or_default();
        recognition
            .ready(danywhere_core::catalog::catalog_id(model_id), &path, false)
            .err()
    }

    /// How long the pieces of a long recording are for the engine that holds
    /// the model.
    pub(super) fn piece_limits(&self) -> PieceLimits {
        piece_limits(if lock(&self.sharplight.held).is_some() {
            Engine::Sharplight
        } else {
            Engine::Worker
        })
    }

    /// Loads `spec`, the file of the model `model_id`, in Sharplight where
    /// the rule says so and the helper does it, else in the worker; says
    /// which. `pinned`: the load names its compute device, which only the
    /// worker knows.
    pub(super) fn load_in_either(
        &self,
        model_id: &str,
        model: &ModelInfo,
        spec: LoadSpec,
        pinned: bool,
    ) -> Result<(LoadedInfo, Engine), EngineError> {
        {
            let _turn = lock(&self.sharplight.turn);
            self.sharplight.loads.fetch_add(1, Ordering::SeqCst);
            if let Some(info) = self.load_in_sharplight(model_id, model, &spec, pinned) {
                return Ok((info, Engine::Sharplight));
            }
            // The worker loads: a helper that still holds a model, an older
            // one, lets it go first.
            if lock(&self.sharplight.held).take().is_some() {
                if let Some(recognition) = &self.host.recognition {
                    recognition.engine().unload();
                }
            }
        }
        self.worker.load(spec).map(|info| (info, Engine::Worker))
    }

    /// The helper's part of a load, in its turn: `None` when the rule leaves
    /// the model with the worker or the helper didn't load it.
    fn load_in_sharplight(
        &self,
        model_id: &str,
        model: &ModelInfo,
        spec: &LoadSpec,
        pinned: bool,
    ) -> Option<LoadedInfo> {
        let recognition = self.host.recognition.as_ref()?;
        let wish = match *lock(&self.sharplight.forced) {
            Some(engine) => Wish::Forced(engine),
            None => Wish::Setting(self.stored_settings().recognition_through_sharplight),
        };
        let catalog_id = danywhere_core::catalog::catalog_id(model_id);
        if recognition.engine_for(wish, catalog_id, &spec.path, pinned) != Engine::Sharplight {
            return None;
        }
        // Only one engine holds a model: the worker's has gone before the
        // helper loads.
        self.worker.unload().wait();
        let request = LoadRequest {
            model: spec.path.clone(),
            cpu_only: spec.backend == Backend::Cpu,
        };
        match recognition.engine().load(&request, LOAD_LIMIT) {
            Ok(loaded) => {
                let info = sharplight_info(catalog_id, model, &loaded);
                *lock(&self.sharplight.held) = Some(Held {
                    info: info.clone(),
                    spec: spec.clone(),
                });
                Some(info)
            }
            Err(reason) => {
                warn!(
                    "Sharplight didn't load the model '{model_id}' ({reason}); \
                     the transcription worker loads it"
                );
                None
            }
        }
    }

    /// One run of a transcription that began at `mark`, by the engine that
    /// holds the model. A run Sharplight fails is the worker's from then on:
    /// it loads the model and runs the same audio.
    pub(super) fn run_piece(
        &self,
        mark: CancelMark,
        pcm: Vec<f32>,
        run: &RunOptions,
    ) -> Result<Decoded, EngineError> {
        let Some(recognition) = &self.host.recognition else {
            return self.worker.transcribe_since(mark, pcm, run.clone());
        };
        if lock(&self.sharplight.held).is_none() {
            return self.worker.transcribe_since(mark, pcm, run.clone());
        }
        let _turn = lock(&self.sharplight.turn);
        // Let go of, or given back to the worker, while this run waited.
        let Some(held) = lock(&self.sharplight.held).clone() else {
            return self.worker.transcribe_since(mark, pcm, run.clone());
        };
        if self.engine.cancelled_since(mark) {
            return Err(EngineError::Cancelled);
        }
        let seconds = pcm.len() as f64 / 16_000.0;
        let reason = if pcm.len() > MAX_RUN_SAMPLES {
            "more audio in one piece than the helper takes".to_string()
        } else {
            let request = RunRequest {
                language: run.language.clone(),
            };
            let limit = run_deadline(held.info.on_gpu, pcm.len());
            match recognition.engine().run(&pcm, &request, limit) {
                Ok(text) => {
                    // A cancel that came too late to stop the run still
                    // drops its text, as it stops the runs after it.
                    if self.engine.cancelled_since(mark) {
                        return Err(EngineError::Cancelled);
                    }
                    return Ok(Decoded {
                        transcript: Transcript {
                            text: text.text,
                            language: text.language,
                            ..Default::default()
                        },
                        cut_short: None,
                    });
                }
                Err(RunError::Cancelled) => return Err(EngineError::Cancelled),
                Err(RunError::Failed(reason)) => reason,
            }
        };
        if self.engine.cancelled_since(mark) {
            return Err(EngineError::Cancelled);
        }
        warn!(
            "Sharplight didn't run {seconds:.1} s of audio ({reason}); \
             the transcription worker takes the model and runs the same audio"
        );
        *lock(&self.sharplight.held) = None;
        recognition.engine().unload();
        self.worker.load(held.spec)?;
        self.worker.transcribe_since(mark, pcm, run.clone())
    }

    /// The engines' part of an unload: the model reads as unloaded at once,
    /// in whichever engine it was. Never waits.
    pub(super) fn let_go(&self) -> LettingGo {
        let worker = self.worker.unload();
        let held = lock(&self.sharplight.held).take().is_some();
        let helper = self
            .host
            .recognition
            .as_ref()
            .and_then(|recognition| self.let_helper_go(recognition, held));
        LettingGo { worker, helper }
    }

    /// Lets the helper go of its model now, or, while a load or run of it is
    /// under way, once that is done (`held`: it held the model when the
    /// unload was asked for).
    fn let_helper_go(
        &self,
        recognition: &Arc<SharplightRecognition>,
        held: bool,
    ) -> Option<thread::JoinHandle<()>> {
        let turn = match self.sharplight.turn.try_lock() {
            Ok(turn) => Some(turn),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        };
        let Some(_turn) = turn else {
            let recognition = Arc::clone(recognition);
            let side = Arc::clone(&self.sharplight);
            let asked_at = side.loads.load(Ordering::SeqCst);
            return Some(thread::spawn(move || {
                let _turn = lock(&side.turn);
                // A load asked for after this unload brought its own model;
                // one that was under way has its model let go.
                if side.loads.load(Ordering::SeqCst) == asked_at {
                    *lock(&side.held) = None;
                    recognition.engine().unload();
                }
            }));
        };
        // Nothing of the helper's is under way.
        if held {
            recognition.engine().unload();
        }
        None
    }

    /// The helper's part of a cancel: ends its process if a run waits for
    /// it, which then reports that it was cancelled.
    pub(super) fn cancel_helper(&self) {
        if let Some(recognition) = &self.host.recognition {
            recognition.engine().cancel();
        }
    }
}

/// What a model reads as while the helper holds it: what the models'
/// registry says of it (`model`), on what the helper loaded it (`loaded`).
///
/// Never as streaming, whatever the registry says: a stream would go to the
/// worker, which holds nothing. Nor as taking a word list or translating:
/// the helper's run takes a language and nothing else.
fn sharplight_info(catalog_id: Option<&str>, model: &ModelInfo, loaded: &Loaded) -> LoadedInfo {
    LoadedInfo {
        // From the catalog: its family as the architecture, as the worker
        // reports it, and its id as the variant. The worker reads the
        // variant from the file and may name it otherwise (Parakeet Ultra:
        // `tdt-0.6b-ultra`); only a log line shows the two.
        arch: catalog_id
            .and_then(danywhere_core::catalog::architecture)
            .unwrap_or_default()
            .to_string(),
        variant: catalog_id.unwrap_or_default().to_string(),
        backend: format!("sharplight-{}", loaded.provider),
        device: loaded.device.clone(),
        on_gpu: loaded.provider != "cpu",
        capabilities: Capabilities {
            native_sample_rate: 16_000,
            languages: model.supported_languages.clone(),
            translate_target_languages: Vec::new(),
            max_timestamp_kind: Default::default(),
            supports_language_detect: model.supports_language_detection,
            supports_translate: false,
            supports_streaming: false,
            supports_spec_decode: false,
            max_audio_ms: 0,
        },
        supports_initial_prompt: false,
        // Long audio is cut at pauses into pieces the helper takes whole.
        supports_long_form: false,
        supports_vocabulary: false,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use danywhere_core::catalog::CATALOG;
    use danywhere_core::decode_policy::PieceLimits;
    use danywhere_core::recognition::testing::{FakeHost, RecordingRuns};
    use danywhere_core::recognition::{
        Engine, LoadRequest, Loaded, RunEngine, RunError, RunRequest, RunText,
        SharplightRecognition, Unavailable,
    };
    use danywhere_core::settings::{AppSettings, VadBackend};
    use tempfile::TempDir;
    use transcribe_cpp::{Capabilities, RunOptions, Transcript};

    use super::super::testing::{manager, manager_with_recognition};
    use super::super::TranscriptionManager;
    use super::{lock, RecognitionState, WorkerEngine, MAX_RUN_SAMPLES};
    use crate::engine_supervisor::{
        CancelMark, Decoded, EngineError, LoadSpec, LoadedInfo, Unloading,
    };

    /// The model of the rule's one row.
    const ULTRA: &str = "handy-computer/parakeet-ultra-gguf/";
    /// A model without a row.
    const CANARY: &str = "handy-computer/canary-1b-v2-gguf/";
    /// A model that streams.
    const UNIFIED: &str = "handy-computer/parakeet-unified-en-0.6b-gguf/";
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
                    native_sample_rate: 16_000,
                    languages: vec!["de".to_string(), "en".to_string()],
                    translate_target_languages: Vec::new(),
                    max_timestamp_kind: Default::default(),
                    supports_language_detect: true,
                    supports_translate: false,
                    supports_streaming: false,
                    supports_spec_decode: false,
                    max_audio_ms: 0,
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
            })
        }
    }

    /// The core's recording engine as the helper, with a note of every call
    /// in the journal it shares with the worker, and something that happens
    /// in the middle of a run.
    #[derive(Default)]
    struct Helper {
        runs: RecordingRuns,
        journal: Journal,
        during_run: Mutex<Option<Box<dyn FnMut() + Send>>>,
    }

    impl RunEngine for Helper {
        fn load(&self, request: &LoadRequest, limit: Duration) -> Result<Loaded, String> {
            lock(&self.journal).push("Sharplight loads");
            self.runs.load(request, limit)
        }

        fn run(
            &self,
            pcm: &[f32],
            request: &RunRequest,
            limit: Duration,
        ) -> Result<RunText, RunError> {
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
    }

    /// The app's id of the catalog's model whose id begins with `prefix`.
    fn id(prefix: &str) -> String {
        descriptor(prefix).id.clone()
    }

    fn filename(prefix: &str) -> String {
        descriptor(prefix)
            .default_file()
            .expect("a default file")
            .filename
            .clone()
    }

    fn descriptor(prefix: &str) -> &'static danywhere_core::model_spec::ModelDescriptor {
        CATALOG
            .iter()
            .find(|descriptor| descriptor.id.starts_with(prefix))
            .unwrap_or_else(|| panic!("the catalog offers {prefix}"))
    }

    /// German dictations with Parakeet Ultra and the setting as `switch`
    /// says.
    fn settings(switch: bool) -> AppSettings {
        let mut settings = danywhere_core::settings::get_default_settings();
        settings.selected_model = id(ULTRA);
        settings.selected_language = "de".to_string();
        settings.long_form_chunking = true;
        // Scores audio without a model file.
        settings.vad_backend = VadBackend::Earshot;
        settings.recognition_through_sharplight = switch;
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
        let data = tempfile::tempdir().unwrap();
        let models = data.path().join("models");
        std::fs::create_dir_all(&models).unwrap();
        for prefix in [ULTRA, CANARY, UNIFIED] {
            std::fs::write(models.join(filename(prefix)), b"a model file").unwrap();
        }
        let journal = Journal::default();
        let runs = RecordingRuns::default();
        let helper = Arc::new(Helper {
            runs: runs.clone(),
            journal: journal.clone(),
            during_run: Mutex::new(None),
        });
        let host = FakeHost::default();
        let recognition = Arc::new(SharplightRecognition::new(
            helper.clone(),
            Arc::new(host.clone()),
        ));
        let (mut manager, _fakes) = manager_with_recognition(data.path(), &settings, recognition);
        let worker = FakeWorker {
            seen: Arc::default(),
            journal: journal.clone(),
        };
        manager.worker = Arc::new(worker.clone());
        Setup {
            manager,
            runs,
            helper,
            host,
            worker,
            journal,
            settings,
            data,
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
                cpu_only: false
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
                    language: Some("de".to_string())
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
        test.manager.load_model(&id(CANARY)).unwrap();
        assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));
        assert_eq!(
            test.runs.loads(),
            vec![LoadRequest {
                model: test.file(CANARY),
                cpu_only: false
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

        test.manager.load_model(&id(CANARY)).unwrap();
        assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));

        assert!(test.runs.loads().is_empty(), "{:?}", test.runs.loads());
        assert_eq!(
            test.worker.loads(),
            vec![test.file(ULTRA), test.file(CANARY)]
        );
    }

    #[test]
    fn the_cpu_chosen_for_speech_recognition_is_sharplights_too() {
        let mut settings = settings(true);
        settings.transcribe_accelerator =
            danywhere_core::settings::TranscribeAcceleratorSetting::Cpu;
        let test = setup_with(settings);

        test.manager.load_model(&id(ULTRA)).unwrap();

        assert_eq!(
            test.runs.loads(),
            vec![LoadRequest {
                model: test.file(ULTRA),
                cpu_only: true
            }]
        );
    }

    #[test]
    fn the_worker_loading_another_model_ends_the_helper_that_held_one() {
        let test = setup(true);
        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(test.manager.holding_engine(), Some(Engine::Sharplight));

        test.manager.load_model(&id(CANARY)).unwrap();

        assert_eq!(test.runs.unloads(), 1);
        assert_eq!(test.manager.holding_engine(), Some(Engine::Worker));
        assert_eq!(
            test.journal()[2..],
            ["Sharplight lets go", "the worker loads"]
        );
    }

    #[test]
    fn a_model_sharplight_holds_never_reads_as_streaming() {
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
        assert!(!info.capabilities.supports_streaming);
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

    #[test]
    fn the_settings_line_is_told_why_sharplight_would_not_take_a_model() {
        let test = setup(true);
        assert_eq!(test.manager.sharplight_unavailable(&id(ULTRA)), None);
        assert_eq!(
            test.manager.sharplight_unavailable(&id(CANARY)),
            Some(Unavailable::OtherModel)
        );
        test.host.not_prepared();
        assert_eq!(
            test.manager.sharplight_unavailable(&id(ULTRA)),
            Some(Unavailable::NotPrepared)
        );
        test.host.prepared_now();
        test.runs.fail();
        assert_eq!(
            test.manager.sharplight_unavailable(&id(ULTRA)),
            Some(Unavailable::Failing)
        );

        // An app without the helper's recognition has no helper.
        let data = tempfile::tempdir().unwrap();
        let (without, _fakes) = manager(data.path());
        assert_eq!(
            without.sharplight_unavailable(&id(ULTRA)),
            Some(Unavailable::NoHelper)
        );
        assert_eq!(without.holding_engine(), None);
    }

    #[test]
    fn the_settings_line_is_about_the_loaded_model_or_else_the_selected_one() {
        let test = setup(true);
        assert_eq!(
            test.manager.recognition_state(&id(CANARY)),
            RecognitionState {
                model_id: id(CANARY),
                unavailable: Some(Unavailable::OtherModel),
                holding: None,
            }
        );

        test.manager.load_model(&id(ULTRA)).unwrap();
        assert_eq!(
            test.manager.recognition_state(&id(CANARY)),
            RecognitionState {
                model_id: id(ULTRA),
                unavailable: None,
                holding: Some(Engine::Sharplight),
            }
        );

        // The frontend reads the names in snake case.
        assert_eq!(
            serde_json::to_value(test.manager.recognition_state(&id(CANARY))).unwrap(),
            serde_json::json!({
                "model_id": id(ULTRA),
                "unavailable": null,
                "holding": "sharplight",
            })
        );
    }
}

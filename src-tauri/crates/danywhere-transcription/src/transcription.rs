use crate::engine_supervisor::{
    CancelMark, Decoded, DeviceInfo, DeviceSelector, EngineError, EngineSupervisor, LoadSpec,
    LoadedInfo,
};
use crate::language_detection::speech::speech_head;
use crate::language_detection::{IdentifyError, LanguageDetector, Plan};
use crate::model::ModelManager;
use anyhow::Result;
use chunked::{ChunkSetup, ChunkedDecode};
use danywhere_audio::audio_toolkit::chunking;
use danywhere_audio::audio_toolkit::{
    detect_output_language, normalize_transcription_output, remove_filler_words,
    OutputLanguageEvidence,
};
use danywhere_audio::recorder::create_smoothed_detector;
use danywhere_core::app_paths::AppPaths;
use danywhere_core::audio_stream::LiveFrames;
use danywhere_core::chinese_script::{chinese_variety_for_text, convert_chinese_script};
use danywhere_core::decode_policy::{batch_decode, BatchDecode};
use danywhere_core::events::{CoreEvent, EventSink, ModelState, ModelStateKind};
use danywhere_core::language_decision::{LanguageDecision, LanguageSource};
use danywhere_core::live_preview::{PreviewEngine, PreviewStream};
use danywhere_core::notice_board::NoticeBoard;
use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};
use danywhere_core::recognition::{Engine, SharplightRecognition};
use danywhere_core::settings::{
    AppSettings, ChineseScript, ModelUnloadTimeout, SettingsFile, TranscribeAcceleratorSetting,
};
use danywhere_core::speech_server::ServerRecognition;
use danywhere_core::surface::Surface;
use log::{debug, error, info, warn};
use serde::Serialize;
use specta::Type;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use transcribe_cpp::{Backend, RunOptions, Task};

mod chunked;
pub(crate) mod emulation;
mod job;
mod live;
pub mod policy;
// DanyWhere: the preview's model beside the dictation's (`live_preview`).
mod preview;
// DanyWhere: the dictation's model in the worker or in Sharplight
// (`danywhere_core::recognition`).
mod recognition;
// DanyWhere: a model without files on this computer, which only the server
// in use holds (`danywhere_core::server_dictation`).
mod without_files;

use danywhere_core::events::{StreamPhase, StreamWorkKind};
pub use job::ChunkControl;
pub use recognition::RecognitionState;

const STREAM_PERF_LOG_INTERVAL: Duration = Duration::from_secs(5);

pub(crate) fn panic_payload_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic".to_string()
    }
}

/// Commands sent to the streaming worker thread. Audio frames and the finalize
/// request travel the same channel so FIFO ordering guarantees every fed frame
/// is processed before finalize runs.
enum StreamCmd {
    Feed(Vec<f32>),
    /// Flush the live decode and reply with what it decoded, or `None` if
    /// there is no usable live result (caller should fall back to batch
    /// transcription). `Err(Cancelled)` if the finalize itself was cancelled.
    /// `samples` is the whole recording's length, for a chunked decode that
    /// checks it saw it all.
    Finalize {
        reply: mpsc::Sender<StreamFinalizeReply>,
        samples: usize,
    },
    Cancel,
}

type StreamFinalizeReply = Result<Option<RunOutcome>, EngineError>;

/// Routes real-time audio frames to the active streaming worker. Shared between
/// the [`TranscriptionManager`] (opens/closes the route) and the audio recorder's
/// per-frame callback (feeds frames through the core's port [`LiveFrames`]).
/// The recorder holds it as an `Arc<dyn LiveFrames>`, so a frame with no
/// stream pending costs a single relaxed atomic load — no state lookup, no
/// mutex lock — and the recorder needs nothing of the transcription.
pub struct StreamRouter {
    /// The active streaming worker's route, present from `start_stream`
    /// until `finalize_live`/`cancel_stream`.
    route: Mutex<Option<Route>>,
    /// True while a stream is pending or active (channel is open). The audio
    /// callback checks this first to avoid the mutex lock when no stream runs.
    open: Arc<AtomicBool>,
    /// DanyWhere: the running recording's preview beside its model
    /// (`live_preview`). Fed here, on the recorder's thread, and not by the
    /// stream worker: the worker waits for the dictation's model to load and
    /// decodes long recordings chunk by chunk, and the preview's words
    /// should wait for neither.
    preview: Mutex<Option<Box<dyn PreviewStream>>>,
    /// True while a preview is set; checked before its lock.
    previewing: AtomicBool,
}

/// One streaming worker's command channel.
struct Route {
    tx: mpsc::Sender<StreamCmd>,
    /// Set by `cancel_stream`, so the worker drops audio still queued ahead
    /// of the `Cancel` instead of decoding it.
    cancelled: Arc<AtomicBool>,
}

impl StreamRouter {
    fn new() -> Self {
        Self {
            route: Mutex::new(None),
            open: Arc::new(AtomicBool::new(false)),
            preview: Mutex::new(None),
            previewing: AtomicBool::new(false),
        }
    }

    /// DanyWhere: makes `preview` the one the next frames go to, as long as
    /// the stream it belongs to is still open; whether it was. A stream
    /// finalized or cancelled meanwhile drops it. Under the route's lock,
    /// which `take` holds too: the preview is either set before the route
    /// is taken (then [`take_preview`](Self::take_preview) ends it) or not
    /// at all, never left behind.
    fn set_preview(&self, preview: Box<dyn PreviewStream>) -> bool {
        let route = self.route.lock().unwrap();
        if route.is_none() {
            return false;
        }
        *self.preview.lock().unwrap() = Some(preview);
        self.previewing.store(true, Ordering::Release);
        true
    }

    /// DanyWhere: takes the preview out, after the route was taken; dropping
    /// it ends it.
    fn take_preview(&self) -> Option<Box<dyn PreviewStream>> {
        self.previewing.store(false, Ordering::Release);
        self.preview.lock().unwrap().take()
    }

    /// Open a fresh command channel for a new streaming session, returning the
    /// receiver the worker should drain and its cancel flag. Caller must
    /// ensure no prior channel is still open.
    fn open(&self) -> (mpsc::Receiver<StreamCmd>, Arc<AtomicBool>) {
        let (tx, rx) = mpsc::channel::<StreamCmd>();
        let cancelled = Arc::new(AtomicBool::new(false));
        *self.route.lock().unwrap() = Some(Route {
            tx,
            cancelled: Arc::clone(&cancelled),
        });
        self.open.store(true, Ordering::Relaxed);
        (rx, cancelled)
    }

    /// Take the route out (closing the channel to new feeds), so the caller
    /// can send the final `Finalize`/`Cancel` command.
    fn take(&self) -> Option<Route> {
        self.open.store(false, Ordering::Relaxed);
        self.route.lock().unwrap().take()
    }

    /// Drop the channel and mark closed without sending a final command (used
    /// when the worker exits without a finalize/cancel handshake).
    fn clear(&self) {
        self.open.store(false, Ordering::Relaxed);
        *self.route.lock().unwrap() = None;
    }

    /// Whether a stream is pending or active.
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Relaxed)
    }
}

impl LiveFrames for StreamRouter {
    /// Forward a 16 kHz frame to the active streaming worker. Cheap no-op (a
    /// single relaxed atomic load) when no stream is pending.
    fn feed(&self, frame: &[f32]) {
        // DanyWhere: the preview first and by itself; it only queues the
        // frame for its helper.
        if self.previewing.load(Ordering::Relaxed) {
            if let Some(preview) = self.preview.lock().unwrap().as_mut() {
                preview.feed(frame);
            }
        }
        if !self.open.load(Ordering::Relaxed) {
            return;
        }
        if let Some(route) = self.route.lock().unwrap().as_ref() {
            let _ = route.tx.send(StreamCmd::Feed(frame.to_vec()));
        }
    }
}

/// RAII guard that clears the `is_loading` flag and notifies waiters on drop.
/// Ensures the loading flag is always reset, even on early returns or panics.
pub struct LoadingGuard {
    is_loading: Arc<Mutex<bool>>,
    loading_condvar: Arc<Condvar>,
}

impl Drop for LoadingGuard {
    fn drop(&mut self) {
        // Recover from a poisoned mutex instead of panicking —
        // a panic inside Drop calls abort().
        let mut is_loading = match self.is_loading.lock() {
            Ok(g) => g,
            Err(e) => {
                warn!("Recovered poisoned is_loading mutex during LoadingGuard drop — a panic occurred earlier this session");
                e.into_inner()
            }
        };
        *is_loading = false;
        self.loading_condvar.notify_all();
    }
}

/// DanyWhere: runs `load` on a thread of its own and ends the load that
/// `loading` marks when it returns (review finding 25).
fn load_in_background(
    loading: LoadingGuard,
    load: impl FnOnce() + Send + 'static,
) -> thread::JoinHandle<()> {
    // The guard ends the load however `load` ends, a panic included;
    // cleared by hand after it, a panic left the flag set, and every
    // transcription waited for a load that never finished.
    thread::spawn(move || {
        let _loading = loading;
        load();
    })
}

/// RAII guard that clears the streaming worker flags on any worker exit -
/// normal return, early return, or a panic that unwinds the detached worker
/// thread. Tokens prevent an older worker from clearing a newer worker's
/// state if a start/finalize race ever slips through.
struct StreamWorkerGuard {
    worker_id: u64,
    active_stream_worker: Arc<AtomicU64>,
    stream_active: Arc<AtomicBool>,
}

impl Drop for StreamWorkerGuard {
    fn drop(&mut self) {
        if self.active_stream_worker.load(Ordering::Acquire) == self.worker_id {
            self.stream_active.store(false, Ordering::Release);
        }
        let _ = self.active_stream_worker.compare_exchange(
            self.worker_id,
            0,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
}

/// DanyWhere: what the manager takes from outside the transcription, so that
/// it is built without the app (layer rework, step 1e-a): the app's host
/// wraps its handle (`app_managers`), a test passes fakes.
#[derive(Clone)]
pub struct TranscriptionHost {
    /// The stored settings, read each time they are needed.
    pub settings: Arc<dyn SettingsFile + Send + Sync>,
    /// The app's folders: the VAD model among its resources.
    pub paths: AppPaths,
    /// Whether the overlay shows a dictation, which keeps it when a model
    /// notice comes.
    pub surface: Arc<dyn Surface>,
    /// Where the model's notices are raised and cleared.
    pub notices: Arc<dyn NoticeBoard>,
    /// Whether the microphone records: the idle watcher keeps the model
    /// meanwhile. A function, as the microphone is set up after this
    /// manager (and not at all in a headless run).
    pub is_recording: Arc<dyn Fn() -> bool + Send + Sync>,
    /// The preview's model, which shows a dictation's words beside a model
    /// that doesn't stream when its profile says so (`live_preview`);
    /// `None` where no overlay shows them (a headless run).
    pub preview: Option<Arc<dyn PreviewEngine>>,
    /// Sharplight's recognition of whole recordings, which holds a
    /// dictation's model instead of the worker where the core's rule says
    /// so (`danywhere_core::recognition`); `None` where the app has none.
    pub recognition: Option<Arc<SharplightRecognition>>,
    /// A DanyWhere server's recognition of whole recordings, which holds a
    /// dictation's model instead of this computer where the settings name a
    /// server that offers it (`danywhere_core::speech_server`); `None`
    /// where the app has none.
    pub server: Option<Arc<ServerRecognition>>,
}

#[derive(Clone)]
pub struct TranscriptionManager {
    /// The transcribe-cpp engine: owns the worker process, its model, and
    /// recovery from crashes and hangs.
    engine: EngineSupervisor,
    /// DanyWhere: the same engine as what loads, holds, lets go and runs
    /// the model in the worker (`recognition::WorkerEngine`); a test puts a
    /// fake in its place.
    worker: Arc<dyn recognition::WorkerEngine>,
    /// DanyWhere: what Sharplight holds instead of the worker
    /// (`recognition`).
    sharplight: Arc<recognition::SharplightSide>,
    model_manager: Arc<ModelManager>,
    /// DanyWhere: the settings, folders, overlay, notices and microphone.
    host: TranscriptionHost,
    /// Where the model's state and the live text are told.
    events: Arc<dyn EventSink>,
    current_model_id: Arc<Mutex<Option<String>>>,
    last_activity: Arc<AtomicU64>,
    shutdown_signal: Arc<AtomicBool>,
    watcher_handle: Arc<Mutex<Option<thread::JoinHandle<()>>>>,
    is_loading: Arc<Mutex<bool>>,
    loading_condvar: Arc<Condvar>,
    reload_model_on_next_use: Arc<AtomicBool>,
    /// Routes real-time audio frames to the active streaming worker; see
    /// [`StreamRouter`]. Shared with the audio recorder so per-frame feeds skip
    /// Tauri state and the manager lock.
    router: Arc<StreamRouter>,
    /// True only while a transcribe-cpp stream is actually in flight (set by
    /// the worker once the stream begins). Used for overlay/UI decisions.
    stream_active: Arc<AtomicBool>,
    /// Streaming uses three independent flags: router open = frames should
    /// route, worker active = no second worker may start, stream active = UI
    /// should show a live session.
    ///
    /// Monotonic id source for stream workers; zero means "no worker".
    next_stream_worker_id: Arc<AtomicU64>,
    /// Nonzero while a stream worker exists, even if it has not leased the engine
    /// yet. This prevents a second worker from starting after finalize/cancel
    /// closes the router but before the first worker has fully exited.
    active_stream_worker: Arc<AtomicU64>,
    /// True while a background job is queued or running. It holds the model,
    /// so one transcript is never written by two models.
    job_active: Arc<AtomicBool>,
    /// Handy's spoken-language detector, loaded in this process on first
    /// use and unloaded with the model.
    language_detector: Arc<LanguageDetector>,
}

impl TranscriptionManager {
    /// The transcription with `model_manager`'s models: the model's state
    /// and the live text go to `events`, the rest comes from `host`.
    pub fn new(
        model_manager: Arc<ModelManager>,
        events: Arc<dyn EventSink>,
        host: TranscriptionHost,
    ) -> Result<Self> {
        let engine = EngineSupervisor::new(!transcribe_gpu_disabled_for_host());
        let manager = Self {
            worker: Arc::new(engine.clone()),
            engine,
            sharplight: Arc::default(),
            model_manager,
            host,
            events,
            current_model_id: Arc::new(Mutex::new(None)),
            last_activity: Arc::new(AtomicU64::new(Self::now_ms())),
            shutdown_signal: Arc::new(AtomicBool::new(false)),
            watcher_handle: Arc::new(Mutex::new(None)),
            is_loading: Arc::new(Mutex::new(false)),
            loading_condvar: Arc::new(Condvar::new()),
            reload_model_on_next_use: Arc::new(AtomicBool::new(false)),
            router: Arc::new(StreamRouter::new()),
            stream_active: Arc::new(AtomicBool::new(false)),
            next_stream_worker_id: Arc::new(AtomicU64::new(1)),
            active_stream_worker: Arc::new(AtomicU64::new(0)),
            job_active: Arc::new(AtomicBool::new(false)),
            language_detector: Arc::new(LanguageDetector::default()),
        };

        // Start the idle watcher
        {
            let host = manager.host.clone();
            let manager_cloned = manager.clone();
            let shutdown_signal = manager.shutdown_signal.clone();
            let handle = thread::spawn(move || {
                debug!("Idle watcher thread started");
                while !shutdown_signal.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_secs(10)); // Check every 10 seconds

                    // Check shutdown signal again after sleep
                    if shutdown_signal.load(Ordering::Relaxed) {
                        break;
                    }

                    let settings = danywhere_core::settings::load(&*host.settings);
                    let timeout = settings.model_unload_timeout;

                    // Skip Immediately — that variant is handled by
                    // maybe_unload_immediately() after each transcription.
                    // Treating it as 0s here would unload the model mid-recording.
                    if timeout == ModelUnloadTimeout::Immediately {
                        continue;
                    }

                    // While recording or transcribing a file, keep the idle
                    // timer fresh so the model is never unloaded mid-session.
                    let is_recording = (host.is_recording)();
                    if is_recording || manager_cloned.job_active() {
                        manager_cloned.touch_activity();
                        continue;
                    }

                    if let Some(limit_seconds) = timeout.to_seconds() {
                        let last = manager_cloned.last_activity.load(Ordering::Relaxed);
                        let now_ms = TranscriptionManager::now_ms();
                        let idle_ms = now_ms.saturating_sub(last);
                        let limit_ms = limit_seconds * 1000;

                        if idle_ms > limit_ms {
                            // idle -> unload
                            if manager_cloned.is_model_loaded() {
                                let unload_start = std::time::Instant::now();
                                info!(
                                    "Model idle for {}s (limit: {}s), unloading",
                                    idle_ms / 1000,
                                    limit_seconds
                                );
                                match manager_cloned.unload_model() {
                                    Ok(()) => {
                                        let unload_duration = unload_start.elapsed();
                                        info!(
                                            "Model unloaded due to inactivity (took {}ms)",
                                            unload_duration.as_millis()
                                        );
                                    }
                                    Err(e) => {
                                        error!("Failed to unload idle model: {}", e);
                                    }
                                }
                            }
                        }
                    }
                }
                debug!("Idle watcher thread shutting down gracefully");
            });
            *manager.watcher_handle.lock().unwrap() = Some(handle);
        }

        Ok(manager)
    }

    pub fn is_model_loaded(&self) -> bool {
        // A transcribe-cpp model stays loaded while it is busy, so a batch
        // run or stream in progress never reads as "unloaded".
        self.loaded_info().is_some()
    }

    /// Accelerator changes should not disturb the current transcription. Mark
    /// the cached engine stale; the next model-use path reloads it with the
    /// latest settings.
    pub fn reload_model_on_next_use(&self) {
        self.reload_model_on_next_use.store(true, Ordering::Release);
    }

    /// A change of the choice "Hardware Acceleration": the preview's model
    /// goes too, so that the next recording loads it on the device chosen
    /// now, as the dictation's model is loaded again at its next use
    /// ([`Self::reload_model_on_next_use`]). Not while a recording runs: its
    /// preview goes on where it began, and takes the new device at its next
    /// load.
    pub fn reload_preview_on_next_use(&self) {
        if (self.host.is_recording)() {
            return;
        }
        if let Some(preview) = &self.host.preview {
            preview.unload();
        }
    }

    /// An explicit transcribe.cpp accelerator or GPU device change is the
    /// user's way of trying the GPU again: forget every GPU failure so far,
    /// so the next load may use (and list) the GPU.
    pub fn retry_transcribe_gpu(&self, reason: &str) {
        self.engine.retry_gpu(reason);
    }

    /// The engine gives up on a model by itself when its worker can't be
    /// restarted (e.g. the file is gone, or it crashes on CPU too). Keep the
    /// loaded model id and the UI in step, so the next use loads the model
    /// again and reports why it can't.
    fn forget_model_if_engine_dropped(&self, model_id: &str, error: &str) {
        if self.loaded_info().is_some() {
            return;
        }
        {
            let mut current_model = self.current_model_id.lock().unwrap();
            if current_model.as_deref() != Some(model_id) {
                return;
            }
            *current_model = None;
        }
        warn!(
            "Transcription model '{}' is no longer loaded: {}",
            model_id, error
        );
        self.events.send(CoreEvent::ModelState(ModelState {
            kind: ModelStateKind::Unloaded,
            model_id: None,
            model_name: None,
            error: Some(error.to_string()),
        }));
    }

    /// Atomically check whether a model load is in progress and, if not, mark
    /// one as starting. Returns a [`LoadingGuard`] whose [`Drop`] impl will
    /// clear the flag and wake waiters. Returns `None` if a load is already in
    /// progress.
    pub fn try_start_loading(&self) -> Option<LoadingGuard> {
        let mut is_loading = self.is_loading.lock().unwrap();
        if *is_loading {
            return None;
        }
        *is_loading = true;
        Some(LoadingGuard {
            is_loading: self.is_loading.clone(),
            loading_condvar: self.loading_condvar.clone(),
        })
    }

    /// Unload the model. Returns once the transcribe-cpp worker has exited,
    /// which frees all of its memory (e.g. before its file is deleted).
    pub fn unload_model(&self) -> Result<()> {
        let unload_start = std::time::Instant::now();
        debug!("Starting to unload model");
        self.begin_unload().wait();
        debug!(
            "Model unloaded manually (took {}ms)",
            unload_start.elapsed().as_millis()
        );
        Ok(())
    }

    /// Unload the model without waiting for the transcribe-cpp worker to
    /// exit, so it never blocks the caller (e.g. the event loop) behind a
    /// transcription in progress. The model reads as unloaded at once.
    pub fn request_unload(&self) {
        drop(self.begin_unload());
    }

    /// Every state change of an unload, done now on the caller's thread: a
    /// dictation started right after sees no model and loads it again, and
    /// its load is queued behind this unload, so the unload can never affect
    /// it. Only the worker's exit is left to wait for.
    fn begin_unload(&self) -> recognition::LettingGo {
        // DanyWhere: the worker and, where it holds the model, Sharplight.
        let unloading = self.let_go();
        self.language_detector.unload();
        // DanyWhere: the preview's model goes with the dictation's: after
        // the same time without use, at once after a dictation, or by hand
        // (`live_preview`).
        if let Some(preview) = &self.host.preview {
            preview.unload();
        }
        {
            let mut current_model = self.current_model_id.lock().unwrap();
            *current_model = None;
        }

        // Emit unloaded event
        self.events.send(CoreEvent::ModelState(ModelState {
            kind: ModelStateKind::Unloaded,
            model_id: None,
            model_name: None,
            error: None,
        }));
        unloading
    }

    fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
    }

    /// Reset the idle timer to now.
    fn touch_activity(&self) {
        self.last_activity.store(Self::now_ms(), Ordering::Relaxed);
    }

    /// Unloads the model immediately if the setting is enabled and the model
    /// is loaded. Never waits for the worker to exit, so it is safe on any
    /// thread, including the event loop.
    /// DanyWhere: the stored settings, read through the host's file.
    fn stored_settings(&self) -> AppSettings {
        danywhere_core::settings::load(&*self.host.settings)
    }

    pub fn maybe_unload_immediately(&self, context: &str) {
        // A file job keeps the model for its remaining chunks; it unloads
        // the model itself when it ends.
        if self.job_active() {
            return;
        }
        let settings = self.stored_settings();
        if settings.model_unload_timeout == ModelUnloadTimeout::Immediately
            && self.is_model_loaded()
        {
            info!("Immediately unloading model after {}", context);
            self.request_unload();
        }
    }

    pub fn load_model(&self, model_id: &str) -> Result<()> {
        self.load_model_with_device(model_id, None)
    }

    /// Like [`load_model`](Self::load_model), but on the GPU named `gpu`
    /// for this one load (`--device-index`: one of the speech helper's GPUs
    /// by its name; not persisted). The caller pins the helper's loads to
    /// it (`SpeechHelper::pin_gpu` in the app); the worker gets it by its
    /// name. `None` keeps the persisted accelerator setting (which may be
    /// Auto). The load stays this computer's: no server is asked.
    pub fn load_model_with_device(&self, model_id: &str, gpu: Option<&str>) -> Result<()> {
        let load_start = std::time::Instant::now();
        debug!("Starting to load model: {}", model_id);

        // Emit loading started event
        self.events.send(CoreEvent::ModelState(ModelState {
            kind: ModelStateKind::LoadingStarted,
            model_id: Some(model_id.to_string()),
            model_name: None,
            error: None,
        }));

        let model_info = match self.model_manager.get_model_info(model_id) {
            Some(model_info) => model_info,
            None => {
                let error_msg = format!("Model not found: {}", model_id);
                self.events.send(CoreEvent::ModelState(ModelState {
                    kind: ModelStateKind::LoadingFailed,
                    model_id: Some(model_id.to_string()),
                    model_name: None,
                    error: Some(error_msg.clone()),
                }));
                return Err(anyhow::anyhow!(error_msg));
            }
        };

        // Every failure after loading starts must emit a terminal event so the
        // frontend can never remain in its loading state.
        let emit_loading_failed = |error_msg: &str| {
            self.events.send(CoreEvent::ModelState(ModelState {
                kind: ModelStateKind::LoadingFailed,
                model_id: Some(model_id.to_string()),
                model_name: Some(model_info.name.clone()),
                error: Some(error_msg.to_string()),
            }));
        };

        // DanyWhere: without files here, the server in use alone may hold
        // the model (`danywhere_core::server_dictation`).
        let files_here = model_info.is_downloaded;
        let model_path = self
            .path_to_load(model_id, &model_info)
            .inspect_err(|error| emit_loading_failed(&error.to_string()))?;

        // Clear the id before loading: if the new load fails, status should
        // read "no loaded model", not the model the worker is replacing.
        {
            let mut current_model = self.current_model_id.lock().unwrap();
            *current_model = None;
        }

        // The backend is chosen at load time. With a GPU named for this
        // load (the --device-index flag) the worker looks for it by its
        // name; otherwise re-read the persisted accelerator preference (so
        // an accelerator change marked for reload takes effect here). The
        // worker resolves the selector to a device handle and falls back to
        // automatic selection when the GPU isn't there.
        let (backend, device) = match gpu {
            Some(name) => (Backend::Auto, DeviceSelector::Name(name.to_string())),
            None => {
                let settings = self.stored_settings();
                let accelerator = settings.transcribe_accelerator;
                match worker_device_for_host(
                    accelerator,
                    settings.transcribe_gpu_device.as_deref(),
                    transcribe_gpu_disabled_for_host(),
                ) {
                    // Without an exact device, backend selection handles
                    // the retired generic GPU state and host CPU guard.
                    DeviceSelector::Auto => {
                        (select_transcribe_backend(accelerator), DeviceSelector::Auto)
                    }
                    // Backend::Auto accepts an exact GPU device.
                    chosen => (Backend::Auto, chosen),
                }
            }
        };
        let requested_device = format!("{:?}", device);
        // DanyWhere: in Sharplight where the core's rule says so
        // (`recognition`), else, and whenever that fails, in the worker.
        let (info, holder) = self
            .load_in_either(
                model_id,
                &model_info,
                LoadSpec {
                    path: model_path.clone(),
                    backend,
                    device,
                },
                gpu.is_some(),
                files_here,
            )
            .map_err(|e| {
                // The worker's error already says it failed to load.
                let error_msg = e.to_string();
                emit_loading_failed(&error_msg);
                without_files::engine_error_as_is(e)
            })?;
        // Reconcile the registry's advertised capabilities with the
        // loaded model's real ones (GGUF metadata) so badges/gating
        // reflect runtime truth, not the pre-download probe. The
        // load-completed event below triggers the frontend refresh.
        // DanyWhere: only the worker reads them from the file; what
        // Sharplight holds is described from the registry itself.
        let caps = &info.capabilities;
        if holder == Engine::Worker {
            self.model_manager.set_runtime_capabilities(
                model_id,
                caps.supports_streaming,
                caps.supports_translate,
                caps.supports_language_detect,
                caps.languages.clone(),
                info.supports_vocabulary,
            );
        }
        // The bound backend may differ from the request (e.g. CPU
        // fallback under Auto or after a GPU crash); log what loaded.
        info!(
            "Loaded transcribe-cpp model '{}' in {} (requested {:?}, requested device {}, \
             bound backend '{}', bound device '{}', supports_streaming={}, \
             supports_translate={}, supports_language_detect={})",
            model_id,
            holder_name(holder),
            backend,
            requested_device,
            info.backend,
            info.device,
            caps.supports_streaming,
            caps.supports_translate,
            caps.supports_language_detect
        );

        // Update the current model ID
        {
            let mut current_model = self.current_model_id.lock().unwrap();
            *current_model = Some(model_id.to_string());
        }

        // Reset idle timer so the watcher doesn't immediately unload a just-loaded model
        self.touch_activity();

        // Emit loading completed event
        self.events.send(CoreEvent::ModelState(ModelState {
            kind: ModelStateKind::LoadingCompleted,
            model_id: Some(model_id.to_string()),
            model_name: Some(model_info.name.clone()),
            error: None,
        }));
        // Only this code: the source's other notices aren't about the model.
        for source in [NoticeSource::Dictation, NoticeSource::Model] {
            for code in [
                NoticeCode::ModelLoadFailed,
                NoticeCode::NoModelSelected,
                NoticeCode::ServerNeededForDictation,
            ] {
                self.host.notices.clear_matching(source, Some(code));
            }
        }

        let load_duration = load_start.elapsed();
        debug!(
            "Successfully loaded transcription model: {} (took {}ms)",
            model_id,
            load_duration.as_millis()
        );
        Ok(())
    }

    /// Starts loading the model in the background unless it's loaded or
    /// loading, and returns whether it did. Only a dictation sets
    /// `raise_notice`: file jobs and Settings report their own failures.
    ///
    /// DanyWhere: `model` is the one the work wants: a dictation's
    /// profile's, a redo's target's, the stored one for a file job; another
    /// loaded model is replaced by it (see [`needs_model_load`]).
    pub fn initiate_model_load(&self, model: &str, raise_notice: bool) -> bool {
        let mut is_loading = self.is_loading.lock().unwrap();
        if *is_loading {
            return false;
        }

        let reload_pending = self.reload_model_on_next_use.load(Ordering::Acquire);
        let wanted = model.to_string();
        if !needs_model_load(
            &wanted,
            self.get_current_model().as_deref(),
            self.is_model_loaded(),
            reload_pending,
            self.job_active(),
        ) {
            return false;
        }
        // DanyWhere: a load that can go nowhere (no files here, and the
        // server in use doesn't take the model now) isn't started; the
        // start says why, and the dictation's end
        // (`danywhere_core::server_dictation`).
        if self.load_goes_nowhere(&wanted) {
            info!(
                "Not loading the model '{wanted}': no files here, and the server can't take it now"
            );
            return false;
        }

        *is_loading = true;
        let loading = LoadingGuard {
            is_loading: self.is_loading.clone(),
            loading_condvar: self.loading_condvar.clone(),
        };
        let self_clone = self.clone();
        load_in_background(loading, move || {
            if reload_pending {
                self_clone
                    .reload_model_on_next_use
                    .store(false, Ordering::Release);
            }
            if let Err(e) = self_clone.load_model(&wanted) {
                error!("Failed to load model {}: {}", wanted, e);
                // DanyWhere: a server that didn't take a model without files
                // here is said by the dictation's end, with why.
                let server_needed = e
                    .downcast_ref::<danywhere_core::server_dictation::ServerNeededForModel>()
                    .is_some();
                if raise_notice && !server_needed {
                    self_clone.raise_model_load_failed(&wanted, &e);
                }
            }
        });
        true
    }

    /// DanyWhere: [`initiate_model_load`](Self::initiate_model_load) of
    /// `model` after a load already under way, which may be of the model of
    /// the profile a recording started with, while another profile applies
    /// since it ended (`app_profiles::choose_at_end`) or a dictation is
    /// redone for another one (`profile_redo`). Returns once the load has
    /// started; a transcription waits for it.
    pub fn load_wanted_model_after_current(&self, model: &str, raise_notice: bool) {
        {
            let mut is_loading = self.is_loading.lock().unwrap();
            while *is_loading {
                is_loading = self.loading_condvar.wait(is_loading).unwrap();
            }
        }
        self.initiate_model_load(model, raise_notice);
    }

    /// Ends when a model next loads.
    pub fn model_load_notice(
        &self,
        model_id: &str,
        error: &anyhow::Error,
        source: NoticeSource,
    ) -> Notice {
        let detail = match self.model_manager.get_model_info(model_id) {
            Some(model) => format!("{}: {error}", model.name),
            None => error.to_string(),
        };
        Notice::new(NoticeCode::ModelLoadFailed, source).with_detail(detail)
    }

    pub fn raise_model_load_failed(&self, model_id: &str, error: &anyhow::Error) {
        let notice = self.model_load_notice(model_id, error, NoticeSource::Dictation);
        self.raise_dictation_notice(notice);
    }

    /// The selection is empty (its files were gone at startup), so there is
    /// nothing to load. Ends when a model next loads.
    pub fn raise_no_model_selected(&self) {
        self.raise_dictation_notice(Notice::new(
            NoticeCode::NoModelSelected,
            NoticeSource::Dictation,
        ));
    }

    fn raise_dictation_notice(&self, notice: Notice) {
        // A recording in progress keeps the overlay; its transcription fails
        // next and reports that itself.
        if self.host.surface.overlay_session_showing() {
            self.host.notices.raise_without_overlay(notice);
        } else {
            self.host.notices.raise(notice);
        }
    }

    pub fn get_current_model(&self) -> Option<String> {
        let current_model = self.current_model_id.lock().unwrap();
        current_model.clone()
    }

    /// The compute backend the currently-loaded engine is bound to, for
    /// diagnostics (e.g. confirming `--device-index` actually bound a GPU rather
    /// than falling back to CPU/auto); `None` when no model is loaded.
    pub fn current_backend(&self) -> Option<String> {
        self.loaded_info().map(|info| info.backend)
    }

    /// Whether a file job is queued or running, which holds the model.
    pub fn job_active(&self) -> bool {
        self.job_active.load(Ordering::Acquire)
    }

    pub fn set_job_active(&self, active: bool) {
        self.job_active.store(active, Ordering::Release);
    }

    /// Refuses a model switch, unload or delete while a file job holds the
    /// model.
    pub fn ensure_model_unlocked(&self) -> std::result::Result<(), String> {
        if self.job_active() {
            return Err("The model can't change while a file is transcribing".to_string());
        }
        Ok(())
    }

    /// Whether a live streaming run is currently in flight.
    pub fn is_streaming(&self) -> bool {
        self.stream_active.load(Ordering::Acquire)
    }

    /// Shared handle to the stream router, used by the audio recorder to feed
    /// real-time frames without going through Tauri state on every frame.
    pub fn stream_router(&self) -> Arc<StreamRouter> {
        Arc::clone(&self.router)
    }

    /// Begin a recording's live decode on the held engine's session. Audio
    /// frames pushed via [`StreamRouter::feed`] (captured directly by the
    /// audio recorder) are streamed, with preview text emitted to the overlay
    /// as `stream-text-event` ([`CoreEvent::StreamText`]), or cut into long-form chunks decoded as the
    /// recording goes; [`danywhere_core::decode_policy::live_decode`] picks which.
    ///
    /// Non-blocking: spawns a worker that waits for any in-progress model load,
    /// then begins the live decode the loaded model calls for. With none, the
    /// worker idles until finalize/cancel and reports `None` so the caller
    /// falls back to batch transcription. Frames sent before the decode begins
    /// queue on the channel and are not lost. DanyWhere: `settings` are the
    /// dictation's (its profile's values over the stored ones); the live
    /// decode runs with them.
    pub fn start_stream(&self, settings: AppSettings) {
        if self.router.is_open() || self.active_stream_worker.load(Ordering::Acquire) != 0 {
            warn!("start_stream called while a stream worker is already active");
            return;
        }
        let worker_id = self.next_stream_worker_id.fetch_add(1, Ordering::Relaxed);
        if self
            .active_stream_worker
            .compare_exchange(0, worker_id, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            warn!("start_stream lost a race with another stream worker");
            return;
        }
        let (rx, cancelled) = self.router.open();
        self.stream_active.store(false, Ordering::Release);

        let manager = self.clone();
        thread::spawn(move || manager.run_stream_worker(rx, cancelled, worker_id, settings));
    }

    fn run_stream_worker(
        &self,
        rx: mpsc::Receiver<StreamCmd>,
        cancelled: Arc<AtomicBool>,
        worker_id: u64,
        settings: AppSettings,
    ) {
        let _worker = StreamWorkerGuard {
            worker_id,
            active_stream_worker: Arc::clone(&self.active_stream_worker),
            stream_active: Arc::clone(&self.stream_active),
        };

        // DanyWhere: the preview's model begins before the dictation's
        // model's load is waited for, and hears the recording straight from
        // the router, so its words wait for neither that load nor a chunk
        // this worker decodes (`preview`).
        let previewing = self
            .begin_preview(&settings)
            .is_some_and(|preview| self.router.set_preview(preview));

        // Wait for any in-progress model load to finish (start_stream races the
        // background load kicked off when recording starts).
        {
            let mut is_loading = self.is_loading.lock().unwrap();
            while *is_loading {
                is_loading = self.loading_condvar.wait(is_loading).unwrap();
            }
        }

        let model_id = self.get_current_model().unwrap_or_default();

        let mut session = self.begin_live_decode(&model_id, settings);
        if session.is_none() && !previewing {
            // Nothing to decode live and nothing to show: the recording is
            // transcribed in batch.
            self.router.clear();
            drain_until_finalize(rx);
            return;
        }
        self.touch_activity();

        while let Ok(cmd) = rx.recv() {
            match cmd {
                StreamCmd::Feed(pcm) => {
                    // Audio queued ahead of a cancel is dropped, not decoded.
                    if cancelled.load(Ordering::Acquire) {
                        continue;
                    }
                    self.touch_activity();
                    if let Some(session) = session.as_mut() {
                        session.feed(pcm);
                    }
                }
                StreamCmd::Finalize { reply, samples } => {
                    // DanyWhere: without a live decode there is no live
                    // result: the dictation's model transcribes the
                    // recording in batch. (The preview ended before this
                    // was sent: `finalize_live`.)
                    let live = match session {
                        Some(session) => session.finish(samples),
                        None => Ok(None),
                    };
                    let _ = reply.send(live);
                    return;
                }
                // Dropping the session resets the worker's stream.
                StreamCmd::Cancel => return,
            }
        }
        // The channel closed without finalize/cancel; dropping the session
        // resets the worker's stream. `_worker` drops after, clearing this
        // worker's flags.
    }

    /// Flush the live decode (a stream, or chunks decoded while recording)
    /// and return what it produced. `recorded_samples` is the length of the
    /// whole recording: a chunked decode that saw less reports no result.
    ///
    /// `Ok(None)` means no usable live result exists and the caller should
    /// fall back to batch transcription. `Err` means the transcription was
    /// cancelled. There is no timeout here: waiting behind a model load is a
    /// queue position, not a failure (#1841), and the engine bounds the
    /// finalize itself by the audio it still has to decode.
    fn finalize_live(&self, recorded_samples: usize) -> Result<LiveEnd> {
        let route = self.router.take();
        // DanyWhere: the preview ends first, so it shows nothing more once
        // the recording's text is on its way. Ended here, it says whether a
        // DanyWhere server got the recording for it.
        let previewed_by_server = self
            .router
            .take_preview()
            .is_some_and(|preview| preview.through_server());
        let ended = |outcome| LiveEnd {
            outcome,
            previewed_by_server,
        };
        let Some(route) = route else {
            return Ok(ended(None));
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        let finalize = StreamCmd::Finalize {
            reply: reply_tx,
            samples: recorded_samples,
        };
        if route.tx.send(finalize).is_err() {
            return Ok(ended(None));
        }
        match reply_rx.recv() {
            Ok(Ok(outcome)) => Ok(ended(outcome)),
            Ok(Err(e)) => Err(e.into()),
            Err(_) => Ok(ended(None)),
        }
    }

    /// Abandon any live decode without producing text (e.g. on cancel). A
    /// chunk already decoding finishes; audio queued behind it is dropped.
    pub fn cancel_stream(&self) {
        let route = self.router.take();
        // DanyWhere: the recording's preview ends with it.
        drop(self.router.take_preview());
        if let Some(route) = route {
            route.cancelled.store(true, Ordering::Release);
            let _ = route.tx.send(StreamCmd::Cancel);
        }
        self.stream_active.store(false, Ordering::Release);
    }

    /// Stop the transcription in progress (a batch run or stream finalize),
    /// and any queued behind it, for an explicit user cancel. The worker doing
    /// it is stopped; the model stays loaded and the next use starts a fresh
    /// worker for it.
    pub fn cancel_transcription(&self) {
        self.engine.cancel();
        // DanyWhere: and the helper's run, where Sharplight holds the model.
        self.cancel_helper();
    }

    /// Emit a working-phase event to the streaming overlay (spinner + label).
    pub fn emit_stream_working(&self, kind: StreamWorkKind) {
        self.events.send(CoreEvent::StreamPhase {
            phase: StreamPhase::Working,
            kind: Some(kind),
        });
    }

    /// Transcribe a whole clip in batch: a re-transcribed history entry, or
    /// a file from the CLI. DanyWhere: with `settings` (here and below:
    /// the settings the work runs with, its profile's values over the
    /// stored ones).
    pub fn transcribe(&self, audio: Vec<f32>, settings: &AppSettings) -> Result<String> {
        Ok(self
            .complete(Instant::now(), audio, LiveEnd::none(), settings)?
            .text)
    }

    /// DanyWhere: [`transcribe`](Self::transcribe) with the language and the
    /// word list's replacements, for redoing a dictation for another profile
    /// (`profile_redo`). Never touches a live decode, which may belong to a
    /// dictation in progress.
    pub fn transcribe_batch(
        &self,
        audio: Vec<f32>,
        settings: &AppSettings,
    ) -> Result<Transcription> {
        self.complete(Instant::now(), audio, LiveEnd::none(), settings)
    }

    /// Transcribe a finished recording: what its live decode produced, or a
    /// batch run of the whole recording when there is no live result.
    pub fn transcribe_recording(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
    ) -> Result<Transcription> {
        let started = Instant::now();
        let live = self.finalize_live(samples.len())?;
        self.complete(started, samples, live, settings)
    }

    /// DanyWhere: [`transcribe_recording`](Self::transcribe_recording) for
    /// the text section of a recording cut for a spoken instruction
    /// (`dictation_flow::instruction`): its live decode ended at the cut.
    /// Keeps the model loaded even when it unloads right after use: the
    /// instruction is transcribed with it next, and the dictation's end
    /// unloads it once both sections are dealt with, the instruction heard
    /// or not (`dictation_flow::ports::Transcribe::release_model`).
    pub fn transcribe_text_section(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
    ) -> Result<Transcription> {
        let started = Instant::now();
        let live = self.finalize_live(samples.len())?;
        self.complete_with(started, samples, live, false, settings)
    }

    /// The final text of one transcription, from its live result or else a
    /// batch run of `audio`. Every transcription finishes here.
    fn complete(
        &self,
        started: Instant,
        audio: Vec<f32>,
        live: LiveEnd,
        settings: &AppSettings,
    ) -> Result<Transcription> {
        self.complete_with(started, audio, live, true, settings)
    }

    /// [`complete`](Self::complete); `unload`: unload the model afterwards
    /// if it unloads right after use.
    fn complete_with(
        &self,
        started: Instant,
        audio: Vec<f32>,
        live: LiveEnd,
        unload: bool,
        settings: &AppSettings,
    ) -> Result<Transcription> {
        let LiveEnd {
            outcome: live,
            previewed_by_server,
        } = live;
        #[cfg(debug_assertions)]
        if danywhere_core::env_vars::env_var("DANYWHERE_FORCE_TRANSCRIPTION_FAILURE").is_some() {
            return Err(anyhow::anyhow!(
                "Simulated transcription failure (DANYWHERE_FORCE_TRANSCRIPTION_FAILURE)"
            ));
        }

        let audio_len = audio.len();
        debug!("Audio vector length: {}", audio_len);
        if audio.is_empty() {
            debug!("Empty audio vector");
            if unload {
                self.maybe_unload_immediately("empty audio");
            }
            return Ok(Transcription {
                text: String::new(),
                language: None,
                word_replacements: Vec::new(),
                model_id: None,
                takes_vocabulary: false,
                cut_short: None,
                server: None,
            });
        }

        let outcome = match live {
            Some(outcome) => outcome,
            None => self.decode_batch(audio, settings)?,
        };
        let language = outcome
            .setup
            .spoken_language(outcome.model_detected_language.as_deref());
        let model_id = outcome.model_id.clone();
        let takes_vocabulary = outcome.setup.takes_vocabulary;
        let cut_short = outcome.cut_short;
        // DanyWhere: what a DanyWhere server had to do with the text
        // (`recognition`): what its runs say, and for a text no run of the
        // engines here says anything of (the worker's own stream), why this
        // computer wrote it. A preview in the server sent it the recording
        // whoever wrote the text.
        let server = outcome
            .server
            .clone()
            .or_else(|| self.server_part_here(false));
        let server = if previewed_by_server {
            StepServer::heard_by_a_server(server)
        } else {
            server
        };
        let (final_result, word_replacements) = finish_text(outcome, settings);

        let translation_note = if settings.translate_to_english {
            " (translated)"
        } else {
            ""
        };
        // Real-time factor. Input PCM is 16 kHz mono, so audio length in seconds
        // is samples / 16000. `speedup` is audio_secs / elapsed_secs — e.g. 4.00x
        // means transcribed 4x faster than real time
        let elapsed_secs = started.elapsed().as_secs_f64();
        let audio_secs = audio_len as f64 / 16_000.0;
        let speedup = real_time_factor(audio_secs, elapsed_secs);
        info!(
            "Transcription completed in {:.2}s for {:.2}s of audio ({:.2}x real-time){}",
            elapsed_secs, audio_secs, speedup, translation_note
        );

        if final_result.is_empty() {
            info!("Transcription result is empty");
        } else {
            info!(
                "Transcription result: {}",
                danywhere_core::redaction::redact_text(&final_result)
            );
        }

        if unload {
            self.maybe_unload_immediately("transcription");
        }

        Ok(Transcription {
            text: final_result,
            language: Some(language),
            word_replacements,
            model_id: Some(model_id),
            takes_vocabulary,
            cut_short,
            server,
        })
    }

    /// Decode a whole clip with the loaded model, loading it first if a load
    /// is under way.
    fn decode_batch(&self, audio: Vec<f32>, settings: &AppSettings) -> Result<RunOutcome> {
        // A cancel from here on (during the model-load wait or chunk planning
        // included) stops every run of this transcription.
        let mark = self.engine.cancel_mark();
        self.touch_activity();
        let batch = self.batch_context(&audio, settings)?;
        self.transcribe_cpp(mark, batch, audio)
    }

    /// Waits out any model load, then reads what a batch transcription of
    /// `audio` with `settings` runs with: the loaded model, the settings,
    /// and the language resolved for it.
    fn batch_context(&self, audio: &[f32], settings: &AppSettings) -> Result<BatchContext> {
        {
            let mut is_loading = self.is_loading.lock().unwrap();
            while *is_loading {
                is_loading = self.loading_condvar.wait(is_loading).unwrap();
            }
        }
        let Some(info) = self.loaded_info() else {
            // DanyWhere: typed for a model without files here, which only a
            // server could have held (`server_dictation`).
            return Err(self.not_loaded_error(&settings.selected_model));
        };

        let settings = settings.clone();
        // Validate against the model that's actually loaded (which can differ
        // from settings.selected_model when a caller loaded a specific model —
        // e.g. the --transcribe-file path's --model), not the persisted
        // selection.
        let active_model = self
            .get_current_model()
            .unwrap_or_else(|| settings.selected_model.clone());
        let plan = self.language_plan(&settings, &active_model, &info);
        let setup = self.setup_for(&info, &settings, &plan, audio);
        Ok(BatchContext {
            info,
            settings,
            active_model,
            setup,
        })
    }

    /// How a transcription on `model_id` picks its language, decided before
    /// any audio. Computed fresh each time and never written back to
    /// settings, so the persisted intent survives switching models and back.
    fn language_plan(&self, settings: &AppSettings, model_id: &str, info: &LoadedInfo) -> Plan {
        let model = self.model_manager.get_model_info(model_id);
        crate::language_detection::plan_for(
            settings,
            model.as_ref(),
            info.capabilities.supports_streaming,
            self.server_needs_language(),
        )
    }

    /// Resolves `plan` with the transcription's `audio` into the run setup
    /// every run of it uses. Detection runs only for a detect plan.
    fn setup_for(
        &self,
        info: &LoadedInfo,
        settings: &AppSettings,
        plan: &Plan,
        audio: &[f32],
    ) -> RunSetup {
        // No VAD pass when the detector isn't there to use the speech.
        let speech = if !plan.detects() {
            Some(Vec::new())
        } else if self.model_manager.language_detector_path().is_some() {
            Some(self.detection_speech(settings, audio))
        } else {
            None
        };
        let language = plan.decide(speech.as_deref(), |speech, allowed| {
            let path = self
                .model_manager
                .language_detector_path()
                .ok_or(IdentifyError::Missing)?;
            self.language_detector
                .identify(&path, speech, allowed)
                .map_err(IdentifyError::Failed)
        });
        info!(
            "Transcription language: {} ({:?})",
            language.intent(),
            language.source
        );
        run_setup(info, settings, language)
    }

    /// The first window of speech in `audio`: silence is always cut out by
    /// VAD first, whatever `vad_enabled` says, so the window is all speech.
    fn detection_speech(&self, settings: &AppSettings, audio: &[f32]) -> Vec<f32> {
        create_smoothed_detector(settings.vad_backend, &self.host.paths)
            .and_then(|mut vad| {
                speech_head(
                    &mut vad,
                    audio,
                    settings.language_detection_window_samples(),
                )
            })
            .unwrap_or_else(|e| {
                warn!("Language detection: VAD failed: {e:#}");
                Vec::new()
            })
    }

    fn transcribe_cpp(
        &self,
        mark: CancelMark,
        batch: BatchContext,
        audio: Vec<f32>,
    ) -> Result<RunOutcome> {
        let BatchContext {
            info,
            settings,
            active_model,
            setup,
        } = batch;
        // `mark` covers every chunk, so a cancel between two stops the rest.
        // A failed chunk fails the whole transcription.
        let (transcripts, setup) =
            match batch_decode(policy::traits_of(&info), settings.long_form_chunking) {
                BatchDecode::Chunked => ChunkedDecode::decode_clip(
                    self,
                    mark,
                    ChunkSetup::Ready(Box::new(setup)),
                    audio,
                    &active_model,
                    settings.vad_backend,
                )
                .map_err(engine_error)?,
                BatchDecode::Whole => {
                    let transcript = self
                        .run_batch(mark, audio, &setup.run_options, &active_model)
                        .map_err(engine_error)?;
                    (vec![transcript], setup)
                }
            };
        let Joined {
            text,
            model_detected_language,
            cut_short,
            server,
        } = join_chunks(transcripts);
        Ok(RunOutcome {
            setup,
            text,
            model_detected_language,
            model_id: active_model,
            cut_short,
            server,
        })
    }

    /// One batch run of a transcription that began at `mark`, so a cancel
    /// since then stops it. Keeps the idle watcher from unloading the model
    /// between the runs of a chunked transcription.
    fn run_batch(
        &self,
        mark: CancelMark,
        pcm: Vec<f32>,
        run_options: &RunOptions,
        active_model: &str,
    ) -> Result<Decoded, EngineError> {
        self.touch_activity();
        // DanyWhere: by the engine that holds the model (`recognition`).
        self.run_piece(mark, pcm, run_options)
            .inspect_err(|e| {
                if !matches!(e, EngineError::Cancelled) {
                    self.forget_model_if_engine_dropped(active_model, &e.to_string());
                }
            })
            .map(|mut decoded| {
                if echoes_vocabulary(&decoded.transcript.text, &run_options.vocabulary) {
                    info!("The model returned the custom words, not speech; dropping them");
                    decoded.transcript.text.clear();
                }
                decoded
            })
    }
}

/// What a batch transcription runs with, read once before its first run.
struct BatchContext {
    info: LoadedInfo,
    settings: AppSettings,
    active_model: String,
    setup: RunSetup,
}

// DanyWhere: a finished transcription, a value of the core since the
// dictation ports were cleaned (`transcription_result`).
use danywhere_core::transcription_result::{CutShort, Transcription};

// DanyWhere: what a DanyWhere server had to do with a transcription.
use danywhere_core::history_versions::StepServer;

/// DanyWhere: what a recording's live side left when the recording ended.
struct LiveEnd {
    /// What the live decode produced; `None`: there is no usable live
    /// result, and the recording is transcribed in batch.
    outcome: Option<RunOutcome>,
    /// The recording's preview ran in a DanyWhere server, which got the
    /// recording for it.
    previewed_by_server: bool,
}

impl LiveEnd {
    /// Of audio that was no recording with a live side: a file, an entry
    /// transcribed again.
    fn none() -> Self {
        Self {
            outcome: None,
            previewed_by_server: false,
        }
    }
}

/// What one transcription decoded (live or in batch), with how its runs were
/// set up, which post-processing needs to know.
struct RunOutcome {
    setup: RunSetup,
    text: String,
    /// The language the model itself detected, if it reported one.
    model_detected_language: Option<String>,
    /// DanyWhere: the id of the model that decoded it.
    model_id: String,
    /// DanyWhere: a run stopped before the end of its audio, and why.
    cut_short: Option<CutShort>,
    /// DanyWhere: what a DanyWhere server had to do with its runs
    /// (`StepServer::of_runs`); `None` without a server set.
    server: Option<StepServer>,
}

/// One transcription's final text: its output language resolved, then
/// post-processed. DanyWhere: with what the word list replaced in it.
fn finish_text(
    outcome: RunOutcome,
    settings: &AppSettings,
) -> (
    String,
    Vec<danywhere_core::dictation_context::WordReplacement>,
) {
    let RunOutcome {
        setup,
        text,
        model_detected_language,
        ..
    } = outcome;
    let output_language = setup.output_language(settings, model_detected_language);
    debug!("Output language evidence: {:?}", output_language);
    post_process_transcription_text_reporting(text, settings, &output_language, &setup.languages)
}

/// How every run of one transcription (each chunk, or a whole clip) is
/// configured on the loaded model, and what post-processing needs to know.
struct RunSetup {
    run_options: RunOptions,
    /// The language every run uses, and how it was chosen.
    language: LanguageDecision,
    languages: Vec<String>,
    applied_language_hint: Option<String>,
    output_was_translated: bool,
    /// DanyWhere: the model takes the word lists as vocabulary
    /// (`LoadedInfo::supports_vocabulary`).
    takes_vocabulary: bool,
}

impl RunSetup {
    /// The language the runs were in. When the model decided, the language
    /// it reported (if any).
    fn spoken_language(&self, model_detected_language: Option<&str>) -> LanguageDecision {
        let mut decision = self.language.clone();
        if decision.language.is_none() {
            decision.language = model_detected_language
                .filter(|language| !language.is_empty() && *language != "auto")
                .map(str::to_string);
        }
        decision
    }

    /// What the output language is known to be, given the model's own
    /// detection when it reported one.
    fn output_language(
        &self,
        settings: &AppSettings,
        model_detected_language: Option<String>,
    ) -> OutputLanguageEvidence {
        with_model_detected_language(
            resolve_output_language_evidence(
                settings,
                self.applied_language_hint.as_deref(),
                self.language.source == LanguageSource::Detected,
                &self.languages,
                self.output_was_translated,
            ),
            model_detected_language,
        )
    }
}

/// The loaded model's live capabilities (cheap GGUF-metadata reads) are the
/// source of truth, not the ModelManager copy; translate is gated on what the
/// model advertises.
fn run_setup(info: &LoadedInfo, settings: &AppSettings, language: LanguageDecision) -> RunSetup {
    let model_supports_translate = info.capabilities.supports_translate;
    let languages = info.capabilities.languages.clone();
    debug!(
        "transcribe-cpp model '{}' on '{}': initial_prompt={}, vocabulary={}, translate={}, languages={:?}",
        settings.selected_model,
        info.backend,
        info.supports_initial_prompt,
        info.supports_vocabulary,
        model_supports_translate,
        languages
    );

    let run_plan = transcribe_cpp_run_plan(
        settings.translate_to_english,
        language.intent(),
        &languages,
        model_supports_translate,
    );
    let output_was_translated = run_plan.target_language.as_deref() == Some("en");
    let applied_language_hint = run_plan.language.clone();
    if applied_language_hint.is_none()
        && matches!(
            language.source,
            LanguageSource::Detected | LanguageSource::Fallback
        )
    {
        if let Some(chosen) = &language.language {
            warn!(
                "Language '{}' isn't one the loaded model advertises ({:?}); it runs without a language",
                chosen, languages
            );
        }
    }
    // The model wasn't told a language, so record what it reports instead.
    let language = if applied_language_hint.is_none() && language.language.is_some() {
        LanguageDecision {
            language: None,
            source: LanguageSource::Model,
        }
    } else {
        language
    };

    let run_options = RunOptions {
        task: run_plan.task,
        language: run_plan.language,
        target_language: run_plan.target_language,
        vocabulary: vocabulary_for_model(info.supports_vocabulary, settings),
        ..Default::default()
    };

    debug!(
        "transcribe-cpp run: task={:?}, language={:?}, vocabulary_terms={}",
        run_options.task,
        run_options.language,
        run_options.vocabulary.len()
    );

    RunSetup {
        run_options,
        language,
        languages,
        applied_language_hint,
        output_was_translated,
        takes_vocabulary: info.supports_vocabulary,
    }
}

/// A batch run's error: a cancel stays recognisable as one.
fn engine_error(e: EngineError) -> anyhow::Error {
    match e {
        EngineError::Cancelled => EngineError::Cancelled.into(),
        e @ EngineError::ServerNeeded { .. } => without_files::engine_error_as_is(e),
        e => anyhow::anyhow!("transcribe-cpp transcription failed: {}", e),
    }
}

/// One transcription's text from its chunks, in order, and the model's
/// detected language (Whisper's audio-based LID, auto mode only; `None` when a
/// language hint was passed). Chunks that disagree leave it unknown. A single
/// transcript passes through untouched.
fn join_chunks(decoded: Vec<Decoded>) -> Joined {
    let model_detected_language = agreed_language(&decoded);
    let cut_short = CutShort::of_runs(decoded.iter().map(|d| d.cut_short));
    let server = StepServer::of_runs(decoded.iter().map(|d| d.server.clone()));
    let text = match <[Decoded; 1]>::try_from(decoded) {
        Ok([one]) => one.transcript.text,
        Err(many) => chunking::join_transcripts(
            &many
                .iter()
                .map(|d| d.transcript.text.as_str())
                .collect::<Vec<_>>(),
        ),
    };
    Joined {
        text,
        model_detected_language,
        cut_short,
        server,
    }
}

/// One transcription's chunks joined ([`join_chunks`]).
#[derive(Debug)]
struct Joined {
    text: String,
    model_detected_language: Option<String>,
    /// DanyWhere: a chunk's run stopped before the end of its audio
    /// (`CutShort::of_runs`).
    cut_short: Option<CutShort>,
    /// DanyWhere: what a DanyWhere server had to do with the chunks' runs
    /// (`StepServer::of_runs`).
    server: Option<StepServer>,
}

/// The language every chunk's model reported, if they all agree.
fn agreed_language(decoded: &[Decoded]) -> Option<String> {
    let mut detected = decoded.iter().map(|d| d.transcript.language.clone());
    detected
        .next()
        .flatten()
        .filter(|first| detected.all(|language| language.as_ref() == Some(first)))
}

/// Sends the overlay's live text. `confirms_while_recording`: its source
/// confirms text while the recording runs (DanyWhere: the preview's model),
/// which the overlay shows by a paler tentative part.
fn emit_stream_text(
    events: &dyn EventSink,
    committed: &str,
    tentative: &str,
    confirms_while_recording: bool,
) {
    events.send(CoreEvent::StreamText {
        committed: committed.to_string(),
        tentative: tentative.to_string(),
        confirms_while_recording,
    });
}

fn lock_perf(perf: &Mutex<StreamPerf>) -> MutexGuard<'_, StreamPerf> {
    perf.lock().unwrap_or_else(|e| e.into_inner())
}

struct StreamPerf {
    feed_count: u64,
    emit_count: u64,
    streamed_samples: u64,
    stream_compute_elapsed: Duration,
    last_log: Instant,
    latest_revision: i32,
    latest_input_received_ms: i64,
    latest_audio_committed_ms: i64,
    latest_buffered_ms: i64,
}

impl StreamPerf {
    fn new() -> Self {
        Self {
            feed_count: 0,
            emit_count: 0,
            streamed_samples: 0,
            stream_compute_elapsed: Duration::ZERO,
            last_log: Instant::now(),
            latest_revision: 0,
            latest_input_received_ms: 0,
            latest_audio_committed_ms: 0,
            latest_buffered_ms: 0,
        }
    }

    fn record_feed(&mut self, samples: usize) {
        self.feed_count += 1;
        self.streamed_samples += samples as u64;
    }

    fn record_compute(&mut self, elapsed: Duration) {
        self.stream_compute_elapsed += elapsed;
    }

    fn record_update(&mut self, update: &transcribe_cpp::StreamUpdate) {
        self.latest_revision = update.revision;
        self.latest_input_received_ms = update.input_received_ms;
        self.latest_audio_committed_ms = update.audio_committed_ms;
        self.latest_buffered_ms = update.buffered_ms;
    }

    fn record_emit(&mut self) {
        self.emit_count += 1;
    }

    fn maybe_log(&mut self) {
        if self.last_log.elapsed() < STREAM_PERF_LOG_INTERVAL {
            return;
        }

        let audio_secs = self.audio_secs();
        let compute_secs = self.compute_secs();
        debug!(
            "Live preview perf: {:.2}s streamed audio, {:.2}s model compute ({:.2}x real-time), \
             input_received={:.2}s, committed_audio={:.2}s, buffered={}ms, revision={}, \
             {} frames fed, {} updates emitted",
            audio_secs,
            compute_secs,
            real_time_factor(audio_secs, compute_secs),
            self.latest_input_received_ms as f64 / 1000.0,
            self.latest_audio_committed_ms as f64 / 1000.0,
            self.latest_buffered_ms,
            self.latest_revision,
            self.feed_count,
            self.emit_count,
        );
        self.last_log = Instant::now();
    }

    fn log_finalized(&self, chars: usize) {
        let audio_secs = self.audio_secs();
        let compute_secs = self.compute_secs();
        info!(
            "Live preview finalized in {:.2}s model compute for {:.2}s streamed audio ({:.2}x real-time): \
             input_received={:.2}s, committed_audio={:.2}s, buffered={}ms, revision={}, \
             {} frames fed, {} updates emitted, {} chars",
            compute_secs,
            audio_secs,
            real_time_factor(audio_secs, compute_secs),
            self.latest_input_received_ms as f64 / 1000.0,
            self.latest_audio_committed_ms as f64 / 1000.0,
            self.latest_buffered_ms,
            self.latest_revision,
            self.feed_count,
            self.emit_count,
            chars
        );
    }

    fn audio_secs(&self) -> f64 {
        self.streamed_samples as f64 / 16_000.0
    }

    fn compute_secs(&self) -> f64 {
        self.stream_compute_elapsed.as_secs_f64()
    }
}

fn real_time_factor(audio_secs: f64, compute_secs: f64) -> f64 {
    if compute_secs > 0.0 {
        audio_secs / compute_secs
    } else {
        0.0
    }
}

/// Resolve how confidently Handy knows the language of the text produced by a
/// transcription run. The UI language is deliberately not part of this
/// decision.
fn resolve_output_language_evidence(
    settings: &AppSettings,
    applied_language_hint: Option<&str>,
    detected: bool,
    supported_languages: &[String],
    translated_to_english: bool,
) -> OutputLanguageEvidence {
    if translated_to_english {
        return OutputLanguageEvidence::TranslatedToEnglish;
    }

    // Stored language intent is only evidence when this specific engine run
    // actually received the hint. Some multilingual engines (notably Parakeet
    // V3) always auto-detect and ignore Handy's selection; transcribe-cpp also
    // drops a requested hint when the loaded model does not advertise it.
    if let Some(language) = applied_language_hint.filter(|lang| !lang.is_empty() && *lang != "auto")
    {
        if detected {
            return OutputLanguageEvidence::Detected(language.to_string());
        }
        if settings.selected_language != "auto"
            && danywhere_core::model_spec::canonical_language_code(&settings.selected_language)
                == danywhere_core::model_spec::canonical_language_code(language)
        {
            return OutputLanguageEvidence::UserSelected(language.to_string());
        }

        // The engine may have required a concrete fallback even though the
        // user's persisted language was auto or unsupported.
        return OutputLanguageEvidence::ModelConstrained(language.to_string());
    }

    // A single-language model has a known output language without needing a
    // selectable language hint.
    if let [language] = supported_languages {
        return OutputLanguageEvidence::ModelConstrained(language.clone());
    }

    OutputLanguageEvidence::Unknown
}

/// Upgrade [`OutputLanguageEvidence::Unknown`] with the language the model
/// itself detected during the run (audio-based LID, e.g. Whisper in auto
/// mode). Stronger evidence resolved before the run is never overridden.
fn with_model_detected_language(
    evidence: OutputLanguageEvidence,
    detected: Option<String>,
) -> OutputLanguageEvidence {
    match (evidence, detected) {
        (OutputLanguageEvidence::Unknown, Some(language))
            if !language.is_empty() && language != "auto" =>
        {
            OutputLanguageEvidence::ModelDetected(language)
        }
        (evidence, _) => evidence,
    }
}

/// DanyWhere: whether the model `wanted` has to be loaded before it is used:
/// nothing is loaded, a reload is pending, or another model is loaded (a
/// dictation into an app whose profile has another model, or the first one
/// after it). A file job in progress (`job_active`) keeps the model it holds.
pub(crate) fn needs_model_load(
    wanted: &str,
    loaded: Option<&str>,
    engine_loaded: bool,
    reload_pending: bool,
    job_active: bool,
) -> bool {
    if reload_pending || !engine_loaded {
        return true;
    }
    if job_active {
        return false;
    }
    !wanted.is_empty() && loaded != Some(wanted)
}

/// Custom words for transcribe-cpp's `vocabulary` slot, in priority order:
/// the active additional word list, then the global one. Empty for models
/// without Feature::Vocabulary, which would warn on every run and rely on
/// fuzzy correction instead.
fn vocabulary_for_model(supports_vocabulary: bool, settings: &AppSettings) -> Vec<String> {
    if supports_vocabulary {
        danywhere_core::word_lists::merged_vocabulary(settings)
    } else {
        Vec::new()
    }
}

/// Whether `text` is the custom words read back instead of a transcript. A
/// model that takes them as a prompt can answer audio with no speech in it by
/// repeating the list, or the end of it, in order.
fn echoes_vocabulary(text: &str, vocabulary: &[String]) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let said = words(text);
    // Walk the text once, finding the custom words in the order of the list.
    let (mut at, mut found, mut covered, mut terms) = (0, 0, 0, 0);
    for term in vocabulary.iter().map(|term| words(term)) {
        if term.is_empty() {
            continue;
        }
        terms += 1;
        if let Some(offset) = said[at..].windows(term.len()).position(|w| w == term) {
            at += offset + term.len();
            found += 1;
            covered += term.len();
        }
    }
    // A sentence that uses a few custom words is speech. Three or more of
    // them in list order, with next to nothing else, is the list. DanyWhere:
    // so is a list of two read back whole (2026-11-26, "DanyWhere, BeThLi"
    // from a second of the start sound); one word alone can be said.
    let needed = terms.clamp(2, 3);
    found >= needed && covered * 4 >= said.len() * 3
}

struct TranscribeCppRunPlan {
    task: Task,
    language: Option<String>,
    target_language: Option<String>,
}

/// Build the transcribe-cpp language/task options shared by batch and live
/// streaming paths.
fn transcribe_cpp_run_plan(
    translate_to_english: bool,
    effective_language: &str,
    model_languages: &[String],
    model_supports_translate: bool,
) -> TranscribeCppRunPlan {
    let requested_language = match effective_language {
        "auto" => None,
        other => Some(other.to_string()),
    };
    // Only pass a language the loaded model actually advertises (per
    // capabilities().languages); otherwise auto-detect rather than failing with
    // UNSUPPORTED_LANGUAGE. Language-agnostic models report an empty list, so
    // they always stay on auto.
    let language = requested_language.filter(|lang| model_languages.iter().any(|l| l == lang));
    let (task, target_language) = cpp_translation_task(
        translate_to_english,
        model_supports_translate,
        language.as_deref(),
    );

    TranscribeCppRunPlan {
        task,
        language,
        target_language,
    }
}

// DanyWhere: the app uses `post_process_transcription_text_reporting`; the
// tests keep this shorter form.
#[cfg(test)]
fn post_process_transcription_text(
    raw: String,
    settings: &AppSettings,
    output_language: &OutputLanguageEvidence,
    supported_languages: &[String],
) -> String {
    post_process_transcription_text_reporting(raw, settings, output_language, supported_languages).0
}

/// DanyWhere: [`post_process_transcription_text`], also reporting what the
/// word list replaced (`dictation_context` tells the LLM). Since Handy's
/// fuzzy replacement no longer runs (it turned correct words into list
/// entries, "Bild" into "Build"), the list replaces nothing and the report is
/// empty; History keeps what it replaced in older entries.
pub(crate) fn post_process_transcription_text_reporting(
    raw: String,
    settings: &AppSettings,
    output_language: &OutputLanguageEvidence,
    supported_languages: &[String],
) -> (
    String,
    Vec<danywhere_core::dictation_context::WordReplacement>,
) {
    let text =
        post_process_transcription_text_inner(raw, settings, output_language, supported_languages);
    (text, Vec::new())
}

fn post_process_transcription_text_inner(
    raw: String,
    settings: &AppSettings,
    output_language: &OutputLanguageEvidence,
    supported_languages: &[String],
) -> String {
    fail_open_text_transform(raw, |raw| {
        // Last-resort language evidence: confidence-gated detection from the
        // transcribed text itself, constrained to the model's languages. Only
        // consulted when it can change the outcome (built-in gated fillers).
        let output_language = match output_language {
            OutputLanguageEvidence::Unknown
                if settings.filler_word_removal_enabled
                    && settings.custom_filler_words.is_none() =>
            {
                match detect_output_language(&raw, supported_languages) {
                    Some(language) => {
                        debug!("Text-based language detection resolved '{}'", language);
                        OutputLanguageEvidence::TextDetected(language)
                    }
                    None => OutputLanguageEvidence::Unknown,
                }
            }
            other => other.clone(),
        };

        // Decided from the text, since mixed Mandarin/English is often
        // detected as English; Japanese is never rewritten.
        let raw = match chinese_variety_for_text(&raw, &output_language) {
            Some(variety) => convert_chinese_script(&raw, variety, settings.chinese_script),
            None => raw,
        };

        // DanyWhere: no fuzzy replacement by the word lists here any more;
        // only a model that takes them as vocabulary uses them.
        let without_fillers = remove_filler_words(
            &raw,
            &output_language,
            &settings.custom_filler_words,
            settings.filler_word_removal_enabled,
        );

        let text = normalize_transcription_output(&without_fillers);
        // Short, wordless clips often come back as just "." or "?".
        if text.chars().any(char::is_alphanumeric) {
            text
        } else {
            String::new()
        }
    })
}

/// Converts live-preview text into the configured Chinese script as it
/// streams, by the same rule as the final paste so the two agree.
struct PreviewScript {
    script: ChineseScript,
    output_language: OutputLanguageEvidence,
}

impl PreviewScript {
    fn new(script: ChineseScript, output_language: &OutputLanguageEvidence) -> Self {
        Self {
            script,
            output_language: output_language.clone(),
        }
    }

    /// Converts the model's raw committed/tentative text. Always fed the raw
    /// text, never a previous conversion.
    fn convert(&self, committed: &str, tentative: &str) -> (String, String) {
        let text = format!("{committed}{tentative}");
        match chinese_variety_for_text(&text, &self.output_language) {
            Some(variety) => (
                convert_chinese_script(committed, variety, self.script),
                convert_chinese_script(tentative, variety, self.script),
            ),
            None => (committed.to_string(), tentative.to_string()),
        }
    }
}

/// Optional text cleanup must never discard a successful model result. The
/// transform is pure and owns its input, so recovering the untouched text is
/// safe even if a bug in custom-word or filler filtering unwinds.
fn fail_open_text_transform<F>(raw: String, transform: F) -> String
where
    F: FnOnce(String) -> String,
{
    let fallback = raw.clone();
    match catch_unwind(AssertUnwindSafe(|| transform(raw))) {
        Ok(processed) => processed,
        Err(payload) => {
            error!(
                "Optional transcription text post-processing panicked: {}; using the raw transcription",
                panic_payload_message(payload.as_ref())
            );
            fallback
        }
    }
}

/// Decide a transcribe-cpp run's task + translation target from settings.
///
/// "Translate to English" only fires where the model advertises translation.
/// Unlike transcribe-rs (which forces the target to English itself when its
/// `translate` flag is set), transcribe-cpp requires an explicit
/// `target_language`: a null target defaults to the *source*, so a non-English
/// source silently becomes e.g. es→es and Canary rejects the unadvertised pair.
/// An English source is skipped entirely — en→en is not a real translation, and
/// it's reachable by default since auto-detect-less models coerce intent to "en".
///
/// Returns `(task, target_language)` ready to drop into `RunOptions`.
fn cpp_translation_task(
    translate_to_english: bool,
    model_supports_translate: bool,
    source_language: Option<&str>,
) -> (Task, Option<String>) {
    let translate_to_en =
        translate_to_english && model_supports_translate && source_language != Some("en");
    if translate_to_en {
        (Task::Translate, Some("en".to_string()))
    } else {
        (Task::Transcribe, None)
    }
}

/// Drain a stream command channel, ignoring fed audio, until the caller
/// finalizes or cancels. Used when streaming can't actually run (model not
/// loaded / not streaming-capable) so the finalize handshake still completes
/// and the caller falls back to batch transcription.
fn drain_until_finalize(rx: mpsc::Receiver<StreamCmd>) {
    while let Ok(cmd) = rx.recv() {
        match cmd {
            StreamCmd::Feed(_) => {}
            StreamCmd::Finalize { reply, .. } => {
                let _ = reply.send(Ok(None));
                break;
            }
            StreamCmd::Cancel => break,
        }
    }
}

/// Log the compute devices transcribe-cpp registers.
///
/// Devices are listed by a transcription worker process (see
/// [`crate::engine_supervisor`]), so GPU driver initialization never runs in
/// the app process. Listing opens the GPU, which on macOS loads ggml's Metal
/// library and compiles it when the system shader cache does not hold it yet
/// (the first launch after an install or update), so the app calls this from
/// a background thread instead of its startup path.
pub fn report_compute_devices(tm: &TranscriptionManager) {
    if transcribe_gpu_disabled_for_host() {
        warn!(
            "Windows x64 build is running under emulation on an ARM64 host; \
             disabling transcribe.cpp GPU acceleration and using CPU"
        );
    }
    match transcribe_compute_devices(&tm.engine) {
        Ok(devices) => info!(
            "transcribe-cpp initialized with {} compute device(s): [{}]",
            devices.len(),
            devices
                .iter()
                .map(|d| format!("{} ({})", d.name, d.kind))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Err(e) => warn!("transcribe-cpp compute devices are unavailable: {}", e),
    }
}

/// Human-readable list of the transcribe-cpp compute devices, for the
/// `--list-devices` flag. The reported `index` is the value to pass to
/// `--device-index`. Errors if the devices could not be listed.
pub fn describe_compute_devices(tm: &TranscriptionManager) -> Result<Vec<String>> {
    Ok(transcribe_compute_devices(&tm.engine)?
        .into_iter()
        .map(|d| {
            let idx = d
                .index
                .map(|i| i.to_string())
                .unwrap_or_else(|| "-".to_string());
            let vram_mb = d.memory_total / (1024 * 1024);
            format!(
                "index={} kind={} name={} vram={}MB",
                idx,
                d.kind,
                d.label(),
                vram_mb
            )
        })
        .collect())
}

/// Map Handy's whisper accelerator setting to a transcribe-cpp [`Backend`].
///
/// `Auto` lets the library pick the best device (with CPU fallback), while
/// `Cpu` forces strict CPU. `Gpu` only remains as the companion setting for an
/// exact device; without a valid exact device it has the retired generic GPU
/// state's new Auto semantics. An emulated x64 process on Windows ARM64 forces
/// strict CPU for every setting.
fn select_transcribe_backend(setting: TranscribeAcceleratorSetting) -> Backend {
    select_transcribe_backend_for_host(setting, transcribe_gpu_disabled_for_host())
}

fn select_transcribe_backend_for_host(
    setting: TranscribeAcceleratorSetting,
    gpu_disabled: bool,
) -> Backend {
    match effective_transcribe_accelerator(setting, gpu_disabled) {
        TranscribeAcceleratorSetting::Cpu => Backend::Cpu,
        TranscribeAcceleratorSetting::Auto | TranscribeAcceleratorSetting::Gpu => Backend::Auto,
    }
}

/// The device the worker loads on for the user's persisted GPU choice
/// (`stored`, with the setting `Gpu`): a GPU chosen from the speech helper's
/// list by its name (`speech_devices::chosen_name`), or transcribe.cpp's own
/// key as releases up to 0.9.9 stored it, until the app adopts its name
/// (`speech_devices::adopted_choice`). Registry indices and handles are
/// process-local, so neither is ever stored. The worker falls back to
/// automatic selection if that device is gone; a host whose GPU the app
/// leaves alone (`gpu_disabled`) gets none.
fn worker_device_for_host(
    setting: TranscribeAcceleratorSetting,
    stored: Option<&str>,
    gpu_disabled: bool,
) -> DeviceSelector {
    if gpu_disabled || setting != TranscribeAcceleratorSetting::Gpu {
        return DeviceSelector::Auto;
    }
    match stored {
        None => DeviceSelector::Auto,
        Some(stored) => match crate::speech_devices::chosen_name(stored) {
            Some(name) => DeviceSelector::Name(name),
            None => DeviceSelector::Key(stored.to_string()),
        },
    }
}

/// A GPU the choice "Hardware Acceleration" offers: one of the speech
/// helper's (`speech_devices::accelerators`). `id` is what the setting
/// `transcribe_gpu_device` stores for it (`speech_devices::choice_key`);
/// `total_vram_mb` is 0 where the driver doesn't say.
#[derive(Serialize, Clone, Debug, Type)]
pub struct GpuDeviceOption {
    pub id: String,
    pub name: String,
    pub total_vram_mb: usize,
}

fn transcribe_gpu_disabled_for_host() -> bool {
    emulation::is_windows_x64_emulated_on_arm64()
}

fn effective_transcribe_accelerator(
    setting: TranscribeAcceleratorSetting,
    gpu_disabled: bool,
) -> TranscribeAcceleratorSetting {
    if gpu_disabled {
        TranscribeAcceleratorSetting::Cpu
    } else {
        setting
    }
}

/// The compute devices the latest worker listed. On a host without GPU
/// access every worker is CPU-only, so it lists no GPU.
fn transcribe_compute_devices(engine: &EngineSupervisor) -> Result<Vec<DeviceInfo>> {
    engine
        .devices()
        .ok_or_else(|| anyhow::anyhow!("compute devices could not be listed (see the log for why)"))
}

/// The user's GPU choice `stored` as the name of the GPU that
/// transcribe.cpp's own key names, among the devices the latest worker
/// listed (`speech_devices::adopted_choice`): how a choice made before the
/// list came from the speech helper is kept. `None` where there is nothing
/// to adopt, or the worker doesn't list that GPU now.
pub fn adopted_gpu_choice(tm: &TranscriptionManager, stored: &str) -> Option<String> {
    let devices = transcribe_compute_devices(&tm.engine).ok()?;
    crate::speech_devices::adopted_choice(stored, &devices)
}

pub(crate) fn available_transcribe_accelerators(gpu_disabled: bool) -> Vec<String> {
    if gpu_disabled {
        vec!["cpu".to_string()]
    } else {
        vec!["auto".to_string(), "cpu".to_string(), "gpu".to_string()]
    }
}

/// What the choice "Hardware Acceleration" offers on this host.
#[derive(Serialize, Clone, Debug, Type)]
pub struct AvailableAccelerators {
    pub transcribe: Vec<String>,
    pub gpu_devices: Vec<GpuDeviceOption>,
}

#[cfg(test)]
mod loading_tests {
    use super::*;
    use std::sync::PoisonError;

    #[test]
    fn a_load_that_panics_still_ends_the_load_so_no_transcription_waits_for_ever() {
        let is_loading = Arc::new(Mutex::new(true));
        let loading_condvar = Arc::new(Condvar::new());
        let loading = LoadingGuard {
            is_loading: Arc::clone(&is_loading),
            loading_condvar: Arc::clone(&loading_condvar),
        };
        let load = load_in_background(loading, || panic!("a model load that panics (test)"));
        assert!(load.join().is_err());
        let still_loading = *is_loading.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(!still_loading, "the load flag stays set after a panic");
    }

    #[test]
    fn a_load_that_returns_ends_the_load() {
        let is_loading = Arc::new(Mutex::new(true));
        let loading = LoadingGuard {
            is_loading: Arc::clone(&is_loading),
            loading_condvar: Arc::new(Condvar::new()),
        };
        load_in_background(loading, || {}).join().unwrap();
        assert!(!*is_loading.lock().unwrap());
    }
}

/// Where a model is held, as the log names it.
fn holder_name(holder: Engine) -> &'static str {
    match holder {
        Engine::Worker => "the transcription worker",
        Engine::Sharplight => "Sharplight",
        // A DanyWhere server or a Sharplight server.
        Engine::Server => "a server",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use transcribe_cpp::Transcript;

    #[test]
    fn a_server_is_named_without_its_kind() {
        // The same engine runs pieces in a DanyWhere server and in a
        // Sharplight server.
        assert_eq!(holder_name(Engine::Server), "a server");
        assert_eq!(holder_name(Engine::Worker), "the transcription worker");
        assert_eq!(holder_name(Engine::Sharplight), "Sharplight");
    }

    fn chunk(text: &str, cut_short: Option<CutShort>) -> Decoded {
        Decoded {
            transcript: Transcript {
                text: text.to_string(),
                ..Default::default()
            },
            cut_short,
            server: None,
        }
    }

    /// DanyWhere: a chunk whose run stopped early keeps its text and marks
    /// the whole transcription; the chunks after it still count.
    #[test]
    fn a_chunk_cut_short_marks_the_transcription_and_keeps_every_text() {
        let joined = join_chunks(vec![
            chunk("First part.", None),
            chunk("Second part.", Some(CutShort::Repetition)),
            chunk("Third part.", None),
        ]);
        assert_eq!(joined.cut_short, Some(CutShort::Repetition));
        for part in ["First part.", "Second part.", "Third part."] {
            assert!(joined.text.contains(part), "{part} in {:?}", joined.text);
        }
        let one = join_chunks(vec![chunk("Only part.", Some(CutShort::Limit))]);
        assert_eq!(
            (one.text.as_str(), one.cut_short),
            ("Only part.", Some(CutShort::Limit))
        );
        let both = join_chunks(vec![
            chunk("One.", Some(CutShort::Limit)),
            chunk("Two.", Some(CutShort::Repetition)),
        ]);
        assert_eq!(both.cut_short, Some(CutShort::Repetition));
        let whole = join_chunks(vec![chunk("One.", None), chunk("Two.", None)]);
        assert_eq!(whole.cut_short, None);
    }

    /// The recorder hands its frames to the router through the core's port
    /// (`LiveFrames`), and they reach a stream only while one is open.
    #[test]
    fn the_router_takes_the_recorders_frames_only_while_a_stream_is_open() {
        let router = StreamRouter::new();
        let frames: &dyn LiveFrames = &router;

        frames.feed(&[0.5; 4]);
        let (rx, _cancelled) = router.open();
        frames.feed(&[0.25; 4]);
        router.clear();
        frames.feed(&[0.75; 4]);

        let fed: Vec<Vec<f32>> = rx
            .try_iter()
            .filter_map(|command| match command {
                StreamCmd::Feed(frame) => Some(frame),
                _ => None,
            })
            .collect();
        assert_eq!(fed, vec![vec![0.25; 4]]);
    }

    fn languages(codes: &[&str]) -> Vec<String> {
        codes.iter().map(|code| (*code).to_string()).collect()
    }

    #[test]
    fn normal_hosts_preserve_every_transcribe_accelerator_setting() {
        for setting in [
            TranscribeAcceleratorSetting::Auto,
            TranscribeAcceleratorSetting::Cpu,
            TranscribeAcceleratorSetting::Gpu,
        ] {
            assert_eq!(effective_transcribe_accelerator(setting, false), setting);
        }
        assert_eq!(
            available_transcribe_accelerators(false),
            ["auto", "cpu", "gpu"]
        );
        assert_eq!(
            select_transcribe_backend_for_host(TranscribeAcceleratorSetting::Auto, false),
            Backend::Auto
        );
        assert_eq!(
            select_transcribe_backend_for_host(TranscribeAcceleratorSetting::Cpu, false),
            Backend::Cpu
        );
        assert_eq!(
            select_transcribe_backend_for_host(TranscribeAcceleratorSetting::Gpu, false),
            Backend::Auto
        );
    }

    #[test]
    fn the_worker_gets_the_gpu_chosen_from_the_helpers_list_by_its_name() {
        use TranscribeAcceleratorSetting::*;
        let chosen = r#"{"name":"NVIDIA GeForce RTX 4060 Laptop GPU"}"#;
        assert_eq!(
            worker_device_for_host(Gpu, Some(chosen), false),
            DeviceSelector::Name("NVIDIA GeForce RTX 4060 Laptop GPU".to_string())
        );
        // transcribe.cpp's own key, stored before and not adopted yet.
        let older = r#"["vulkan","id","0000:01:00.0"]"#;
        assert_eq!(
            worker_device_for_host(Gpu, Some(older), false),
            DeviceSelector::Key(older.to_string())
        );
        assert_eq!(worker_device_for_host(Auto, Some(chosen), false), DeviceSelector::Auto);
        assert_eq!(worker_device_for_host(Cpu, Some(chosen), false), DeviceSelector::Auto);
        assert_eq!(worker_device_for_host(Gpu, None, false), DeviceSelector::Auto);
        assert_eq!(worker_device_for_host(Gpu, Some(chosen), true), DeviceSelector::Auto);
    }

    #[test]
    fn emulated_x64_on_arm64_forces_every_transcribe_setting_to_cpu() {
        for setting in [
            TranscribeAcceleratorSetting::Auto,
            TranscribeAcceleratorSetting::Cpu,
            TranscribeAcceleratorSetting::Gpu,
        ] {
            assert_eq!(
                effective_transcribe_accelerator(setting, true),
                TranscribeAcceleratorSetting::Cpu
            );
            assert_eq!(
                select_transcribe_backend_for_host(setting, true),
                Backend::Cpu
            );
        }
        assert_eq!(available_transcribe_accelerators(true), ["cpu"]);
    }

    #[test]
    fn optional_text_transform_falls_back_to_raw_text_after_panic() {
        let raw = "原始轉錄。".to_string();
        let result = fail_open_text_transform(raw.clone(), |_| {
            panic!("simulated optional cleanup failure")
        });

        assert_eq!(result, raw);
    }

    #[test]
    fn the_word_lists_never_replace_words_after_transcription() {
        // DanyWhere: Handy's fuzzy replacement (edit distance and Soundex)
        // turned correct words into list entries, "Bild" into "Build" and
        // "dann eher" into "DanyWhere"; a model without vocabulary now keeps
        // the text as it heard it, a misheard name too.
        let settings = AppSettings {
            custom_words: vec!["Build".to_string(), "DanyWhere".to_string()],
            filler_word_removal_enabled: false,
            ..Default::default()
        };
        let evidence = OutputLanguageEvidence::UserSelected("de".to_string());
        for said in [
            "Schau dir das Bild an.",
            "Das wird dann eher verwirrend.",
            "Ich nutze Deniware.",
        ] {
            let (text, replaced) = post_process_transcription_text_reporting(
                said.to_string(),
                &settings,
                &evidence,
                &languages(&["de"]),
            );
            assert_eq!(text, said);
            assert!(replaced.is_empty(), "{said}: {replaced:?}");
        }

        // Nor does the active additional list.
        let text = post_process_transcription_text(
            "we pay with chargebee".to_string(),
            &with_work_list(&[], &["ChargeBee"], true),
            &OutputLanguageEvidence::UserSelected("en".to_string()),
            &languages(&["en"]),
        );
        assert_eq!(text, "we pay with chargebee");
    }

    #[test]
    fn non_chinese_output_is_never_converted() {
        let settings = AppSettings {
            chinese_script: ChineseScript::TraditionalTw,
            ..Default::default()
        };
        for evidence in [
            OutputLanguageEvidence::ModelDetected("ja".to_string()),
            OutputLanguageEvidence::UserSelected("en".to_string()),
            OutputLanguageEvidence::TranslatedToEnglish,
        ] {
            let result = post_process_transcription_text(
                "学校に行きます".to_string(),
                &settings,
                &evidence,
                &languages(&["zh", "ja", "en"]),
            );

            assert_eq!(result, "学校に行きます", "{evidence:?}");
        }
    }

    #[test]
    fn mixed_chinese_english_detected_as_english_is_converted() {
        // #2239: Whisper tags mixed Mandarin/English runs as English.
        let settings = AppSettings {
            chinese_script: ChineseScript::TraditionalTw,
            filler_word_removal_enabled: false,
            ..Default::default()
        };
        let result = post_process_transcription_text(
            "欸我跟你说，我今天早上本来想要去咖啡厅工作，结果一打开电脑就发现，Oh my god, I forgot to charge my laptop last night.".to_string(),
            &settings,
            &OutputLanguageEvidence::ModelDetected("en".to_string()),
            &languages(&["zh", "en", "ja"]),
        );

        assert_eq!(
            result,
            "欸我跟你說，我今天早上本來想要去咖啡廳工作，結果一打開電腦就發現，Oh my god, I forgot to charge my laptop last night."
        );
    }

    #[test]
    fn preview_converts_mixed_text_but_not_japanese() {
        let preview = PreviewScript::new(
            ChineseScript::TraditionalTw,
            &OutputLanguageEvidence::Unknown,
        );
        assert_eq!(
            preview.convert("我跟你说，", "I forgot my laptop"),
            ("我跟你說，".to_string(), "I forgot my laptop".to_string())
        );
        assert_eq!(
            preview.convert("学校に", "行きます"),
            ("学校に".to_string(), "行きます".to_string())
        );
    }

    #[test]
    fn auto_detected_chinese_text_is_converted() {
        let settings = AppSettings {
            chinese_script: ChineseScript::Simplified,
            filler_word_removal_enabled: false,
            ..Default::default()
        };
        let result = post_process_transcription_text(
            "我們今天下午一起去學校圖書館看書，然後再去吃晚飯。".to_string(),
            &settings,
            &OutputLanguageEvidence::Unknown,
            &languages(&["zh", "en", "ja"]),
        );

        assert_eq!(result, "我们今天下午一起去学校图书馆看书，然后再去吃晚饭。");
    }

    #[test]
    fn portuguese_transcription_does_not_use_english_ui_filler_words() {
        let settings = AppSettings {
            app_language: "en".to_string(),
            selected_language: "pt-BR".to_string(),
            ..Default::default()
        };
        let supported = languages(&["en", "pt"]);
        let evidence =
            resolve_output_language_evidence(&settings, Some("pt"), false, &supported, false);

        let result = post_process_transcription_text(
            "eu vi um carro".to_string(),
            &settings,
            &evidence,
            &supported,
        );

        assert_eq!(
            evidence,
            OutputLanguageEvidence::UserSelected("pt".to_string())
        );
        assert_eq!(result, "eu vi um carro");
    }

    #[test]
    fn norwegian_alias_is_recorded_as_user_selected_evidence() {
        let settings = AppSettings {
            selected_language: "no".to_string(),
            ..Default::default()
        };

        let evidence = resolve_output_language_evidence(
            &settings,
            Some("nb"),
            false,
            &languages(&["nb"]),
            false,
        );

        assert_eq!(
            evidence,
            OutputLanguageEvidence::UserSelected("nb".to_string())
        );
    }

    #[test]
    fn auto_language_without_detection_skips_gated_filler_removal() {
        let settings = AppSettings {
            selected_language: "auto".to_string(),
            ..Default::default()
        };
        let evidence = resolve_output_language_evidence(
            &settings,
            None,
            false,
            &languages(&["en", "pt"]),
            false,
        );

        // Too short for a reliable text detection, so the gated "um" must
        // survive; the universal "uhm" is removed regardless.
        let result = post_process_transcription_text(
            "um uhm ok".to_string(),
            &settings,
            &evidence,
            &languages(&["en", "pt"]),
        );

        assert_eq!(evidence, OutputLanguageEvidence::Unknown);
        assert_eq!(result, "um ok");
    }

    #[test]
    fn unknown_evidence_with_confident_text_detection_removes_gated_fillers() {
        let settings = AppSettings {
            selected_language: "auto".to_string(),
            ..Default::default()
        };

        let result = post_process_transcription_text(
            "um so the weather forecast said it would probably rain throughout the whole weekend"
                .to_string(),
            &settings,
            &OutputLanguageEvidence::Unknown,
            &languages(&["en", "pt", "es", "de"]),
        );

        assert_eq!(
            result,
            "so the weather forecast said it would probably rain throughout the whole weekend"
        );
    }

    #[test]
    fn unknown_evidence_with_portuguese_text_preserves_um() {
        let settings = AppSettings {
            selected_language: "auto".to_string(),
            ..Default::default()
        };

        let result = post_process_transcription_text(
            "eu vi um carro na rua ontem de manhã quando fui ao mercado".to_string(),
            &settings,
            &OutputLanguageEvidence::Unknown,
            &languages(&["en", "pt", "es", "de"]),
        );

        assert_eq!(
            result,
            "eu vi um carro na rua ontem de manhã quando fui ao mercado"
        );
    }

    #[test]
    fn model_detected_language_upgrades_unknown_evidence_only() {
        assert_eq!(
            with_model_detected_language(OutputLanguageEvidence::Unknown, Some("en".to_string())),
            OutputLanguageEvidence::ModelDetected("en".to_string())
        );
        assert_eq!(
            with_model_detected_language(OutputLanguageEvidence::Unknown, Some("auto".to_string())),
            OutputLanguageEvidence::Unknown
        );
        assert_eq!(
            with_model_detected_language(OutputLanguageEvidence::Unknown, None),
            OutputLanguageEvidence::Unknown
        );
        assert_eq!(
            with_model_detected_language(
                OutputLanguageEvidence::UserSelected("pt".to_string()),
                Some("en".to_string())
            ),
            OutputLanguageEvidence::UserSelected("pt".to_string())
        );
    }

    #[test]
    fn auto_language_uses_single_language_model_as_evidence() {
        let settings = AppSettings {
            selected_language: "auto".to_string(),
            ..Default::default()
        };

        let evidence =
            resolve_output_language_evidence(&settings, None, false, &languages(&["en"]), false);

        assert_eq!(
            evidence,
            OutputLanguageEvidence::ModelConstrained("en".to_string())
        );
    }

    #[test]
    fn unsupported_explicit_language_uses_model_fallback_as_evidence() {
        let settings = AppSettings {
            selected_language: "pt".to_string(),
            ..Default::default()
        };

        let evidence = resolve_output_language_evidence(
            &settings,
            Some("en"),
            false,
            &languages(&["en", "de"]),
            false,
        );

        assert_eq!(
            evidence,
            OutputLanguageEvidence::ModelConstrained("en".to_string())
        );
    }

    #[test]
    fn ignored_user_language_is_not_output_evidence() {
        let settings = AppSettings {
            // Parakeet V3 ignores language hints and auto-detects even when a
            // selection from the previously active model remains persisted.
            selected_language: "en".to_string(),
            ..Default::default()
        };
        let supported = languages(&["en", "de", "pt"]);

        let evidence = resolve_output_language_evidence(&settings, None, false, &supported, false);
        assert_eq!(evidence, OutputLanguageEvidence::Unknown);

        let result = post_process_transcription_text(
            "eu vi um carro".to_string(),
            &settings,
            &evidence,
            &supported,
        );
        assert_eq!(result, "eu vi um carro");
    }

    #[test]
    fn unapplied_transcribe_cpp_language_is_not_output_evidence() {
        let settings = AppSettings {
            selected_language: "en".to_string(),
            ..Default::default()
        };
        let supported = languages(&[]);
        let plan = transcribe_cpp_run_plan(false, "en", &supported, false);

        assert_eq!(plan.language, None);
        assert_eq!(
            resolve_output_language_evidence(
                &settings,
                plan.language.as_deref(),
                false,
                &supported,
                false,
            ),
            OutputLanguageEvidence::Unknown
        );
    }

    #[test]
    fn translated_output_is_treated_as_english() {
        let settings = AppSettings {
            selected_language: "pt".to_string(),
            ..Default::default()
        };

        let evidence = resolve_output_language_evidence(
            &settings,
            Some("pt"),
            false,
            &languages(&["en", "pt"]),
            true,
        );

        assert_eq!(evidence, OutputLanguageEvidence::TranslatedToEnglish);
    }

    #[test]
    fn transcribe_cpp_run_plan_skips_english_translation() {
        let plan = transcribe_cpp_run_plan(true, "en", &languages(&["en", "es"]), true);

        assert!(matches!(plan.task, Task::Transcribe));
        assert_eq!(plan.language.as_deref(), Some("en"));
        assert_eq!(plan.target_language, None);
    }

    #[test]
    fn transcribe_cpp_run_plan_translates_supported_non_english() {
        let plan = transcribe_cpp_run_plan(true, "es", &languages(&["en", "es"]), true);

        assert!(matches!(plan.task, Task::Translate));
        assert_eq!(plan.language.as_deref(), Some("es"));
        assert_eq!(plan.target_language.as_deref(), Some("en"));
    }

    #[test]
    fn transcribe_cpp_run_plan_requires_model_translation_support() {
        let plan = transcribe_cpp_run_plan(true, "es", &languages(&["en", "es"]), false);

        assert!(matches!(plan.task, Task::Transcribe));
        assert_eq!(plan.language.as_deref(), Some("es"));
        assert_eq!(plan.target_language, None);
    }

    fn with_work_list(global: &[&str], work: &[&str], active: bool) -> AppSettings {
        AppSettings {
            selected_language: "en".to_string(),
            custom_words: global.iter().map(|w| w.to_string()).collect(),
            word_lists: vec![danywhere_core::word_lists::WordList {
                id: "work".to_string(),
                name: "Work".to_string(),
                words: work.iter().map(|w| w.to_string()).collect(),
            }],
            active_word_list_id: active.then(|| "work".to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn the_model_gets_the_active_word_list_before_the_global_one() {
        let settings = with_work_list(&["Sayuri", "Jira"], &["Jira", "Confluence"], true);
        assert_eq!(
            vocabulary_for_model(true, &settings),
            vec!["Jira", "Confluence", "Sayuri"]
        );
        let inactive = with_work_list(&["Sayuri"], &["Jira"], false);
        assert_eq!(vocabulary_for_model(true, &inactive), vec!["Sayuri"]);
        assert!(vocabulary_for_model(false, &settings).is_empty());
    }

    /// A loaded model with or without `Feature::Vocabulary`.
    fn loaded_info(supports_vocabulary: bool) -> LoadedInfo {
        LoadedInfo {
            arch: "test".to_string(),
            variant: "test".to_string(),
            backend: "cpu".to_string(),
            device: "cpu".to_string(),
            on_gpu: false,
            capabilities: transcribe_cpp::Capabilities {
                native_sample_rate: 16000,
                languages: languages(&["en"]),
                translate_target_languages: Vec::new(),
                max_timestamp_kind: Default::default(),
                supports_language_detect: true,
                supports_translate: false,
                supports_streaming: false,
                supports_spec_decode: false,
                max_audio_ms: 0,
            },
            supports_initial_prompt: supports_vocabulary,
            supports_long_form: false,
            supports_vocabulary,
        }
    }

    /// DanyWhere: whether the model took the word lists goes with every
    /// run's setup, so the transcription can say it (`word_list_check`).
    #[test]
    fn the_run_setup_says_whether_the_model_takes_the_word_lists() {
        let settings = with_work_list(&["Sayuri"], &[], false);
        let language = || LanguageDecision {
            language: Some("en".to_string()),
            source: LanguageSource::Selected,
        };
        let whisper = run_setup(&loaded_info(true), &settings, language());
        assert!(whisper.takes_vocabulary);
        assert_eq!(whisper.run_options.vocabulary, vec!["Sayuri"]);
        let parakeet = run_setup(&loaded_info(false), &settings, language());
        assert!(!parakeet.takes_vocabulary);
        assert!(parakeet.run_options.vocabulary.is_empty());
        // Without words the model still takes vocabulary: no candidates
        // either way.
        let without_words = run_setup(&loaded_info(true), &AppSettings::default(), language());
        assert!(without_words.takes_vocabulary);
    }

    #[test]
    fn custom_words_read_back_are_not_a_transcript() {
        let words = [
            "Handy",
            "Qwen",
            "VRAM",
            "Claude",
            "Opus",
            "Codex",
            "GPT-6.1 Sol",
        ]
        .map(String::from);

        // The shapes Qwen3-ASR returned for recordings of room noise (#2498).
        for echo in [
            "Handy Qwen VRAM Claude Opus Codex GPT-6.1 Sol.",
            "手 Handy Qwen VRAM Claude Opus Codex GPT-6.1 Sol.",
            // Only the end of the list, as with a long one.
            "Claude Opus Codex GPT-6.1 Sol",
            // With a word of its own in front.
            "Ich bin ein Handy Qwen VRAM Claude Opus Codex GPT-6.1 Sol",
        ] {
            assert!(echoes_vocabulary(echo, &words), "{echo}");
        }

        for speech in [
            "",
            "Okay.",
            "I asked Claude to compare Opus and Codex on my Handy fork.",
            // Too few of them to tell from someone saying them.
            "Claude Opus",
            "GPT-6.1 Sol",
            // Not the order of the list.
            "Codex, Opus, Claude",
        ] {
            assert!(!echoes_vocabulary(speech, &words), "{speech}");
        }
        assert!(!echoes_vocabulary("Handy Qwen VRAM", &[]));
    }

    /// DanyWhere: a list of two custom words read back whole is the list
    /// too (2026-11-26: Dev's text section before a spoken instruction, a
    /// second of the start sound, came back as "DanyWhere, BeThLi", its two
    /// custom words, and went to History and the provider as the dictation).
    #[test]
    fn a_short_list_read_back_whole_is_not_a_transcript() {
        let two = ["DanyWhere", "BeThLi"].map(String::from);
        for echo in [
            "DanyWhere, BeThLi",
            "DanyWhere, BeThLi.",
            "danywhere bethli",
        ] {
            assert!(echoes_vocabulary(echo, &two), "{echo}");
        }
        for speech in [
            "DanyWhere",
            "BeThLi",
            // Not the order of the list.
            "BeThLi, DanyWhere",
            "Ich habe DanyWhere und BeThLi heute weiterentwickelt.",
        ] {
            assert!(!echoes_vocabulary(speech, &two), "{speech}");
        }
        // One custom word alone is something someone can say.
        let one = ["DanyWhere"].map(String::from);
        assert!(!echoes_vocabulary("DanyWhere", &one));
    }
}

impl Drop for TranscriptionManager {
    fn drop(&mut self) {
        // Skip shutdown unless this is the very last clone. TranscriptionManager
        // is cloned by initiate_model_load() and the watcher thread — those
        // clones dropping must not kill the watcher. The watcher thread holds
        // its own clone, so current_model_id's strong_count is always >= 2 while
        // the watcher is alive. (current_model_id is only ever cloned along with
        // the manager; shutdown_signal is not, since the watcher also holds a
        // standalone clone of it.) When it reaches 1, only this instance
        // remains and we can safely shut down.
        if Arc::strong_count(&self.current_model_id) > 1 {
            return;
        }

        // Signal the watcher thread to shutdown
        self.shutdown_signal.store(true, Ordering::Relaxed);

        // Wait for the thread to finish gracefully.
        // Use match instead of unwrap to avoid panicking if the mutex is
        // poisoned — a panic inside Drop calls abort().
        let mut guard = match self.watcher_handle.lock() {
            Ok(g) => g,
            Err(e) => {
                warn!("Recovered poisoned watcher_handle mutex during TranscriptionManager drop — a panic occurred earlier this session");
                e.into_inner()
            }
        };
        if let Some(handle) = guard.take() {
            if let Err(e) = handle.join() {
                warn!("Failed to join idle watcher thread: {:?}", e);
            } else {
                debug!("Idle watcher thread joined successfully");
            }
        }
    }
}

/// DanyWhere: which model a use has to load first (`app_profiles`).
#[cfg(test)]
mod model_load_tests {
    use super::needs_model_load;

    #[test]
    fn loads_when_nothing_is_loaded_or_a_reload_is_pending() {
        assert!(needs_model_load("parakeet", None, false, false, false));
        assert!(needs_model_load(
            "parakeet",
            Some("parakeet"),
            true,
            true,
            false
        ));
        assert!(!needs_model_load(
            "parakeet",
            Some("parakeet"),
            true,
            false,
            false
        ));
    }

    #[test]
    fn replaces_another_loaded_model() {
        assert!(needs_model_load(
            "whisper",
            Some("parakeet"),
            true,
            false,
            false
        ));
        assert!(needs_model_load("whisper", None, true, false, false));
    }

    #[test]
    fn keeps_the_model_a_file_job_holds_and_an_empty_wish_changes_nothing() {
        assert!(!needs_model_load(
            "whisper",
            Some("parakeet"),
            true,
            false,
            true
        ));
        assert!(!needs_model_load("", Some("parakeet"), true, false, false));
    }
}

/// DanyWhere: a manager without the app, for tests here and of the
/// background jobs (layer rework, step 1e-a).
#[cfg(test)]
pub(crate) mod testing {
    use super::{TranscriptionHost, TranscriptionManager};
    use crate::model::ModelManager;
    use danywhere_core::app_paths::{AppPaths, SystemDirs};
    use danywhere_core::events::testing::RecordingSink;
    use danywhere_core::live_preview::PreviewEngine;
    use danywhere_core::notice_board::testing::RecordingNotices;
    use danywhere_core::recognition::SharplightRecognition;
    use danywhere_core::settings::testing::MemoryFile;
    use danywhere_core::settings::AppSettings;
    use danywhere_core::speech_server::ServerRecognition;
    use danywhere_core::surface::testing::RecordingSurface;
    use std::path::Path;
    use std::sync::Arc;

    /// What a [`manager`] was given, to look at in a test.
    pub(crate) struct Fakes {
        pub settings: Arc<MemoryFile>,
        pub surface: Arc<RecordingSurface>,
        pub notices: Arc<RecordingNotices>,
        /// What the manager and its models told the frontend.
        pub events: Arc<RecordingSink>,
    }

    /// A manager over the models in the data folder `data` (none
    /// downloaded) with fresh fakes as its host; no microphone records.
    pub(crate) fn manager(data: &Path) -> (TranscriptionManager, Fakes) {
        manager_with_preview(data, None)
    }

    /// [`manager`] with `preview` as the engine that shows a dictation's
    /// words beside its model.
    pub(crate) fn manager_with_preview(
        data: &Path,
        preview: Option<Arc<dyn PreviewEngine>>,
    ) -> (TranscriptionManager, Fakes) {
        build(data, preview, None, None, MemoryFile::default())
    }

    /// [`manager`] with `stored` as its settings and `recognition` as
    /// Sharplight's recognition of whole recordings.
    pub(crate) fn manager_with_recognition(
        data: &Path,
        stored: &AppSettings,
        recognition: Arc<SharplightRecognition>,
    ) -> (TranscriptionManager, Fakes) {
        let stored = serde_json::to_value(stored).expect("settings as JSON");
        build(
            data,
            None,
            Some(recognition),
            None,
            MemoryFile::holding(stored),
        )
    }

    /// [`manager_with_recognition`] with `server` as a DanyWhere server's
    /// recognition of whole recordings.
    pub(crate) fn manager_with_server(
        data: &Path,
        stored: &AppSettings,
        recognition: Arc<SharplightRecognition>,
        server: Arc<ServerRecognition>,
    ) -> (TranscriptionManager, Fakes) {
        let stored = serde_json::to_value(stored).expect("settings as JSON");
        build(
            data,
            None,
            Some(recognition),
            Some(server),
            MemoryFile::holding(stored),
        )
    }

    fn build(
        data: &Path,
        preview: Option<Arc<dyn PreviewEngine>>,
        recognition: Option<Arc<SharplightRecognition>>,
        server: Option<Arc<ServerRecognition>>,
        settings: MemoryFile,
    ) -> (TranscriptionManager, Fakes) {
        let paths = AppPaths::new(
            SystemDirs {
                app_data: Some(data.to_path_buf()),
                ..SystemDirs::default()
            },
            None,
            None,
        );
        let fakes = Fakes {
            settings: Arc::new(settings),
            surface: Arc::new(RecordingSurface::default()),
            notices: Arc::new(RecordingNotices::default()),
            events: Arc::new(RecordingSink::default()),
        };
        let models = Arc::new(
            ModelManager::new(&paths, fakes.events.clone(), fakes.settings.clone())
                .expect("models in a folder of their own"),
        );
        let manager = TranscriptionManager::new(
            models,
            fakes.events.clone(),
            TranscriptionHost {
                settings: fakes.settings.clone(),
                paths,
                surface: fakes.surface.clone(),
                notices: fakes.notices.clone(),
                is_recording: Arc::new(|| false),
                preview,
                recognition,
                server,
            },
        )
        .expect("a transcription manager without the app");
        (manager, fakes)
    }
}

/// DanyWhere: the manager without the app (layer rework, step 1e-a).
#[cfg(test)]
mod without_the_app_tests {
    use super::testing::manager;
    use danywhere_core::notice_board::testing::NoticeCall;
    use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};

    #[test]
    fn a_model_notice_keeps_the_overlay_while_it_shows_a_dictation() {
        let data = tempfile::tempdir().unwrap();
        let (manager, fakes) = manager(data.path());
        let notice = Notice::new(NoticeCode::NoModelSelected, NoticeSource::Dictation);

        manager.raise_no_model_selected();
        fakes.surface.set_session_showing(true);
        manager.raise_no_model_selected();

        assert_eq!(
            fakes.notices.take(),
            vec![
                NoticeCall::Raise(notice.clone()),
                NoticeCall::RaiseWithoutOverlay(notice)
            ]
        );
        assert!(!manager.is_model_loaded());
    }
}

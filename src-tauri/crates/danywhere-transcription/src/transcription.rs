use crate::cancels::Cancels;
use crate::engine_supervisor::EngineSupervisor;
use crate::engine_types::LoadSpec;
use crate::language_detection::identifier::{
    Identifiers, LanguageIdentifier, TranscribeCppIdentifier,
};
use crate::model::ModelManager;
use acceleration::transcribe_gpu_disabled_for_host;
use anyhow::Result;
use danywhere_core::app_paths::AppPaths;
use danywhere_core::events::EventSink;
use danywhere_core::live_preview::PreviewEngine;
use danywhere_core::notice_board::NoticeBoard;
use danywhere_core::recognition::SharplightRecognition;
use danywhere_core::settings::{AppSettings, ModelUnloadTimeout, SettingsFile};
use danywhere_core::speech_server::ServerRecognition;
use danywhere_core::surface::Surface;
use log::{debug, error, info, warn};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

mod acceleration;
// DanyWhere: the piece being spoken, sent to the server before the recording
// ends.
mod ahead;
mod batch;
mod chunked;
pub(crate) mod emulation;
mod job;
mod live;
mod loading;
pub mod policy;
// DanyWhere: the preview's model beside the dictation's (`live_preview`).
mod preview;
// DanyWhere: the dictation's model in the worker or in Sharplight
// (`danywhere_core::recognition`).
mod recognition;
mod run_setup;
mod stream;
mod text;
// DanyWhere: a model without files on this computer, which only the server
// in use holds (`danywhere_core::server_dictation`).
mod without_files;
// DanyWhere: the transcription worker (transcribe.cpp), everything the manager
// has of it alone.
mod worker;

pub use acceleration::{get_available_accelerators, AvailableAccelerators};
pub use job::ChunkControl;
// DanyWhere: a file through the live path without a window (`--stream-file`).
pub use live::{StreamedFile, FRAME_SAMPLES, RECORDING_PACE};
pub use loading::LoadingGuard;
pub use recognition::RecognitionState;
pub use stream::StreamRouter;
pub use worker::{describe_compute_devices, report_compute_devices};

pub(crate) fn panic_payload_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic".to_string()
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
    /// DanyWhere: the speech helper's identifier of the spoken language for
    /// Auto, asked before transcribe.cpp's detector; `None` where the
    /// helper doesn't identify (no helper here, or a computer that doesn't
    /// run it).
    pub language: Option<Arc<dyn LanguageIdentifier>>,
}

#[derive(Clone)]
pub struct TranscriptionManager {
    /// The transcribe-cpp engine: owns the worker process, its model, and
    /// recovery from crashes and hangs.
    engine: EngineSupervisor,
    /// DanyWhere: the person's cancels, which every engine's work heeds.
    cancels: Cancels,
    /// DanyWhere: the same engine as what loads, holds, lets go and runs
    /// the model in the worker (`worker::WorkerEngine`); a test puts a
    /// fake in its place.
    worker: Arc<dyn worker::WorkerEngine>,
    /// DanyWhere: what the worker's model was loaded with, for loading it
    /// on the CPU once the GPU fails it (`worker`).
    worker_spec: Arc<Mutex<Option<LoadSpec>>>,
    /// DanyWhere: no worker takes over what the speech helper fails
    /// (`worker_takes_over`); only a test sets it.
    without_worker: Arc<AtomicBool>,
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
    /// DanyWhere: when the model's own stream first showed text, while a
    /// file streams through the live path (`--stream-file`).
    first_live_text: Arc<live::FirstText>,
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
    /// What identifies the spoken language for Auto, in the order asked:
    /// the speech helper's identifier where it runs, then transcribe.cpp's
    /// detector in this process; each loaded on first use and unloaded with
    /// the model.
    identifiers: Arc<Identifiers>,
}

impl TranscriptionManager {
    /// The transcription with `model_manager`'s models: the model's state
    /// and the live text go to `events`, the rest comes from `host`.
    pub fn new(
        model_manager: Arc<ModelManager>,
        events: Arc<dyn EventSink>,
        host: TranscriptionHost,
    ) -> Result<Self> {
        let cancels = Cancels::default();
        let engine = EngineSupervisor::new(!transcribe_gpu_disabled_for_host(), cancels.clone());
        let identifiers: Vec<Arc<dyn LanguageIdentifier>> = {
            let models = Arc::clone(&model_manager);
            let transcribe_cpp: Arc<dyn LanguageIdentifier> =
                Arc::new(TranscribeCppIdentifier::new(Arc::new(move || {
                    models.language_detector_path()
                })));
            host.language
                .iter()
                .cloned()
                .chain([transcribe_cpp])
                .collect()
        };
        let manager = Self {
            worker: Arc::new(engine.clone()),
            worker_spec: Arc::default(),
            without_worker: Arc::default(),
            engine,
            cancels,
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
            first_live_text: Arc::default(),
            next_stream_worker_id: Arc::new(AtomicU64::new(1)),
            active_stream_worker: Arc::new(AtomicU64::new(0)),
            job_active: Arc::new(AtomicBool::new(false)),
            identifiers: Arc::new(Identifiers::new(identifiers)),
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

    /// DanyWhere: the stored settings, read through the host's file.
    fn stored_settings(&self) -> AppSettings {
        danywhere_core::settings::load(&*self.host.settings)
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

    /// Stop the transcription in progress (a batch run or stream finalize),
    /// and any queued behind it, for an explicit user cancel. The worker doing
    /// it is stopped; the model stays loaded and the next use starts a fresh
    /// worker for it.
    pub fn cancel_transcription(&self) {
        self.engine.cancel();
        // DanyWhere: and the helper's run, where Sharplight holds the model.
        self.cancel_helper();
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
                language: None,
            },
        )
        .expect("a transcription manager without the app");
        (manager, fakes)
    }

    pub(super) fn languages(codes: &[&str]) -> Vec<String> {
        codes.iter().map(|code| (*code).to_string()).collect()
    }

    pub(super) fn with_work_list(global: &[&str], work: &[&str], active: bool) -> AppSettings {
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
}

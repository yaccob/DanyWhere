use crate::cancels::Cancels;
use crate::language_detection::identifier::LanguageIdentifier;
use crate::model::ModelManager;
use anyhow::Result;
use danywhere_core::events::EventSink;
use danywhere_core::live_preview::PreviewEngine;
use danywhere_core::notice_board::NoticeBoard;
use danywhere_core::recognition::SharplightRecognition;
use danywhere_core::settings::{AppSettings, ModelUnloadTimeout, SettingsFile};
use danywhere_core::speech_failure::SpeechFailed;
use danywhere_core::speech_server::ServerRecognition;
use danywhere_core::surface::Surface;
use log::{debug, info, warn};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

/// DanyWhere: how often a dictation that waits for a load looks whether the
/// load told its limit ([`TranscriptionManager::wait_for_load`]).
const LOAD_LOOK_EVERY: Duration = Duration::from_millis(100);

// DanyWhere: the piece being spoken, sent to the server before the recording
// ends.
mod ahead;
mod batch;
mod chunked;
pub(crate) mod emulation;
mod held_back;
mod job;
mod live;
mod loading;
// DanyWhere: the preview's model beside the dictation's (`live_preview`).
#[cfg(test)]
pub(crate) mod press_testing;
mod preview;
// DanyWhere: the dictation's model in this computer's speech helper or on a
// server (`danywhere_core::recognition`).
mod recognition;
mod run_setup;
mod stream;
#[cfg(test)]
mod tapped_secret_tests;
mod text;
// DanyWhere: an unload nobody asked for, put off while a recording runs.
pub(crate) mod unasked_unload;
// DanyWhere: a model without files on this computer, which only the server
// in use holds (`danywhere_core::server_dictation`).
mod without_files;

pub use job::ChunkControl;
// DanyWhere: a file through the live path without a window (`--stream-file`).
pub use live::{StreamedFile, FRAME_SAMPLES, RECORDING_PACE};
pub use loading::LoadingGuard;
pub use recognition::DictationRuns;
pub use stream::StreamRouter;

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
    /// This computer's speech helper, which holds a dictation's model
    /// (`danywhere_core::recognition`); `None` in a test without one.
    pub recognition: Option<Arc<SharplightRecognition>>,
    /// A DanyWhere server's recognition of whole recordings, which holds a
    /// dictation's model instead of this computer where the settings name a
    /// server that offers it (`danywhere_core::speech_server`); `None`
    /// where the app has none.
    pub server: Option<Arc<ServerRecognition>>,
    /// DanyWhere: the speech helper's identifier of the spoken language for
    /// Auto, loaded on first use and unloaded with the model; `None` where no
    /// helper runs.
    pub language: Option<Arc<dyn LanguageIdentifier>>,
}

#[derive(Clone)]
pub struct TranscriptionManager {
    /// DanyWhere: the person's cancels, which every engine's work heeds.
    cancels: Cancels,
    /// DanyWhere: what the speech helper or a server holds (`recognition`).
    sharplight: Arc<recognition::SharplightSide>,
    /// DanyWhere: why the last load failed here, until the next begins
    /// (`without_files`).
    load_failed: Arc<Mutex<Option<SpeechFailed>>>,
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
    /// DanyWhere: when the load under way runs out of its limit, once it
    /// told it ([`load_step`](Self::load_step)); `None` before, and from the
    /// next load's begin on. A dictation that waits for it tells what is
    /// left ([`wait_for_load`](Self::wait_for_load)).
    load_until: Arc<Mutex<Option<Instant>>>,
    reload_model_on_next_use: Arc<AtomicBool>,
    /// Routes real-time audio frames to the active streaming worker; see
    /// [`StreamRouter`]. Shared with the audio recorder so per-frame feeds skip
    /// Tauri state and the manager lock.
    router: Arc<StreamRouter>,
    /// True only while a model's own stream is actually in flight (set once
    /// the stream begins). Used for overlay/UI decisions.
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
    /// DanyWhere: an unload nobody asked for that a recording put off, and
    /// the gate of the preview's begin and unload (`unasked_unload`).
    owed: Arc<Mutex<Option<unasked_unload::Owed>>>,
}

impl TranscriptionManager {
    /// The transcription with `model_manager`'s models: the model's state
    /// and the live text go to `events`, the rest comes from `host`.
    pub fn new(
        model_manager: Arc<ModelManager>,
        events: Arc<dyn EventSink>,
        host: TranscriptionHost,
    ) -> Result<Self> {
        let manager = Self {
            cancels: Cancels::default(),
            sharplight: Arc::default(),
            load_failed: Arc::default(),
            model_manager,
            host,
            events,
            current_model_id: Arc::new(Mutex::new(None)),
            last_activity: Arc::new(AtomicU64::new(Self::now_ms())),
            shutdown_signal: Arc::new(AtomicBool::new(false)),
            watcher_handle: Arc::new(Mutex::new(None)),
            is_loading: Arc::new(Mutex::new(false)),
            loading_condvar: Arc::new(Condvar::new()),
            load_until: Arc::new(Mutex::new(None)),
            reload_model_on_next_use: Arc::new(AtomicBool::new(false)),
            router: Arc::new(StreamRouter::new()),
            stream_active: Arc::new(AtomicBool::new(false)),
            first_live_text: Arc::default(),
            next_stream_worker_id: Arc::new(AtomicU64::new(1)),
            active_stream_worker: Arc::new(AtomicU64::new(0)),
            job_active: Arc::new(AtomicBool::new(false)),
            owed: Arc::default(),
        };

        // DanyWhere: a server the link finds unreachable for a dictation
        // hands a model it holds back to this computer at once, while the
        // person still speaks; once the link reaches it again, the model
        // goes back to it at its next use.
        if let Some(server) = manager.host.server.clone() {
            let away = manager.clone();
            server
                .link()
                .when_away(Arc::new(move || away.server_away()));
            let back = manager.clone();
            server
                .link()
                .when_reached_again(Arc::new(move || back.server_reached_again()));
        }

        // Start the idle watcher
        {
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

                    manager_cloned.unload_if_idle(TranscriptionManager::now_ms());
                }
                debug!("Idle watcher thread shutting down gracefully");
            });
            *manager.watcher_handle.lock().unwrap() = Some(handle);
        }

        Ok(manager)
    }

    /// The idle watcher's look at `now_ms`: unloads the model once it
    /// wasn't used for the time "Unload Model" sets.
    ///
    /// DanyWhere: the decision and the unloading's state change are taken
    /// under the loading lock, which every start of a use takes too and
    /// counts as use under it ([`Self::initiate_model_load`]): a dictation
    /// that starts before the decision calls it off, and one that starts
    /// after it finds the model unloaded and loads it again at once, behind
    /// this unload, while the person speaks. The models beside it (the
    /// language identifier's and the preview's) are let go after the lock,
    /// since the preview waits for its helper's end, which no dictation's
    /// start may wait for; and only where no use began meanwhile, so a
    /// dictation that started keeps its preview: their unload is then owed
    /// until that dictation is over (`unasked_unload`), and each look first
    /// makes up for one owed.
    fn unload_if_idle(&self, now_ms: u64) {
        self.make_up_for_owed_unload(now_ms);
        let settings = self.stored_settings();
        let timeout = settings.model_unload_timeout;

        // Skip Immediately — that variant is handled by
        // maybe_unload_immediately() after each transcription.
        // Treating it as 0s here would unload the model mid-recording.
        if timeout == ModelUnloadTimeout::Immediately {
            return;
        }
        let Some(limit_seconds) = timeout.to_seconds() else {
            return;
        };
        let unload_start = std::time::Instant::now();
        let (letting_go, last) = {
            let is_loading = self
                .is_loading
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // A load under way is a use; it notes its end as one.
            if *is_loading {
                return;
            }
            // While recording or transcribing a file, keep the idle
            // timer fresh so the model is never unloaded mid-session.
            if self.recording_under_way() || self.job_active() {
                self.touch_activity();
                return;
            }
            let last = self.last_activity.load(Ordering::Relaxed);
            let idle_ms = now_ms.saturating_sub(last);
            let limit_ms = limit_seconds * 1000;
            if idle_ms <= limit_ms || !self.is_model_loaded() {
                return;
            }
            info!(
                "Model idle for {}s (limit: {}s), unloading",
                idle_ms / 1000,
                limit_seconds
            );
            (self.unload_dictation_model(), last)
        };
        self.tell_unloaded_unless_loaded_again();
        self.unload_beside_unless(
            || self.last_activity.load(Ordering::Relaxed) != last || self.recording_under_way(),
            now_ms,
        );
        letting_go.wait();
        info!(
            "Model unloaded due to inactivity (took {}ms)",
            unload_start.elapsed().as_millis()
        );
    }

    pub fn is_model_loaded(&self) -> bool {
        // A model stays loaded while it is busy, so a batch run or stream
        // in progress never reads as "unloaded".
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

    /// The compute backend the loaded model runs on, for diagnostics (a run
    /// without a window names it); `None` when no model is loaded.
    pub fn current_backend(&self) -> Option<String> {
        self.loaded_info().map(|info| info.backend)
    }

    /// DanyWhere: a step of work begins now that may take `limit` by its
    /// own limit. On a thread whose runs are a dictation's
    /// ([`runs_of_dictation`](Self::runs_of_dictation)) it is that
    /// dictation's step under way, and "Forward typed keys" holds what was
    /// typed that long (`Surface::work_step`). Elsewhere (the start's load
    /// before the recording shows, a model taken back from a server that
    /// went away, History's jobs) nobody waits for it to insert a text, and
    /// it holds nothing; a dictation that waits for such a load tells what
    /// is left of it itself ([`wait_for_load`](Self::wait_for_load)).
    pub fn work_step(&self, limit: Duration) {
        if let Some(session) = self.steps_of_this_thread() {
            self.host.surface.work_step(session, limit);
        }
    }

    /// DanyWhere: a load begins now that may take `limit` by its own
    /// limit: noted for whoever waits for it
    /// ([`wait_for_load`](Self::wait_for_load)), and the step of the
    /// dictation of this thread, if any ([`work_step`](Self::work_step)).
    pub(crate) fn load_step(&self, limit: Duration) {
        *self
            .load_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Instant::now() + limit);
        self.work_step(limit);
    }

    /// A load begins: the limit of the one before no longer counts.
    pub(crate) fn load_begins(&self) {
        *self
            .load_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Waits until no model load is under way. A dictation's thread tells
    /// what is left of the load's limit as its step, each time a load told
    /// its limit ([`load_step`](Self::load_step)): its text can't come
    /// before the load ends, and the keys typed meanwhile wait as long as
    /// it does, and no longer.
    pub(crate) fn wait_for_load(&self) {
        self.wait_for_load_telling(true);
    }

    /// Whether a model load is under way.
    pub(crate) fn load_under_way(&self) -> bool {
        *self
            .is_loading
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// [`wait_for_load`](Self::wait_for_load) without telling a step: for
    /// the live side of a recording, which holds the keys as long as it
    /// runs by itself, and whose wait told would outlast it.
    pub(crate) fn wait_for_load_quietly(&self) {
        self.wait_for_load_telling(false);
    }

    fn wait_for_load_telling(&self, tells: bool) {
        let dictation = self.steps_of_this_thread().filter(|_| tells);
        let mut told = None;
        let mut is_loading = self
            .is_loading
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        while *is_loading {
            if let Some(session) = dictation {
                drop(is_loading);
                let until = *self
                    .load_until
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                if let Some(until) = until.filter(|until| told != Some(*until)) {
                    told = Some(until);
                    self.host
                        .surface
                        .work_step(session, until.saturating_duration_since(Instant::now()));
                }
                is_loading = self
                    .is_loading
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                if !*is_loading {
                    break;
                }
                // A load's limit is told as it begins: looked at again soon,
                // since the waiting may begin before it.
                is_loading = self
                    .loading_condvar
                    .wait_timeout(is_loading, LOAD_LOOK_EVERY)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            } else {
                is_loading = self
                    .loading_condvar
                    .wait(is_loading)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }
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
    /// and any queued behind it, for an explicit user cancel. The helper's
    /// process doing it is ended; the model stays loaded and the next use
    /// starts a fresh one for it.
    pub fn cancel_transcription(&self) {
        self.cancels.cancel();
        self.cancel_engines();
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
    use crate::language_detection::identifier::LanguageIdentifier;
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
        build(data, preview, None, None, None, MemoryFile::default())
    }

    /// [`manager_with_preview`] with `server` as the recognition of a
    /// server that takes whole recordings; this computer has no model.
    pub(crate) fn manager_previewed_and_transcribed_by(
        data: &Path,
        server: Arc<ServerRecognition>,
        preview: Arc<dyn PreviewEngine>,
    ) -> (TranscriptionManager, Fakes) {
        build(
            data,
            Some(preview),
            None,
            Some(server),
            None,
            MemoryFile::default(),
        )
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
            None,
            MemoryFile::holding(stored),
        )
    }

    /// [`manager_with_recognition`] with `preview` as the engine that shows
    /// a dictation's words beside its model.
    pub(crate) fn manager_with_recognition_and_preview(
        data: &Path,
        stored: &AppSettings,
        recognition: Arc<SharplightRecognition>,
        preview: Arc<dyn PreviewEngine>,
    ) -> (TranscriptionManager, Fakes) {
        let stored = serde_json::to_value(stored).expect("settings as JSON");
        build(
            data,
            Some(preview),
            Some(recognition),
            None,
            None,
            MemoryFile::holding(stored),
        )
    }

    /// [`manager_with_recognition_and_preview`] with `language` as the
    /// identifier of the spoken language, which is let go with the model.
    pub(crate) fn manager_with_recognition_preview_and_identifier(
        data: &Path,
        stored: &AppSettings,
        recognition: Arc<SharplightRecognition>,
        preview: Arc<dyn PreviewEngine>,
        language: Arc<dyn LanguageIdentifier>,
    ) -> (TranscriptionManager, Fakes) {
        let stored = serde_json::to_value(stored).expect("settings as JSON");
        build(
            data,
            Some(preview),
            Some(recognition),
            None,
            Some(language),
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
        manager_with_server_and_preview(data, stored, recognition, server, None)
    }

    /// [`manager_with_server`] with `preview` as the engine that shows a
    /// dictation's words beside its model.
    pub(crate) fn manager_with_server_and_preview(
        data: &Path,
        stored: &AppSettings,
        recognition: Arc<SharplightRecognition>,
        server: Arc<ServerRecognition>,
        preview: Option<Arc<dyn PreviewEngine>>,
    ) -> (TranscriptionManager, Fakes) {
        let stored = serde_json::to_value(stored).expect("settings as JSON");
        build(
            data,
            preview,
            Some(recognition),
            Some(server),
            None,
            MemoryFile::holding(stored),
        )
    }

    fn build(
        data: &Path,
        preview: Option<Arc<dyn PreviewEngine>>,
        recognition: Option<Arc<SharplightRecognition>>,
        server: Option<Arc<ServerRecognition>>,
        language: Option<Arc<dyn LanguageIdentifier>>,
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
                surface: fakes.surface.clone(),
                notices: fakes.notices.clone(),
                is_recording: Arc::new(|| false),
                preview,
                recognition,
                server,
                language,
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

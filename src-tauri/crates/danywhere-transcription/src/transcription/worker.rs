//! DanyWhere: the transcription worker (transcribe.cpp) as the manager uses
//! it: the engine behind [`WorkerEngine`], the compute devices the worker
//! lists, and its own stream of a recording. Nothing else of the manager's
//! runs transcribe.cpp by itself; what several engines share (how a run is
//! set up, where a model is loaded) is not here. This file goes when the
//! worker does.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::Result;
use danywhere_audio::audio_toolkit::OutputLanguageEvidence;
use danywhere_core::settings::AppSettings;
use log::{debug, error, info, warn};

use super::batch::real_time_factor;
use super::run_setup::RunSetup;
use super::stream::emit_stream_text;
use super::text::PreviewScript;
use super::{transcribe_gpu_disabled_for_host, TranscriptionManager};
use crate::cancels::CancelMark;
use crate::engine_supervisor::{
    DeviceInfo, EngineSupervisor, StreamHandle, StreamProgress, Unloading,
};
use crate::engine_types::{Decoded, EngineError, LoadSpec, LoadedInfo, RunOptions, StreamUpdate};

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

impl TranscriptionManager {
    /// Whether the worker takes over the model at `model` when the speech
    /// helper fails it (`danywhere_core::helper_rescue::next`): as long as
    /// there is a worker, unless only Sharplight reads the file
    /// (`danywhere_core::recognition::FileFamily::worker_runs`). A test may
    /// take the worker away, to see what is left without it.
    pub(super) fn worker_takes_over(&self, model: &Path) -> bool {
        let recognition = self.host.recognition.as_ref();
        !self.without_worker.load(Ordering::Relaxed)
            && recognition.is_none_or(|recognition| recognition.worker_runs(model))
    }

    /// Loads `spec` in the worker, and what fails there once more on the
    /// CPU: a GPU without enough free memory refuses the model without
    /// ending the worker, which the supervisor takes for the model's fault.
    /// Not for a device the load names itself.
    pub(super) fn load_in_worker(&self, spec: LoadSpec) -> Result<LoadedInfo, EngineError> {
        let on_cpu = (!spec.pinned() && !spec.cpu_only()).then(|| spec.cpu());
        let loaded = match (self.worker.load(spec.clone()), on_cpu) {
            (Err(error @ EngineError::Cancelled), _) => Err(error),
            (Err(error), Some(on_cpu)) => {
                warn!(
                    "The transcription worker didn't load the model ({error}); it loads it on \
                     the CPU"
                );
                // What the first load said tells more of a model that loads
                // nowhere.
                self.worker.load(on_cpu).map_err(|_| error)
            }
            (loaded, _) => loaded,
        };
        *lock_spec(&self.worker_spec) = loaded.is_ok().then_some(spec);
        loaded
    }

    /// One run in the worker. A run the GPU fails while the worker goes on
    /// (no memory left there) is run again on the CPU, where the model stays
    /// until it is loaded again.
    pub(super) fn run_in_worker(
        &self,
        mark: CancelMark,
        pcm: Vec<f32>,
        run: &RunOptions,
    ) -> Result<Decoded, EngineError> {
        let on_gpu = || self.worker.loaded().is_some_and(|info| info.on_gpu);
        let spec = lock_spec(&self.worker_spec)
            .clone()
            .filter(|spec| !spec.pinned() && on_gpu());
        let Some(spec) = spec else {
            return self.worker.transcribe_since(mark, pcm, run.clone());
        };
        match self.worker.transcribe_since(mark, pcm.clone(), run.clone()) {
            // A crash or a hang the supervisor has tried again by itself, on
            // the CPU in the end.
            Err(error) if !matches!(error, EngineError::Cancelled) && on_gpu() => {
                warn!(
                    "The transcription worker didn't run the audio on the GPU ({error}); it \
                     loads the model on the CPU and runs it there"
                );
                self.worker.load(spec.cpu())?;
                self.worker.transcribe_since(mark, pcm, run.clone())
            }
            result => result,
        }
    }
}

fn lock_spec(spec: &Mutex<Option<LoadSpec>>) -> MutexGuard<'_, Option<LoadSpec>> {
    spec.lock().unwrap_or_else(|e| e.into_inner())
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

/// The compute devices the latest worker listed. On a host without GPU
/// access every worker is CPU-only, so it lists no GPU.
fn transcribe_compute_devices(engine: &EngineSupervisor) -> Result<Vec<DeviceInfo>> {
    engine
        .devices()
        .ok_or_else(|| anyhow::anyhow!("compute devices could not be listed (see the log for why)"))
}

/// A decoded text and the language the model detected in it, if any.
type StreamedText = (String, Option<String>);

/// A stream the model decodes as audio arrives, with preview text emitted
/// to the overlay.
pub(super) struct StreamSession<'a> {
    tm: &'a TranscriptionManager,
    pub(super) model_id: String,
    stream: StreamHandle,
    perf: Arc<Mutex<StreamPerf>>,
    /// In auto mode the model's own LID is the best remaining evidence; the
    /// snapshot is only materialized when it can change the outcome.
    want_language: bool,
}

impl<'a> StreamSession<'a> {
    pub(super) fn begin(
        tm: &'a TranscriptionManager,
        info: &LoadedInfo,
        settings: &AppSettings,
        setup: &RunSetup,
        model_id: &str,
    ) -> Option<Self> {
        let output_language = setup.output_language(settings, None);

        // Feed results arrive on the engine's thread; this callback only
        // converts and emits preview text.
        let perf = Arc::new(Mutex::new(StreamPerf::new()));
        let on_progress = {
            let perf = Arc::clone(&perf);
            let events = Arc::clone(&tm.events);
            // DanyWhere: for `--stream-file`, when its first text showed.
            let first_text = Arc::clone(&tm.first_live_text);
            let preview_script = PreviewScript::new(settings.chinese_script, &output_language);
            move |progress: StreamProgress| {
                let mut perf = lock_perf(&perf);
                perf.record_compute(progress.elapsed);
                perf.record_update(&progress.update);
                if let Some(text) = progress.text {
                    perf.record_emit();
                    let (committed, tentative) =
                        preview_script.convert(&text.committed, &text.tentative);
                    first_text.note(&committed, &tentative);
                    // A model's own stream confirms at the end.
                    emit_stream_text(events.as_ref(), &committed, &tentative, false);
                }
                perf.maybe_log();
            }
        };

        // Run the stream in the engine's worker process. Feeds are queued
        // without waiting; a crashed or hung worker makes finalize report no
        // result, and the caller falls back to batch transcription. The
        // worker streams with transcribe.cpp's stream options as they come:
        // its own commit policy, and the family picks its own streaming
        // strategy (no family-specific ext).
        let stream = match tm
            .engine
            .start_stream(setup.run_options.clone(), on_progress)
        {
            Ok(stream) => stream,
            Err(e) => {
                error!("Failed to begin stream: {}", e);
                tm.forget_model_if_engine_dropped(model_id, &e.to_string());
                return None;
            }
        };

        tm.stream_active.store(true, Ordering::Release);
        info!(
            "Live streaming transcription started (model '{}', backend '{}')",
            model_id, info.backend
        );
        Some(Self {
            tm,
            model_id: model_id.to_string(),
            stream,
            perf,
            want_language: matches!(output_language, OutputLanguageEvidence::Unknown),
        })
    }

    pub(super) fn feed(&mut self, pcm: Vec<f32>) {
        lock_perf(&self.perf).record_feed(pcm.len());
        self.stream.feed(pcm);
    }

    pub(super) fn finish(self) -> Result<Option<StreamedText>, EngineError> {
        let result = match self.stream.finalize(self.want_language) {
            // After finalize the committed prefix holds the full text;
            // display() = committed + tentative is the safe read.
            Ok(Some(finalized)) => {
                let mut perf = lock_perf(&self.perf);
                perf.record_compute(finalized.elapsed);
                perf.record_update(&finalized.update);
                if finalized.text.full.trim().is_empty() {
                    // A stream can miss what a run over the whole recording
                    // finds, so empty text retries in batch.
                    info!("Live transcription produced no text; retrying in batch");
                    Ok(None)
                } else {
                    Ok(Some((finalized.text.full, finalized.language)))
                }
            }
            Ok(None) => {
                error!(
                    "Live transcription could not be finalized; \
                     falling back to batch transcription"
                );
                self.tm.forget_model_if_engine_dropped(
                    &self.model_id,
                    "live transcription failed and the model could not be restarted",
                );
                Ok(None)
            }
            Err(e) => {
                info!("Live transcription finalize stopped: {}", e);
                Err(e)
            }
        };
        let chars = match &result {
            Ok(Some((text, _))) => text.len(),
            _ => 0,
        };
        lock_perf(&self.perf).log_finalized(chars);
        result
    }
}

const STREAM_PERF_LOG_INTERVAL: Duration = Duration::from_secs(5);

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

    fn record_update(&mut self, update: &StreamUpdate) {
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

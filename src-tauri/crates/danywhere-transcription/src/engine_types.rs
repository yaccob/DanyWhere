//! DanyWhere: the speech engine's data in DanyWhere's own types: what a
//! model is loaded on, what a run is asked, what it gives back, what a live
//! stream reports, and the compute devices. The transcription manager, the
//! engine supervisor and the wire to the worker process speak these. Only
//! the worker process (`engine_supervisor/worker.rs`) turns them into
//! transcribe.cpp's types and back, so that taking transcribe.cpp out of the
//! build touches it alone (`scripts/check-layers.ts`,
//! `TRANSCRIBE_CPP_ADAPTERS`).
//!
//! Each type holds what DanyWhere sets or reads, and nothing more: every
//! other field of transcribe.cpp's type keeps transcribe.cpp's default, as
//! it did while DanyWhere handed transcribe.cpp's own types on.

use std::fmt;
use std::path::PathBuf;

use danywhere_core::transcription_result::CutShort;
use serde::{Deserialize, Serialize};

pub use danywhere_core::speech_capabilities::Capabilities;

/// Where the worker loads a model: on the computer's GPU where it has one,
/// else on its CPU (`Auto`), or on the CPU alone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accelerator {
    #[default]
    Auto,
    Cpu,
}

/// What a run does with the speech.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Task {
    /// Writes it in the language spoken.
    #[default]
    Transcribe,
    /// Translates it into [`RunOptions::target_language`].
    Translate,
}

/// What a run of a whole recording, or a stream, is asked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOptions {
    pub task: Task,
    /// The language spoken, as the model names it; `None` leaves it to the
    /// model.
    pub language: Option<String>,
    /// The language a translation goes into (English), only with
    /// [`Task::Translate`].
    pub target_language: Option<String>,
    /// The word lists' terms, the most important first, for a model that
    /// takes them; empty for every other.
    pub vocabulary: Vec<String>,
}

/// A run's text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transcript {
    pub text: String,
    /// The language the model detected, when it reports one.
    pub language: Option<String>,
}

/// Where a live stream stands after a feed or its end.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamUpdate {
    pub result_changed: bool,
    pub is_final: bool,
    pub revision: i32,
    /// The audio fed so far.
    pub input_received_ms: i64,
    /// The audio whose text no longer changes.
    pub audio_committed_ms: i64,
    /// The audio fed and not decoded yet.
    pub buffered_ms: i64,
    pub committed_changed: bool,
    pub tentative_changed: bool,
}

/// A live stream's text: all of it, the part that no longer changes and the
/// part that still may.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamText {
    pub full: String,
    pub committed: String,
    pub tentative: String,
}

/// What kind of compute device the worker lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceType {
    Cpu,
    /// A discrete GPU.
    Gpu,
    /// An integrated GPU.
    Igpu,
    /// An accelerator that can't hold a model on its own.
    Accel,
    Unknown,
}

/// How the worker should pick the device for a [`Request::Load`]. Device
/// handles are process-local, so the parent names devices by stable key or by
/// registry index and the worker resolves them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceSelector {
    Auto,
    /// Persisted identity from [`device_key`]. Falls back to automatic
    /// selection when the device is no longer present.
    Key(String),
    /// Registry index from `--list-devices`. Fails if not a usable device.
    Index(usize),
}

/// What to load, and where. Kept while a model is held, for loading it
/// again another way.
#[derive(Debug, Clone)]
pub struct LoadSpec {
    pub path: PathBuf,
    pub backend: Accelerator,
    pub device: DeviceSelector,
}

impl LoadSpec {
    /// An explicitly chosen device (`--device-index`) never falls back to
    /// CPU: its failures are reported, not hidden.
    pub(crate) fn pinned(&self) -> bool {
        matches!(self.device, DeviceSelector::Index(_))
    }

    pub(crate) fn cpu_only(&self) -> bool {
        self.backend == Accelerator::Cpu
    }

    pub(crate) fn cpu(&self) -> Self {
        Self {
            path: self.path.clone(),
            backend: Accelerator::Cpu,
            device: DeviceSelector::Auto,
        }
    }
}

#[derive(Debug)]
pub enum EngineError {
    /// A cancel stopped the work ([`crate::cancels`]).
    Cancelled,
    /// No model, an engine's error, or a failure nothing recovered from.
    Failed(String),
    /// DanyWhere: the server in use didn't take or didn't run the model
    /// `model`, whose files aren't on this computer, so nothing here can
    /// (`danywhere_core::server_dictation::ServerNeededForModel`).
    ServerNeeded { model: String },
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::Cancelled => f.write_str("transcription was cancelled"),
            EngineError::Failed(message) => f.write_str(message),
            EngineError::ServerNeeded { model } => write!(
                f,
                "the server didn't transcribe with the model '{model}', whose files aren't on this computer"
            ),
        }
    }
}

impl std::error::Error for EngineError {}

/// What a model reads as while an engine holds it, read once at its load.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadedInfo {
    pub arch: String,
    pub variant: String,
    pub backend: String,
    /// Label of the device the model actually bound to.
    pub device: String,
    /// Whether that device is a GPU (a crash there may be the GPU's fault).
    pub on_gpu: bool,
    pub capabilities: Capabilities,
    pub supports_initial_prompt: bool,
    /// Whether the model handles audio longer than its native window in one
    /// run (whisper today); other models' long audio is chunked by Handy.
    pub supports_long_form: bool,
    pub supports_vocabulary: bool,
}

/// A batch run's transcript, and whether the model stopped before the end of
/// the audio.
#[derive(Debug)]
pub struct Decoded {
    pub transcript: Transcript,
    /// `Some`: the model stopped early, and `transcript` is what it decoded
    /// up to there.
    pub cut_short: Option<CutShort>,
    /// DanyWhere: what a DanyWhere server had to do with this run
    /// (`transcription::recognition`): it ran it, or why this computer did;
    /// `None` without a server set. The worker itself knows of no server
    /// and says `None`.
    pub server: Option<danywhere_core::history_versions::StepServer>,
}

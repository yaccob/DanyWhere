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

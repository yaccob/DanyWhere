//! DanyWhere: what the transcription manager and the engines it asks (this
//! computer's speech helper, a server) say to each other: what a model is
//! loaded from, what it reads as while an engine holds it, what a run is
//! asked and what it gives back.

use std::fmt;
use std::path::PathBuf;

use danywhere_core::speech_failure::SpeechFailed;

pub use danywhere_core::speech_capabilities::Capabilities;

/// What a run does with the speech.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Task {
    /// Writes it in the language spoken.
    #[default]
    Transcribe,
    /// Translates it into [`RunOptions::target_language`].
    Translate,
}

/// What a run of a whole recording, or a stream, is asked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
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
    /// DanyWhere: the audio stays on this computer
    /// (`danywhere_core::model_choice::only_here`): no server gets it, also
    /// where one holds the model meanwhile.
    pub only_here: bool,
}

/// A run's text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Transcript {
    pub text: String,
    /// The language the model detected, when it reports one.
    pub language: Option<String>,
}

/// What to load, and where. Kept while a model is held, for loading it
/// again another way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadSpec {
    pub path: PathBuf,
    /// On the CPU, as the setting "Hardware Acceleration" or this kind of
    /// computer wants it (`crate::speech_devices::helper_on_cpu`); else on
    /// the GPU where there is one.
    pub cpu_only: bool,
}

#[derive(Debug)]
pub enum EngineError {
    /// A cancel stopped the work ([`crate::cancels`]).
    Cancelled,
    /// No model is held, or an engine was asked what it can't do.
    Failed(String),
    /// DanyWhere: this computer's speech helper failed a load or a run in
    /// every way there is, with why in what the person can do about it.
    Speech(SpeechFailed),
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
            EngineError::Speech(failed) => failed.fmt(f),
            EngineError::ServerNeeded { model } => write!(
                f,
                "the server didn't transcribe with the model '{model}', which doesn't run on this \
                 computer"
            ),
        }
    }
}

impl std::error::Error for EngineError {}

/// What a model reads as while an engine holds it, read once at its load.
#[derive(Debug, Clone)]
pub struct LoadedInfo {
    /// The family its file's header names (`general.architecture`).
    pub arch: String,
    pub variant: String,
    pub backend: String,
    /// Label of the device the model actually bound to.
    pub device: String,
    /// Whether that device is a GPU (a crash there may be the GPU's fault).
    pub on_gpu: bool,
    pub capabilities: Capabilities,
    /// The model takes the word lists when it decodes (Whisper, as its
    /// prompt).
    pub supports_vocabulary: bool,
}

/// A batch run's transcript.
#[derive(Debug)]
pub struct Decoded {
    pub transcript: Transcript,
    /// DanyWhere: what a DanyWhere server had to do with this run
    /// (`transcription::recognition`): it ran it, or why this computer did;
    /// `None` without a server set.
    pub server: Option<danywhere_core::history_versions::StepServer>,
    /// DanyWhere: the last of the pieces the text came in
    /// (`danywhere_core::made_up_ending`).
    pub last: Option<danywhere_core::recognition::LastPiece>,
}

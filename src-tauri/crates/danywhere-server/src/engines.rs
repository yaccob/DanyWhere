//! DanyWhere Server: the speech engines as a session sees them.
//!
//! A session asks for two things: a place for a live stream of a model, and
//! the text of some audio. Behind this trait the server keeps a process per
//! place and per model and a queue per model; a session never waits for
//! either.

use danywhere_core::recognition::{RunError, RunRequest, RunText};
use danywhere_core::server_protocol::OfferedModel;
use danywhere_core::speech_engine::{SpeechStream, StreamRequest, StreamSink};

/// Why a live stream didn't begin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveRefused {
    /// The server doesn't offer the model.
    UnknownModel,
    /// The model shows no words while a recording runs.
    NotLive,
    /// Every place for a live stream of the model is taken.
    Busy,
    /// The model's engine can't run now.
    Unavailable,
}

/// Why some audio wasn't taken for its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunRefused {
    /// The server doesn't offer the model.
    UnknownModel,
    /// The model writes no text of a whole recording or a piece.
    NotWhole,
}

/// The text of some audio, and what it took.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOutcome {
    pub text: RunText,
    /// What the recognition took, waiting for its turn left out.
    pub ms: u64,
    /// The engine that ran it (`sharplight`).
    pub engine: &'static str,
}

/// Where a run's result goes, once: on a thread of the engines.
pub type RunDone = Box<dyn FnOnce(Result<RunOutcome, RunError>) + Send>;

/// The server's speech engines.
pub trait Engines: Send + Sync {
    /// The models on offer.
    fn offer(&self) -> Vec<OfferedModel>;

    /// Begins a live stream of `model` in a place of its own; `updates`
    /// gets every change of its text, none after the stream is dropped.
    /// Dropping the stream frees the place. Never waits.
    fn begin_live(
        &self,
        model: &str,
        request: &StreamRequest,
        updates: StreamSink,
    ) -> Result<Box<dyn SpeechStream>, LiveRefused>;

    /// Has `model` write the text of `pcm` (16 kHz mono) in its turn and
    /// hands the result to `done`. Never waits; refused, `done` is dropped
    /// uncalled. Nothing stops a run that was taken: whoever no longer
    /// wants its text drops it.
    fn run(
        &self,
        model: &str,
        pcm: Vec<f32>,
        request: RunRequest,
        done: RunDone,
    ) -> Result<(), RunRefused>;
}

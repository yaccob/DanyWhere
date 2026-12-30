//! DanyWhere: who turns a recording into text once it has ended: the speech
//! helper `danywhere-live-host` on Sharplight on this computer, or a server
//! the settings name ([`Engine`]).
//!
//! The helper runs every speech model file of the families that stay
//! ([`crate::model_families`]): the models DanyWhere offers, another
//! quantization of them, and files of the person's own. What can keep it
//! from a model says [`Unavailable`]: a computer it doesn't run on, a build
//! without it, a file it can't read. Nothing else does: a helper that keeps
//! failing is asked all the same, on the device it doesn't rest on
//! ([`crate::helper_rescue`]), and one that isn't prepared for a model loads
//! it and takes longer once ([`RecognitionHost::prepared`]). A dictation
//! that gets no text fails with a reason the person understands
//! ([`crate::speech_failure`]), and its recording waits in History.
//!
//! Here are also the port for whole recordings ([`RunEngine`]), beside the
//! port for streams ([`crate::speech_engine`]), and what was measured of
//! single models: a model that streams its own text
//! ([`OWN_STREAM_IN_HELPER`]) streams in the same process while the helper
//! holds it ([`RunEngine::begin_stream`]), and the end of its stream is the
//! recording's text.
//!
//! Only one engine holds a model at a time, so the memory a dictation needs
//! doesn't grow. A cancel is no failure.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::helper_rescue::Failure;
use crate::speech_engine::{SpeechStream, StreamRequest, StreamSink};

mod own_files;
pub use own_files::{chosen_models, FileFamily};

/// The engine that holds a dictation's model and runs its recordings. A run
/// without a window names it in its result (`sharplight`, `server`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Engine {
    /// The helper `danywhere-live-host` on Sharplight, on this computer.
    Sharplight,
    /// A server the app holds a session with ([`crate::speech_server`]);
    /// this computer loads nothing meanwhile.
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

/// The catalog's models whose own stream writes a dictation's text
/// (`danywhere_core::decode_policy::LiveDecode::Stream`), each by its
/// catalog id: the helper confirms the rest of a stream when it ends (`E`).
pub const OWN_STREAM_IN_HELPER: [&str; 2] = [
    "parakeet-unified-en-0.6b",
    "nemotron-3.5-asr-streaming-0.6b",
];

/// Whether the catalog's model `catalog_id` streams in the helper
/// ([`OWN_STREAM_IN_HELPER`]): it is loaded there with its live path warm
/// ([`LoadRequest::live`]) and prepared with it. A model that isn't the
/// catalog's (`None`) doesn't.
pub fn streams_in_helper(catalog_id: Option<&str>) -> bool {
    catalog_id.is_some_and(|id| OWN_STREAM_IN_HELPER.contains(&id))
}

/// DanyWhere: the update interval, in ms, of a model's own stream in the
/// helper where it isn't the one the helper was started with (its
/// `--update-ms`, 320 ms): each a model of [`OWN_STREAM_IN_HELPER`], by its
/// catalog id. How much new audio makes Sharplight decode, and which of a
/// streaming model's trained chunks it takes. The load of the model for
/// whole recordings asks for it (`"update_ms"`), and its preparation warms
/// the live path up at it; the live preview's process keeps its own.
///
/// - Parakeet Unified: 1040 ms. Sharplight takes the trained chunk nearest
///   the interval. Measured on `macrental-m6` (Apple M6, Sharplight
///   0.6.0-alpha.1721) with 13 English recordings (sidecar note
///   `qa/2026-12-14_2305_auftrag-transcribe-cpp-ausbau-ergebnis-a2.md`): at
///   320 ms 3.40 % of the words were wrong, some lost at the seams of its
///   pieces; at 480, 640 and 800 ms 2.09 %, one word lost in 13 recordings,
///   the first word shown after 1.15 s of audio; at 960 and 1040 ms 1.83 %
///   and no word lost, the first word after 2.14 s.
pub const OWN_STREAM_UPDATE_MS: [(&str, u32); 1] = [("parakeet-unified-en-0.6b", 1040)];

/// The update interval of the catalog's model `catalog_id`'s own stream in
/// the helper ([`OWN_STREAM_UPDATE_MS`]); `None`: the one the helper was
/// started with. A model that isn't the catalog's (`None`) has none.
pub fn own_stream_update_ms(catalog_id: Option<&str>) -> Option<u32> {
    let id = catalog_id?;
    OWN_STREAM_UPDATE_MS
        .iter()
        .find(|(model, _)| *model == id)
        .map(|(_, ms)| *ms)
}

/// A model the helper is prepared for ahead of any dictation.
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

/// The models DanyWhere offers, for the helper's preparation in the
/// background: the first time the helper runs a model on a computer's GPU,
/// and again after an update, it translates what the GPU runs.
pub fn models_to_prepare() -> Vec<PreparedModel> {
    crate::model_selection::offered()
        .iter()
        .filter_map(|model| {
            Some(PreparedModel {
                key: prepared_key(&model.id),
                model_id: crate::catalog::app_model_id(&model.id)?,
            })
        })
        .collect()
}

/// Why the helper can't run a model on this computer, whatever it tries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    /// This computer doesn't run the helper: an Intel Mac, or a processor
    /// without the instructions the helper is built for
    /// ([`crate::speech_here`]).
    NotThisComputer,
    /// This build has no helper.
    NoHelper,
    /// A model file of a family the helper doesn't run
    /// ([`crate::model_families`]).
    OtherFamily,
    /// The helper refused the model's file, on the GPU and on the CPU: one
    /// that is damaged, or laid out for another program. The app remembers
    /// that instead of asking the helper again, until the file, the helper
    /// or the system is another one.
    FileRefused,
}

/// How far the helper is with compiling what the GPU runs of a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preparation {
    /// It has run with the model on this system before: a load takes a
    /// second.
    Done,
    /// This computer has no GPU for speech: the helper loads the model on
    /// the CPU, where nothing is compiled.
    NoGpu,
    /// The app prepares it in the background, as soon as no recording runs.
    /// Until then the CPU runs the model.
    Pending,
    /// Nothing prepares it beforehand (a run without a window): the load
    /// itself compiles, which takes a quarter of a minute and more.
    AtLoad,
}

/// What Sharplight's recognition needs of the computer and the app.
pub trait RecognitionHost: Send + Sync {
    /// Whether this computer runs the helper (not an Intel Mac, a processor
    /// with the instructions it is built for).
    fn runs_here(&self) -> bool;
    /// Whether this build has the helper.
    fn has_helper(&self) -> bool;
    /// How far the helper is prepared for the file `model` on the GPU.
    fn preparation(&self, model: &Path) -> Preparation;
    /// DanyWhere: what the header of the file `model` says of its family;
    /// `None` where it can't be read.
    fn family(&self, model: &Path) -> Option<FileFamily> {
        let _ = model;
        None
    }
    /// DanyWhere: whether the helper refused the file `model` as it is now,
    /// so that asking it again would give the same answer.
    fn refuses(&self, model: &Path) -> bool {
        let _ = model;
        false
    }
    /// DanyWhere: the helper refused the file `model` for `reason`, on the
    /// CPU too: to be remembered for this file ([`Self::refuses`]). Not for a
    /// load that took too long or a process that ended, which say nothing of
    /// the file.
    fn refused(&self, model: &Path, reason: &str) {
        let _ = (model, reason);
    }
}

/// What a model is loaded with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadRequest {
    pub model: PathBuf,
    /// The user chose the CPU for speech recognition; else the engine takes
    /// its system's GPU, and the CPU where that has no device.
    pub cpu_only: bool,
    /// Warm the model's live path up as well: its own stream writes the
    /// text ([`streams_in_helper`], [`RunEngine::begin_stream`]). Without
    /// it the engine leaves the live path out, which only a stream needs.
    pub live: bool,
}

/// What an engine loaded a model on, and what it says it does with a run's
/// wishes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Loaded {
    /// The compute backend, as the engine names it (`metal`, `cpu`).
    pub provider: String,
    /// The device's label.
    pub device: String,
    /// The engine passes a run's word lists on to the model
    /// ([`RunRequest::vocabulary`]). An engine that doesn't say so gets
    /// none: an older helper would drop them without a word.
    pub takes_vocabulary: bool,
    /// The model translates into English ([`RunRequest::translate`]), and
    /// the engine passes that wish on.
    pub translates: bool,
    /// DanyWhere: the model is to be told the language of a run
    /// ([`RunRequest::language`]) wherever the app can tell it, although the
    /// catalog says it finds the language itself: its own finding gets
    /// languages wrong (Qwen3-ASR on a Sharplight server took Chinese for
    /// English). Said by a server's map of its models
    /// (`crate::speech_model_map`); an engine that says nothing leaves the
    /// catalog's word.
    pub needs_language: bool,
}

/// What a whole recording is run with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunRequest {
    /// The language spoken, as the model names it; `None` leaves it to the
    /// model.
    pub language: Option<String>,
    /// The word lists' terms, the most important first, for a model that
    /// takes them when it decodes (Whisper, as its prompt); empty for every
    /// other, and for an engine that doesn't take them
    /// ([`Loaded::takes_vocabulary`]).
    pub vocabulary: Vec<String>,
    /// Translate the speech into English instead of transcribing it; only
    /// for a model that does ([`Loaded::translates`]).
    pub translate: bool,
    /// Decode again what looks failed (repetitive or unlikely text), as
    /// whisper.cpp does out of the box: for Whisper, which answers audio
    /// without speech with a loop of one word otherwise.
    pub retry_failed: bool,
    /// Nothing but the server that holds the model runs this audio (no
    /// files of it here, say): a server's engine whose link found the server
    /// away tries it all the same (a Sharplight server's asks it once more,
    /// a DanyWhere server's waits for a session) before it gives the run up;
    /// otherwise it hands nothing where `server_sign::run_hands_audio` says
    /// so. The speech helper ignores it.
    pub only_there: bool,
}

/// A whole recording's text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunText {
    pub text: String,
    /// The language the model detected, when it reports one.
    pub language: Option<String>,
    /// The last of the pieces the model wrote the text in, where the engine
    /// says so; `None` for a text of one piece.
    pub last: Option<LastPiece>,
}

/// The last of several pieces of a text, for
/// [`made_up_ending`](crate::made_up_ending).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastPiece {
    pub text: String,
    /// Where the model says it begins, from the beginning of the audio.
    pub start_ms: u64,
}

/// Why an engine didn't load a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadError {
    /// How the load ended, which decides what is tried next
    /// (`crate::helper_rescue::next`).
    pub how: Failure,
    /// Why, as a sentence for the log.
    pub reason: String,
}

impl LoadError {
    /// A load that ended as `how`, for `reason`.
    pub fn new(how: Failure, reason: impl Into<String>) -> Self {
        Self {
            how,
            reason: reason.into(),
        }
    }
}

/// The engine doesn't take this model, as it says itself.
impl From<String> for LoadError {
    fn from(reason: String) -> Self {
        Self::new(Failure::Refused, reason)
    }
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

/// How a run ended without a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// [`RunEngine::cancel`] stopped it. No failure: nothing runs it again.
    Cancelled,
    /// The engine failed it or ended. The same audio is run another way
    /// (`crate::helper_rescue`).
    Failed(String),
    /// The engine didn't answer in time. The same audio is run another way,
    /// not in this engine as it was.
    TimedOut(String),
    /// The engine wasn't reached, or not any more: no session with it
    /// opened in time, or its connection went before it answered. `sent`:
    /// the audio had gone out to it by then. This computer runs the same
    /// audio. Only an engine behind a connection says this.
    Unreachable { reason: String, sent: bool },
}

/// A run whose audio is handed over while it is still being spoken
/// ([`RunEngine::begin_run`]). Dropping it before its finish drops the run:
/// the engine then runs nothing of it.
pub trait RunAhead: Send {
    /// Takes the next samples (16 kHz mono). Never waits.
    fn feed(&mut self, pcm: &[f32]);

    /// The audio is whole: waits for its text as [`RunEngine::run`] does,
    /// `limit` at most. Whoever began it still has the audio and runs it
    /// whole when this gives no text.
    fn finish(self: Box<Self>, request: &RunRequest, limit: Duration) -> Result<RunText, RunError>;

    /// What to call where its text didn't come within the wait for it
    /// alone, while it goes on: an engine behind a link has the link ask
    /// whether its server is still there, so that this run, and the audio
    /// sent whole beside it, end once the link finds it away. Nothing, the
    /// default, for an engine without a link.
    fn when_unanswered(&self) -> Box<dyn FnOnce() + Send> {
        Box::new(|| {})
    }
}

/// A speech engine in a process of its own that runs whole recordings.
pub trait RunEngine: Send + Sync {
    /// `Load`: starts the engine's process unless it runs, has it load the
    /// model unless it holds it, and waits until it is loaded, `limit` at
    /// most. `Err` says why it isn't: the process didn't start or ended,
    /// refused the model or didn't answer in time.
    fn load(&self, request: &LoadRequest, limit: Duration) -> Result<Loaded, LoadError>;

    /// `Run`: transcribes `pcm` (16 kHz mono) with the loaded model and
    /// waits for its text, `limit` at most. A process that ended since the
    /// load (a cancel) is started again first.
    fn run(&self, pcm: &[f32], request: &RunRequest, limit: Duration) -> Result<RunText, RunError>;

    /// Stops the run in progress by ending the process; the run reports
    /// [`RunError::Cancelled`]. Nothing to stop
    /// is nothing done.
    fn cancel(&self);

    /// Lets the model go and ends the process.
    fn unload(&self);

    /// Whether the engine keeps failing wherever it runs and rests for a
    /// while: asking it now would only make a dictation wait for nothing
    /// (`crate::helper_rescue::Rest`).
    fn failing(&self) -> bool;

    /// Whether the engine rests on one device: on the CPU (`on_cpu`), or on
    /// the one it takes by itself, its system's GPU where there is one. As
    /// [`Self::failing`] for an engine that tells no devices apart.
    fn rests(&self, on_cpu: bool) -> bool {
        let _ = on_cpu;
        self.failing()
    }

    /// Forgets its failures, and a rest with them: the person changed what
    /// the engine runs on, and the next load is to try that. Nothing to
    /// forget, the default, for an engine that keeps no count.
    fn forget_failures(&self) {}

    /// A run on the model the engine holds whose audio isn't all spoken yet,
    /// `longest` samples at most: for an engine behind a connection, which
    /// then has the audio when it ends instead of getting it only then.
    /// Never waits. `None`, the default, where the engine takes a run's
    /// audio only whole.
    fn begin_run(&self, longest: usize) -> Option<Box<dyn RunAhead>> {
        let _ = longest;
        None
    }

    /// `StreamBegin` on the model the engine holds, for a model whose own
    /// stream writes the text ([`OWN_STREAM_IN_HELPER`]): `updates` gets
    /// every change of its text, and its end
    /// ([`SpeechStream::finish`](crate::speech_engine::SpeechStream::finish))
    /// gives the recording's text. Never waits: its audio is queued while
    /// the model loads. `None` when the engine holds no model or begins no
    /// stream; the default, for an engine that only runs whole recordings.
    fn begin_stream(
        &self,
        request: &StreamRequest,
        updates: StreamSink,
    ) -> Option<Box<dyn SpeechStream>> {
        let _ = (request, updates);
        None
    }
}

/// Sharplight's recognition of whole recordings: its engine, and what says
/// whether it can run a model here.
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

    /// Whether this computer runs speech models at all
    /// ([`RecognitionHost::runs_here`]).
    pub fn runs_here(&self) -> bool {
        self.host.runs_here()
    }

    /// DanyWhere: the helper refused the model's file, on the CPU too: it
    /// isn't asked for it again ([`Unavailable::FileRefused`]) until the
    /// file, the helper or the system is another one
    /// ([`RecognitionHost::refused`]).
    pub fn file_refused(&self, model: &Path, reason: &str) {
        self.host.refused(model, reason);
    }

    /// How far the helper is prepared for the file `model` on the GPU
    /// ([`RecognitionHost::preparation`]).
    pub fn preparation(&self, model: &Path) -> Preparation {
        self.host.preparation(model)
    }

    /// Whether the helper can run the model file `model` here; else why not,
    /// in the order a person can do something about it: nothing on another
    /// computer or build, another model, another file. Cheap, and it starts
    /// nothing: every load asks. A file whose header can't be read is left
    /// to the helper, which says what is wrong with it.
    pub fn check(&self, model: &Path) -> Result<(), Unavailable> {
        if !self.host.runs_here() {
            return Err(Unavailable::NotThisComputer);
        }
        if !self.host.has_helper() {
            return Err(Unavailable::NoHelper);
        }
        if self
            .host
            .family(model)
            .is_some_and(|family| !family.stays())
        {
            return Err(Unavailable::OtherFamily);
        }
        if self.host.refuses(model) {
            return Err(Unavailable::FileRefused);
        }
        Ok(())
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::{
        FileFamily, LoadError, LoadRequest, Loaded, Preparation, RecognitionHost, RunAhead,
        RunEngine, RunError, RunRequest, RunText,
    };
    use crate::speech_engine::testing::RecordingEngine;
    use crate::speech_engine::{SpeechEngine, SpeechStream, StreamRequest, StreamSink};
    use std::collections::VecDeque;
    use std::path::{Path, PathBuf};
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
        load_answers: VecDeque<Result<Loaded, LoadError>>,
        run_answers: VecDeque<Result<RunText, RunError>>,
        failing: bool,
        /// The devices it rests on, beside `failing`: the GPU's, the CPU's.
        rests: [bool; 2],
        /// How often its failures were to be forgotten.
        forgotten: usize,
        /// Whether it takes a run's audio while it is spoken, what it was
        /// handed so, and what the next of them answer at their finish.
        takes_runs_ahead: bool,
        ahead: Vec<AheadSeen>,
        ahead_answers: VecDeque<Result<RunText, RunError>>,
        /// How long a run's answer takes, and that of a run whose audio
        /// came while it was spoken (none without one).
        run_takes: Duration,
        ahead_takes: Duration,
        /// How long a load takes.
        load_takes: Duration,
        /// How many of the runs that took their time a cancel ended first.
        cut_short: usize,
    }

    /// What became of a run whose audio came while it was spoken.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum AheadEnd {
        /// Nothing yet.
        Open,
        /// It was finished with this request.
        Finished(RunRequest),
        /// It was dropped without a finish.
        Dropped,
    }

    /// A run whose audio came while it was spoken.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct AheadSeen {
        /// The samples it was begun for at most.
        pub longest: usize,
        /// The samples it got.
        pub samples: usize,
        pub end: AheadEnd,
    }

    /// A run engine that keeps what it was asked and answers what a test
    /// told it to. Its streams are a [`RecordingEngine`]'s
    /// ([`Self::streams`]), begun on the model it holds.
    #[derive(Clone, Default)]
    pub struct RecordingRuns(Arc<Mutex<Seen>>, RecordingEngine);

    impl RecordingRuns {
        /// What a run answers unless a test said otherwise.
        pub const TEXT: &'static str = "from Sharplight";
        /// What a run answers whose audio came while it was spoken, unless a
        /// test said otherwise.
        pub const AHEAD_TEXT: &'static str = "sent while spoken";

        fn seen(&self) -> MutexGuard<'_, Seen> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// The engine of its streams: what they were begun with, what a
        /// test reports into them and what their finish gives.
        pub fn streams(&self) -> &RecordingEngine {
            &self.1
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
        pub fn answer_load(&self, answer: Result<Loaded, LoadError>) {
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

        /// From now on the engine says it rests on the CPU (`on_cpu`) or on
        /// the GPU; or, with `rests` false, no longer.
        pub fn rest(&self, on_cpu: bool, rests: bool) {
            self.seen().rests[usize::from(on_cpu)] = rests;
        }

        /// How often the engine was told to forget its failures.
        pub fn forgotten(&self) -> usize {
            self.seen().forgotten
        }

        /// From now on the engine takes a run's audio while it is spoken.
        pub fn take_runs_ahead(&self) {
            self.seen().takes_runs_ahead = true;
        }

        /// Every run whose audio came while it was spoken, in order.
        pub fn ahead(&self) -> Vec<AheadSeen> {
            self.seen().ahead.clone()
        }

        /// The next finish of such a run not answered yet answers `answer`.
        pub fn answer_ahead(&self, answer: Result<RunText, RunError>) {
            self.seen().ahead_answers.push_back(answer);
        }

        /// From now on a run answers after `run`, and a run whose audio came
        /// while it was spoken after `ahead` from its finish; one whose
        /// limit is shorter gives up at its limit, as a server that didn't
        /// answer in time. Runs under way follow it too, so a test can let
        /// an answer come once something else happened.
        pub fn answer_after(&self, run: Duration, ahead: Duration) {
            let mut seen = self.seen();
            seen.run_takes = run;
            seen.ahead_takes = ahead;
        }

        /// Each load from now on, and one under way, takes `takes` before
        /// its answer; an unload ends it before.
        pub fn load_after(&self, takes: Duration) {
            self.seen().load_takes = takes;
        }

        /// How many of the runs that took their time (`answer_after`) a
        /// cancel ended before their answer.
        pub fn cut_short(&self) -> usize {
            self.seen().cut_short
        }
    }

    /// Waits what `takes` says at each moment, `limit` at most, and no
    /// longer than the engine's next cancel: `Err` where the limit or the
    /// cancel came first.
    fn answer_takes(
        runs: &RecordingRuns,
        takes: fn(&Seen) -> Duration,
        limit: Duration,
    ) -> Result<(), RunError> {
        let started = std::time::Instant::now();
        let (cancels, mut wanted) = {
            let seen = runs.seen();
            (seen.cancels, takes(&seen))
        };
        while started.elapsed() < wanted.min(limit) {
            std::thread::sleep(Duration::from_millis(2));
            let mut seen = runs.seen();
            if seen.cancels != cancels {
                seen.cut_short += 1;
                return Err(RunError::Cancelled);
            }
            wanted = takes(&seen);
        }
        if wanted > limit {
            return Err(RunError::Unreachable {
                reason: format!("the server didn't answer within {} ms", limit.as_millis()),
                sent: true,
            });
        }
        Ok(())
    }

    /// One of a [`RecordingRuns`]' runs whose audio comes while it is
    /// spoken, by its place among them.
    struct RecordingAhead(RecordingRuns, usize);

    impl RunAhead for RecordingAhead {
        fn feed(&mut self, pcm: &[f32]) {
            self.0.seen().ahead[self.1].samples += pcm.len();
        }

        fn finish(
            self: Box<Self>,
            request: &RunRequest,
            limit: Duration,
        ) -> Result<RunText, RunError> {
            self.0.seen().ahead[self.1].end = AheadEnd::Finished(request.clone());
            answer_takes(&self.0, |seen| seen.ahead_takes, limit)?;
            let mut seen = self.0.seen();
            seen.ahead_answers.pop_front().unwrap_or_else(|| {
                Ok(RunText {
                    text: RecordingRuns::AHEAD_TEXT.to_string(),
                    language: None,
                    last: None,
                })
            })
        }
    }

    impl Drop for RecordingAhead {
        fn drop(&mut self) {
            let mut seen = self.0.seen();
            if seen.ahead[self.1].end == AheadEnd::Open {
                seen.ahead[self.1].end = AheadEnd::Dropped;
            }
        }
    }

    impl RunEngine for RecordingRuns {
        fn load(&self, request: &LoadRequest, _limit: Duration) -> Result<Loaded, LoadError> {
            let started = std::time::Instant::now();
            let unloads = self.seen().unloads;
            while started.elapsed() < self.seen().load_takes {
                std::thread::sleep(Duration::from_millis(2));
                if self.seen().unloads != unloads {
                    // As the helper's engine ends a load that is let go.
                    self.seen().loads.push(request.clone());
                    return Err("the model was let go before it was loaded"
                        .to_string()
                        .into());
                }
            }
            let mut seen = self.seen();
            seen.loads.push(request.clone());
            seen.load_answers.pop_front().unwrap_or_else(|| {
                // As an older helper answers: it says nothing of word lists
                // or translating.
                Ok(Loaded {
                    provider: "fake".to_string(),
                    device: "a test".to_string(),
                    ..Default::default()
                })
            })
        }

        fn run(
            &self,
            pcm: &[f32],
            request: &RunRequest,
            limit: Duration,
        ) -> Result<RunText, RunError> {
            self.seen().runs.push((pcm.len(), request.clone()));
            answer_takes(self, |seen| seen.run_takes, limit)?;
            let mut seen = self.seen();
            seen.run_answers.pop_front().unwrap_or_else(|| {
                Ok(RunText {
                    text: Self::TEXT.to_string(),
                    language: None,
                    last: None,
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
            let seen = self.seen();
            seen.failing || seen.rests == [true, true]
        }

        fn rests(&self, on_cpu: bool) -> bool {
            let seen = self.seen();
            seen.failing || seen.rests[usize::from(on_cpu)]
        }

        fn forget_failures(&self) {
            let mut seen = self.seen();
            seen.forgotten += 1;
            seen.failing = false;
            seen.rests = [false, false];
        }

        fn begin_run(&self, longest: usize) -> Option<Box<dyn RunAhead>> {
            let mut seen = self.seen();
            if !seen.takes_runs_ahead {
                return None;
            }
            seen.ahead.push(AheadSeen {
                longest,
                samples: 0,
                end: AheadEnd::Open,
            });
            Some(Box::new(RecordingAhead(self.clone(), seen.ahead.len() - 1)))
        }

        fn begin_stream(
            &self,
            request: &StreamRequest,
            updates: StreamSink,
        ) -> Option<Box<dyn SpeechStream>> {
            self.1.begin_stream(request, updates)
        }
    }

    struct Facts {
        runs_here: bool,
        has_helper: bool,
        preparation: Preparation,
        family: Option<FileFamily>,
        refused: Vec<(PathBuf, String)>,
    }

    /// A computer and an app with everything Sharplight's recognition
    /// needs, until a test takes something away.
    #[derive(Clone)]
    pub struct FakeHost(Arc<Mutex<Facts>>);

    impl Default for FakeHost {
        fn default() -> Self {
            Self(Arc::new(Mutex::new(Facts {
                runs_here: true,
                has_helper: true,
                preparation: Preparation::Done,
                family: None,
                refused: Vec::new(),
            })))
        }
    }

    impl FakeHost {
        fn facts(&self) -> MutexGuard<'_, Facts> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// This computer doesn't run the helper.
        pub fn on_another_computer(&self) {
            self.facts().runs_here = false;
        }

        /// This build has no helper.
        pub fn without_helper(&self) {
            self.facts().has_helper = false;
        }

        /// This far is the helper prepared for every model from now on.
        pub fn prepared_as(&self, preparation: Preparation) {
            self.facts().preparation = preparation;
        }

        /// Every model file's header says this of its family.
        pub fn of_family(&self, family: FileFamily) {
            self.facts().family = Some(family);
        }

        /// The files the helper refused, each with the reason, in order.
        pub fn refusals(&self) -> Vec<(PathBuf, String)> {
            self.facts().refused.clone()
        }
    }

    impl RecognitionHost for FakeHost {
        fn runs_here(&self) -> bool {
            self.facts().runs_here
        }

        fn has_helper(&self) -> bool {
            self.facts().has_helper
        }

        fn preparation(&self, _model: &Path) -> Preparation {
            self.facts().preparation
        }

        fn family(&self, _model: &Path) -> Option<FileFamily> {
            self.facts().family.clone()
        }

        fn refuses(&self, model: &Path) -> bool {
            self.facts().refused.iter().any(|(file, _)| file == model)
        }

        fn refused(&self, model: &Path, reason: &str) {
            self.facts()
                .refused
                .push((model.to_path_buf(), reason.to_string()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{FakeHost, RecordingRuns};
    use super::*;

    const ULTRA: Option<&str> = Some("parakeet-ultra");
    const MODEL: &str = "/models/parakeet-ultra-Q8_0.gguf";
    const CANARY: Option<&str> = Some("canary-1b-v2");
    const TURBO: Option<&str> = Some("whisper-large-v3-turbo");

    fn recognition() -> (SharplightRecognition, RecordingRuns, FakeHost) {
        let engine = RecordingRuns::default();
        let host = FakeHost::default();
        let recognition =
            SharplightRecognition::new(Arc::new(engine.clone()), Arc::new(host.clone()));
        (recognition, engine, host)
    }

    fn check(recognition: &SharplightRecognition) -> Result<(), Unavailable> {
        recognition.check(Path::new(MODEL))
    }

    #[test]
    fn the_helper_runs_a_model_whatever_it_failed_before_and_prepared_or_not() {
        let (recognition, engine, host) = recognition();
        assert_eq!(check(&recognition), Ok(()));

        for preparation in [
            Preparation::NoGpu,
            Preparation::Pending,
            Preparation::AtLoad,
        ] {
            host.prepared_as(preparation);
            assert_eq!(recognition.preparation(Path::new(MODEL)), preparation);
            assert_eq!(check(&recognition), Ok(()), "{preparation:?}");
        }

        engine.fail();
        assert_eq!(check(&recognition), Ok(()), "nothing else would run it");
        assert!(engine.loads().is_empty(), "asking starts nothing");
    }

    #[test]
    fn what_is_missing_is_said_first_what_the_person_cannot_change() {
        let (recognition, _engine, host) = recognition();
        recognition.file_refused(Path::new(MODEL), "no such tensor");
        assert_eq!(check(&recognition), Err(Unavailable::FileRefused));
        host.of_family(FileFamily {
            architecture: Some("moonshine".to_string()),
            head: None,
        });
        assert_eq!(check(&recognition), Err(Unavailable::OtherFamily));
        host.without_helper();
        assert_eq!(check(&recognition), Err(Unavailable::NoHelper));
        host.on_another_computer();
        assert_eq!(check(&recognition), Err(Unavailable::NotThisComputer));
        assert!(!recognition.runs_here());
    }

    #[test]
    fn every_family_that_stays_runs_in_the_helper() {
        for (architecture, head) in [
            ("parakeet", Some("tdt")),
            ("parakeet", Some("rnnt")),
            ("canary", None),
            ("whisper", None),
            ("qwen3_asr", None),
            ("asr", Some("rnnt")),
        ] {
            let (recognition, _engine, host) = recognition();
            host.of_family(FileFamily {
                architecture: Some(architecture.to_string()),
                head: head.map(str::to_string),
            });
            assert_eq!(check(&recognition), Ok(()), "{architecture} {head:?}");
        }
        // One whose header says nothing is the helper's to judge.
        let (recognition, _engine, _host) = recognition();
        assert_eq!(check(&recognition), Ok(()));
    }

    #[test]
    fn a_refused_file_is_remembered_and_no_other() {
        let (recognition, _engine, host) = recognition();
        recognition.file_refused(Path::new(MODEL), "no such tensor");
        assert_eq!(
            host.refusals(),
            [(PathBuf::from(MODEL), "no such tensor".to_string())]
        );
        assert_eq!(check(&recognition), Err(Unavailable::FileRefused));
        assert_eq!(recognition.check(Path::new("/models/another.gguf")), Ok(()));
    }

    #[test]
    fn every_model_on_offer_is_prepared_under_its_own_marker() {
        let prepared = models_to_prepare();
        let offered: Vec<&str> = crate::model_selection::offered()
            .iter()
            .map(|model| model.id.as_str())
            .collect();
        assert_eq!(prepared.len(), offered.len());
        for (model, id) in prepared.iter().zip(offered) {
            // The markers' names of every release since 0.9.0: what is
            // prepared stays prepared.
            assert_eq!(model.key, format!("recognition-{id}"));
            assert_eq!(crate::catalog::catalog_id(model.model_id), Some(id));
        }
    }

    #[test]
    fn the_recording_engine_keeps_what_it_was_asked_and_answers_as_told() {
        let engine = RecordingRuns::default();
        let load = LoadRequest {
            model: PathBuf::from(MODEL),
            cpu_only: false,
            live: false,
        };
        let limit = Duration::from_secs(1);
        let refused = LoadError::from("no device".to_string());
        engine.answer_load(Err(refused.clone()));
        assert_eq!(engine.load(&load, limit), Err(refused));
        assert!(engine.load(&load, limit).is_ok());

        let german = RunRequest {
            language: Some("de".to_string()),
            vocabulary: vec!["Okonkwo".to_string(), "Brehmer".to_string()],
            translate: true,
            retry_failed: true,
            only_there: false,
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
                language: None,
                last: None,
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

    #[test]
    fn the_two_models_whose_own_stream_writes_the_text_stream_in_the_helper() {
        for model in [
            "parakeet-unified-en-0.6b",
            "nemotron-3.5-asr-streaming-0.6b",
        ] {
            assert!(streams_in_helper(Some(model)), "{model}");
            assert!(
                crate::catalog::app_model_id(model).is_some(),
                "{model} is the catalog's"
            );
        }
        // Models that don't stream, and a file that isn't the catalog's.
        for model in [ULTRA, CANARY, TURBO, None] {
            assert!(!streams_in_helper(model), "{model:?}");
        }
    }

    #[test]
    fn a_models_own_stream_in_the_helper_has_an_update_interval_of_its_own_where_one_was_measured()
    {
        // A new entry needs its measurement: this test is the place that
        // asks for it.
        assert_eq!(
            OWN_STREAM_UPDATE_MS.to_vec(),
            vec![("parakeet-unified-en-0.6b", 1040)]
        );
        assert_eq!(
            own_stream_update_ms(Some("parakeet-unified-en-0.6b")),
            Some(1040)
        );
        // The interval the helper was started with: Nemotron, every other
        // model, and a file that isn't the catalog's.
        for model in [
            Some("nemotron-3.5-asr-streaming-0.6b"),
            ULTRA,
            CANARY,
            TURBO,
            None,
        ] {
            assert_eq!(own_stream_update_ms(model), None, "{model:?}");
        }
        // Only a model whose own stream runs in the helper has one.
        for (model, _) in OWN_STREAM_UPDATE_MS {
            assert!(streams_in_helper(Some(model)), "{model}");
        }
    }

    #[test]
    fn an_engine_that_only_runs_whole_recordings_begins_no_stream() {
        /// Runs whole recordings and says nothing of streams.
        struct WholeOnly;
        impl RunEngine for WholeOnly {
            fn load(&self, _: &LoadRequest, _: Duration) -> Result<Loaded, LoadError> {
                Ok(Loaded::default())
            }
            fn run(&self, _: &[f32], _: &RunRequest, _: Duration) -> Result<RunText, RunError> {
                Err(RunError::Failed("not here".to_string()))
            }
            fn cancel(&self) {}
            fn unload(&self) {}
            fn failing(&self) -> bool {
                false
            }
        }
        let request = StreamRequest::default();
        assert!(WholeOnly.begin_stream(&request, Box::new(|_| {})).is_none());
    }

    #[test]
    fn the_recording_runs_begin_streams_on_their_model_whose_finish_a_test_sets() {
        let (_, engine, _) = recognition();
        let english = StreamRequest {
            language: Some("en".to_string()),
        };
        engine.streams().answer_finish(Some(" Heute"));
        let mut stream = engine
            .begin_stream(&english, Box::new(|_| {}))
            .expect("the fake begins");
        stream.feed(&[0.0; 512]);
        assert_eq!(
            stream.finish(Duration::from_secs(3)).as_deref(),
            Some(" Heute")
        );
        assert_eq!(engine.streams().requests(), vec![english]);
        assert_eq!(engine.streams().samples(), 512);
        assert!(engine.runs().is_empty(), "a stream is no run");
    }

    #[test]
    fn the_engine_is_named_in_snake_case() {
        let named = |engine: Engine| serde_json::to_value(engine).unwrap();
        assert_eq!(named(Engine::Sharplight), "sharplight");
        assert_eq!(named(Engine::Server), "server");
        assert_eq!(
            serde_json::from_str::<Engine>("\"sharplight\"").ok(),
            Some(Engine::Sharplight)
        );
    }
}

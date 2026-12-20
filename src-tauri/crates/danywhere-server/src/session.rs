//! DanyWhere Server: one session as logic without a network.
//!
//! A session takes the app's messages ([`Session::on_text`],
//! [`Session::on_binary`]), asks the engines ([`Engines`]) and the server's
//! post-processing ([`PostProcessing`]) and answers through its [`Outbox`];
//! their threads answer through it too. It has no clock of its own: whoever
//! drives it says what time it is, so that its limits are tested without
//! waiting.
//!
//! What it keeps to:
//!
//! - **Never another model.** A model the server doesn't offer is an error
//!   with a code.
//! - **A stream's audio comes once.** It goes to the preview's model as it
//!   arrives, and it is kept from the last cut on for the model that writes
//!   the text; a cut ([`ClientMessage::StreamCut`]) hands the piece over,
//!   and what came after the cut's end stays for the next piece. Nothing is
//!   kept longer than a piece may be.
//! - **A post-processing is an operation like a run:** its job goes to the
//!   server's post-processing, which says how many are before it, and then
//!   its text or why there is none. A job that needs something of a later
//!   build, a message too large, a model the server doesn't hold and a
//!   queue that is full are answered with their code, and are no operation.
//! - **A cancel stops no engine.** The stream shows nothing more at once; a
//!   piece or a run under way is finished and its text dropped, since the
//!   engines are shared with other sessions. A post-processing is cancelled
//!   where it is: one that waits leaves its queue, and one under way is
//!   told to stop.
//! - **A session that ends leaves nothing open:** its live streams end and
//!   their places are free, and its post-processings are cancelled.
//! - **The log never says what was said:** a line names the session, the
//!   operation, the model, how much audio and how long it took; of a
//!   post-processing the bytes of its message, how long it waited and ran,
//!   and how it ended.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use danywhere_core::post_process_job::{Job, JobModel};
use danywhere_core::recognition::{RunError, RunRequest};
use danywhere_core::server_protocol::{
    samples_from_pcm16, unmet, AudioHead, AudioKind, ClientMessage, ErrorCode, Limits,
    OfferedModel, OpId, Refusal, ServerMessage, PROTOCOL, SAMPLE_RATE,
};
use danywhere_core::speech_engine::{SpeechStream, StreamRequest, StreamSink, StreamUpdate};
use log::info;
use tokio::sync::mpsc::UnboundedSender;

use crate::engines::{Engines, LiveRefused, RunDone, RunOutcome, RunRefused};
use crate::post_process::{JobEvent, JobEvents, JobFailed, PostProcessing, TakenJob};

/// Where a session's messages go: to the task that writes them to the
/// connection. Threads of the engines write here too.
#[derive(Clone)]
pub struct Outbox(UnboundedSender<ServerMessage>);

impl Outbox {
    pub fn new(sender: UnboundedSender<ServerMessage>) -> Self {
        Self(sender)
    }
}

/// What a session is set up with.
#[derive(Debug, Clone)]
pub struct SessionConfig {
    /// The server's name, for `hello`.
    pub server: String,
    /// The server's build, for `hello`.
    pub version: String,
    /// The limits the session keeps, which `hello` names.
    pub limits: Limits,
    /// How many operations a session may have open at once.
    pub max_operations: usize,
    /// The largest message of a post-processing or its warm-up, in bytes of
    /// its text; 0: of any size.
    pub post_process_request_bytes: u32,
    /// Who the session is, for the log: the access key's name and the
    /// session's number.
    pub label: String,
}

/// What becomes of the connection after a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The session goes on.
    Open,
    /// The session has ended; the connection is to be closed.
    Close,
}

impl Outbox {
    /// Sends `message`; into nothing once the connection is gone.
    fn send(&self, message: ServerMessage) {
        let _ = self.0.send(message);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The samples in `seconds` of audio.
fn samples_in(seconds: u32) -> u64 {
    u64::from(seconds) * u64::from(SAMPLE_RATE)
}

/// `samples` of audio in seconds.
fn seconds_of(samples: u64) -> f64 {
    samples as f64 / f64::from(SAMPLE_RATE)
}

/// The code for audio the engines didn't take.
fn run_refusal(refused: RunRefused) -> ErrorCode {
    match refused {
        RunRefused::UnknownModel => ErrorCode::UnknownModel,
        RunRefused::NotWhole => ErrorCode::ModelNotWhole,
    }
}

/// The message that refuses operation `id` with `code`.
fn refusal(code: ErrorCode, id: OpId) -> ServerMessage {
    ServerMessage::Error { code, id: Some(id) }
}

/// How a stream stands, and its pieces that are with the engines.
#[derive(Default)]
struct Pieces {
    /// Pieces handed to the engines and not answered yet.
    under_way: usize,
    /// The app said that the audio has ended.
    ended: bool,
    /// The stream was dropped (a cancel, a limit, the session's end):
    /// nothing more is said of it.
    dropped: bool,
    /// `stream.ended` was sent.
    over: bool,
}

/// What a stream shares with the engines' threads.
struct StreamShared {
    id: OpId,
    label: String,
    out: Outbox,
    /// The samples received so far.
    received: AtomicU64,
    pieces: Mutex<Pieces>,
}

impl StreamShared {
    /// Passes the preview's `update` on, with the audio received by now.
    /// The engine sends none once its stream is dropped.
    fn update(&self, update: StreamUpdate) {
        let received_s = seconds_of(self.received.load(Ordering::Relaxed));
        self.out
            .send(ServerMessage::update(self.id, &update, received_s));
    }

    /// A piece goes to the engines.
    fn piece_begins(&self) {
        lock(&self.pieces).under_way += 1;
    }

    /// A piece is answered with `message`, unless the stream was dropped;
    /// the last answer of a stream whose audio has ended ends it.
    fn piece_answered(&self, message: ServerMessage) {
        let mut pieces = lock(&self.pieces);
        pieces.under_way = pieces.under_way.saturating_sub(1);
        if pieces.dropped {
            return;
        }
        self.out.send(message);
        self.end_if_done(&mut pieces);
    }

    /// The engines' answer to piece `piece` of `seconds` of audio.
    fn piece_done(&self, piece: u32, seconds: f64, result: Result<RunOutcome, RunError>) {
        let message = match result {
            Ok(outcome) => {
                info!(
                    "{}: piece {piece} of stream {}: {seconds:.1} s of audio in {} ms ({})",
                    self.label, self.id, outcome.ms, outcome.engine
                );
                ServerMessage::PieceDone {
                    id: self.id,
                    piece,
                    text: outcome.text.text,
                    language: outcome.text.language,
                    ms: outcome.ms,
                    engine: outcome.engine.to_string(),
                }
            }
            // The engine's own words stay out of the log and off the wire.
            Err(_) => {
                info!(
                    "{}: piece {piece} of stream {}: {seconds:.1} s of audio, the engine failed",
                    self.label, self.id
                );
                ServerMessage::PieceFailed {
                    id: self.id,
                    piece,
                    code: ErrorCode::EngineFailed,
                }
            }
        };
        self.piece_answered(message);
    }

    /// The audio has ended: the stream ends once every piece is answered.
    fn end(&self) {
        let mut pieces = lock(&self.pieces);
        pieces.ended = true;
        self.end_if_done(&mut pieces);
    }

    fn end_if_done(&self, pieces: &mut Pieces) {
        if pieces.ended && pieces.under_way == 0 && !pieces.over {
            pieces.over = true;
            self.out.send(ServerMessage::StreamEnded { id: self.id });
            info!(
                "{}: stream {} ended after {:.1} s of audio",
                self.label,
                self.id,
                seconds_of(self.received.load(Ordering::Relaxed))
            );
        }
    }

    fn has_ended(&self) -> bool {
        lock(&self.pieces).ended
    }
}

/// A stream: the recording's audio as it arrives.
struct StreamOp {
    /// The preview's stream; `None` without a preview, and once the audio
    /// has ended. Dropping it ends it in the engine and frees its place.
    live: Option<Box<dyn SpeechStream>>,
    /// The model that writes the pieces' text.
    text_model: Option<String>,
    language: Option<String>,
    shared: Arc<StreamShared>,
    /// The audio after the last cut, for the next piece; nothing is kept
    /// without a model for the text.
    rest: Vec<f32>,
    /// The sample the rest begins at, counted from the stream's beginning.
    cut_at: u64,
    /// The number after the last piece cut.
    next_piece: u32,
}

/// Whether a run was dropped, and whether it is answered.
#[derive(Default)]
struct RunState {
    dropped: bool,
    answered: bool,
}

/// What a run shares with the engines' threads.
struct RunShared {
    id: OpId,
    label: String,
    out: Outbox,
    state: Mutex<RunState>,
}

impl RunShared {
    /// The run is over; `message` says so unless the run was dropped.
    fn answer(&self, message: ServerMessage) {
        let mut state = lock(&self.state);
        state.answered = true;
        if !state.dropped {
            self.out.send(message);
        }
    }

    /// The engines' answer to the run's `seconds` of audio.
    fn done(&self, seconds: f64, result: Result<RunOutcome, RunError>) {
        let message = match result {
            Ok(outcome) => {
                info!(
                    "{}: run {}: {seconds:.1} s of audio in {} ms ({})",
                    self.label, self.id, outcome.ms, outcome.engine
                );
                ServerMessage::RunDone {
                    id: self.id,
                    text: outcome.text.text,
                    language: outcome.text.language,
                    ms: outcome.ms,
                    engine: outcome.engine.to_string(),
                }
            }
            // The engine's own words stay out of the log and off the wire.
            Err(_) => {
                info!(
                    "{}: run {}: {seconds:.1} s of audio, the engine failed",
                    self.label, self.id
                );
                ServerMessage::RunFailed {
                    id: self.id,
                    code: ErrorCode::EngineFailed,
                }
            }
        };
        self.answer(message);
    }
}

/// A run: one whole recording or piece.
struct RunOp {
    model: String,
    language: Option<String>,
    shared: Arc<RunShared>,
    /// Its one binary message hasn't come yet.
    awaits_audio: bool,
}

/// How the log names the model of a post-processing: its kind, and its id
/// where the server offers it. An id that only the app chose (a model or a
/// provider the server doesn't know, a provider's model) stays out of the
/// log, and a key always.
fn model_in_log(model: &JobModel, offered: bool) -> String {
    match (model, offered) {
        (JobModel::Own { id }, true) => format!("own model {id}"),
        (JobModel::Own { .. }, false) => "an own model the server doesn't offer".to_string(),
        (JobModel::Forwarded { provider, .. }, true) => format!("handed on to {provider}"),
        (JobModel::Forwarded { .. }, false) => {
            "a provider the server doesn't hand on to".to_string()
        }
    }
}

/// What the log says of a post-processing or its warm-up: who asked, of
/// which model, and how much. Nothing of its content is in it.
struct JobLine {
    label: String,
    /// `post-processing` or `warm-up`.
    what: &'static str,
    id: OpId,
    /// The model, as [`model_in_log`] names it.
    model: String,
    /// The bytes of its message.
    bytes: usize,
}

impl JobLine {
    /// The job's one line: how long it waited and ran, and how it ended.
    fn log(&self, waited_ms: u64, ms: u64, ended: &str) {
        info!(
            "{}: {} {}: {}, {} bytes, waited {waited_ms} ms, ran {ms} ms ({ended})",
            self.label, self.what, self.id, self.model, self.bytes
        );
    }
}

/// How a job that gave nothing ended, for the log: its codes, never a text.
fn failure_in_log(failed: &JobFailed) -> String {
    let code = failed.code;
    match (failed.reason, failed.status) {
        (Some(reason), Some(status)) => format!("{code:?}: {reason:?} {status}"),
        (Some(reason), None) => format!("{code:?}: {reason:?}"),
        (None, _) => format!("{code:?}"),
    }
}

/// What a post-processing or its warm-up shares with the queue's threads.
struct PostProcessShared {
    line: JobLine,
    out: Outbox,
    state: Mutex<RunState>,
}

impl PostProcessShared {
    /// What the queue says of the job goes on to the app, unless the job
    /// was dropped or has had its last word.
    fn told(&self, event: JobEvent) {
        let mut state = lock(&self.state);
        if state.dropped || state.answered {
            return;
        }
        let id = self.line.id;
        let last = match event {
            JobEvent::Queued(position) => {
                return self
                    .out
                    .send(ServerMessage::PostProcessQueued { id, position });
            }
            JobEvent::Done(result) => {
                self.line.log(result.waited_ms, result.ms, "done");
                ServerMessage::PostProcessDone { id, result }
            }
            JobEvent::Warmed { ms } => {
                self.line.log(0, ms, "warmed");
                ServerMessage::PostProcessWarmed { id, ms }
            }
            JobEvent::Failed(failed) => {
                self.line
                    .log(failed.waited_ms, failed.ms, &failure_in_log(&failed));
                ServerMessage::PostProcessFailed {
                    id,
                    code: failed.code,
                    reason: failed.reason,
                    status: failed.status,
                    answer: failed.answer,
                }
            }
        };
        state.answered = true;
        self.out.send(last);
    }
}

/// A post-processing or its warm-up: a job with the queue.
struct PostProcessOp {
    shared: Arc<PostProcessShared>,
    /// What cancels the job in the queue.
    taken: TakenJob,
}

enum Operation {
    Stream(StreamOp),
    Run(RunOp),
    PostProcess(PostProcessOp),
}

impl Operation {
    /// Whether the operation has said its last word, so that its number is
    /// free again.
    fn over(&self) -> bool {
        match self {
            Self::Stream(stream) => lock(&stream.shared.pieces).over,
            Self::Run(run) => lock(&run.shared.state).answered,
            Self::PostProcess(job) => lock(&job.shared.state).answered,
        }
    }

    /// From now on nothing is said of the operation: what the engines still
    /// run of it is finished and goes nowhere, and a post-processing is
    /// cancelled in its queue.
    fn drop_it(&self) {
        match self {
            Self::Stream(stream) => lock(&stream.shared.pieces).dropped = true,
            Self::Run(run) => lock(&run.shared.state).dropped = true,
            Self::PostProcess(job) => {
                let mut state = lock(&job.shared.state);
                state.dropped = true;
                let under_way = !state.answered;
                // The job's lock is let go before the queue is asked: the
                // queue's threads take it while they say something of a job.
                drop(state);
                // A job that has had its last word is with no queue.
                if under_way {
                    job.taken.cancel();
                }
            }
        }
    }
}

/// Hands piece `piece` of a stream to the engines; its answer goes out
/// through `shared`.
fn run_piece(
    engines: &dyn Engines,
    shared: &Arc<StreamShared>,
    model: &str,
    language: Option<String>,
    piece: u32,
    pcm: Vec<f32>,
) {
    let seconds = seconds_of(pcm.len() as u64);
    shared.piece_begins();
    let answer = Arc::clone(shared);
    let done: RunDone = Box::new(move |result| answer.piece_done(piece, seconds, result));
    // The protocol gives a piece its language and nothing else.
    let request = RunRequest {
        language,
        ..Default::default()
    };
    if let Err(refused) = engines.run(model, pcm, request, done) {
        // The offer changed under the stream.
        shared.piece_answered(ServerMessage::PieceFailed {
            id: shared.id,
            piece,
            code: run_refusal(refused),
        });
    }
}

/// One session: what the app does over one connection.
pub struct Session {
    engines: Arc<dyn Engines>,
    post_processing: Arc<dyn PostProcessing>,
    config: SessionConfig,
    out: Outbox,
    /// The operations that are open, by the number the app gave them.
    operations: HashMap<OpId, Operation>,
    /// When the last message came.
    last_message: Instant,
    /// The session has ended: it takes and says nothing more.
    closed: bool,
}

impl Session {
    /// A session on `engines` and on `post_processing` that answers through
    /// `out`, begun at `now`. It says `hello` at once.
    pub fn new(
        engines: Arc<dyn Engines>,
        post_processing: Arc<dyn PostProcessing>,
        config: SessionConfig,
        out: Outbox,
        now: Instant,
    ) -> Self {
        out.send(ServerMessage::Hello {
            protocol: PROTOCOL,
            server: config.server.clone(),
            version: config.version.clone(),
            models: engines.offer(),
            limits: config.limits,
            post_process: post_processing.offer(),
        });
        info!("{}: session begins", config.label);
        Self {
            engines,
            post_processing,
            config,
            out,
            operations: HashMap::new(),
            last_message: now,
            closed: false,
        }
    }

    /// Takes one text message of the app, at `now`.
    pub fn on_text(&mut self, text: &str, now: Instant) {
        if self.closed {
            return;
        }
        self.last_message = now;
        self.sweep();
        match ClientMessage::parse(text) {
            // What couldn't be read is named by its code alone.
            Err(code) => self.out.send(ServerMessage::Error { code, id: None }),
            Ok(ClientMessage::Ping { id }) => self.out.send(ServerMessage::Pong { id }),
            Ok(ClientMessage::StreamBegin {
                id,
                preview_model,
                text_model,
                language,
            }) => self.begin_stream(id, preview_model, text_model, language),
            Ok(ClientMessage::StreamCut { id, piece, end }) => self.cut(id, piece, end),
            Ok(ClientMessage::StreamEnd { id, piece }) => self.end_stream(id, piece),
            Ok(ClientMessage::Run {
                id,
                model,
                language,
            }) => self.begin_run(id, model, language),
            Ok(ClientMessage::PostProcess {
                id,
                model,
                requires,
                job,
            }) => self.post_process(id, &model, &requires, job, text.len(), false),
            Ok(ClientMessage::PostProcessWarm {
                id,
                model,
                requires,
                job,
            }) => self.post_process(id, &model, &requires, job, text.len(), true),
            Ok(ClientMessage::Cancel { id }) => self.cancel(id),
        }
    }

    /// Takes a post-processing, or with `warm` its warm-up, whose message
    /// had `bytes`: hands its job to the server's post-processing, which
    /// says what becomes of it. What isn't taken is answered with why not,
    /// in this order: something the job needs of a later build, its size,
    /// its number (an error of the session, as for a run), and what the
    /// post-processing itself refuses (its model, a queue that is full).
    fn post_process(
        &mut self,
        id: OpId,
        model: &JobModel,
        requires: &[String],
        job: Job,
        bytes: usize,
        warm: bool,
    ) {
        let line = JobLine {
            label: self.config.label.clone(),
            what: if warm { "warm-up" } else { "post-processing" },
            id,
            model: model_in_log(model, self.post_processing.offer().takes(model)),
            bytes,
        };
        let limit = usize::try_from(self.config.post_process_request_bytes).unwrap_or(usize::MAX);
        if unmet(requires).is_some() {
            return self.refuse_post_process(&line, ErrorCode::UnmetRequirement);
        }
        if limit > 0 && bytes > limit {
            return self.refuse_post_process(&line, ErrorCode::RequestTooLarge);
        }
        if !self.admits(id) {
            return;
        }
        let shared = Arc::new(PostProcessShared {
            line,
            out: self.out.clone(),
            state: Mutex::default(),
        });
        let told = Arc::clone(&shared);
        let events: JobEvents = Box::new(move |event| told.told(event));
        let taken = if warm {
            self.post_processing.warm(model, job, events)
        } else {
            self.post_processing.run(model, job, events)
        };
        match taken {
            // An operation from here until its last word or its cancel,
            // though it may have had its last word already.
            Ok(taken) => {
                let job = PostProcessOp { shared, taken };
                self.operations.insert(id, Operation::PostProcess(job));
            }
            Err(code) => self.refuse_post_process(&shared.line, code),
        }
    }

    /// Answers a post-processing or a warm-up that wasn't taken with why
    /// not; it is no operation.
    fn refuse_post_process(&self, line: &JobLine, code: ErrorCode) {
        line.log(0, 0, &format!("refused: {code:?}"));
        self.out.send(ServerMessage::PostProcessFailed {
            id: line.id,
            code,
            reason: None,
            status: None,
            answer: None,
        });
    }

    /// Takes one binary message of the app, at `now`.
    pub fn on_binary(&mut self, bytes: &[u8], now: Instant) {
        if self.closed {
            return;
        }
        self.last_message = now;
        self.sweep();
        let (head, samples) = match AudioHead::parse(bytes) {
            Ok(read) => read,
            Err(code) => return self.out.send(ServerMessage::Error { code, id: None }),
        };
        let pcm = match samples_from_pcm16(samples) {
            Ok(pcm) => pcm,
            Err(code) => return self.out.send(refusal(code, head.id)),
        };
        match head.kind {
            AudioKind::Stream => self.stream_audio(head.id, pcm),
            AudioKind::Run => self.run_audio(head.id, pcm),
        }
    }

    /// Says what time it is. A session that got no message for longer than
    /// the limit, not even a sign of life, ends: without an operation it is
    /// idle, and with one its connection is dead though it never closed (a
    /// network that dropped). The operations it leaves would hold a place
    /// for a live stream and one of its key's sessions for good otherwise.
    pub fn on_tick(&mut self, now: Instant) -> Verdict {
        if self.closed {
            return Verdict::Close;
        }
        self.sweep();
        let idle = Duration::from_secs(u64::from(self.config.limits.idle_seconds));
        if !idle.is_zero() && now.saturating_duration_since(self.last_message) >= idle {
            self.out.send(ServerMessage::Error {
                code: ErrorCode::Idle,
                id: None,
            });
            info!("{}: no message for {} s", self.config.label, idle.as_secs());
            self.close();
            return Verdict::Close;
        }
        Verdict::Open
    }

    /// Ends the session (the connection is gone): every operation is
    /// dropped, its live streams end and their places are free.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        let dropped = self.operations.len();
        for (_, operation) in self.operations.drain() {
            operation.drop_it();
        }
        info!(
            "{}: session ends ({dropped} operations dropped)",
            self.config.label
        );
    }

    /// Forgets the operations that have said their last word.
    fn sweep(&mut self) {
        self.operations.retain(|_, operation| !operation.over());
    }

    /// Whether a new operation may take the number `id`; refused with its
    /// code otherwise.
    fn admits(&self, id: OpId) -> bool {
        let code = if self.operations.contains_key(&id) {
            ErrorCode::DuplicateOperation
        } else if self.operations.len() >= self.config.max_operations {
            ErrorCode::TooManyOperations
        } else {
            return true;
        };
        self.out.send(refusal(code, id));
        false
    }

    /// The server's offer of `model`, if it has one.
    fn offered(&self, model: &str) -> Option<OfferedModel> {
        self.engines
            .offer()
            .into_iter()
            .find(|offered| offered.id == model)
    }

    fn begin_stream(
        &mut self,
        id: OpId,
        preview_model: Option<String>,
        text_model: Option<String>,
        language: Option<String>,
    ) {
        if !self.admits(id) {
            return;
        }
        if preview_model.is_none() && text_model.is_none() {
            return self.out.send(refusal(ErrorCode::NoModel, id));
        }
        // Both models are looked up before anything begins: never another
        // model, and no half a stream for a request that names a wrong one.
        if let Some(model) = &preview_model {
            match self.offered(model) {
                None => return self.out.send(refusal(ErrorCode::UnknownModel, id)),
                Some(offered) if !offered.live => {
                    return self.out.send(refusal(ErrorCode::ModelNotLive, id))
                }
                Some(_) => {}
            }
        }
        if let Some(model) = &text_model {
            match self.offered(model) {
                None => return self.out.send(refusal(ErrorCode::UnknownModel, id)),
                Some(offered) if !offered.whole => {
                    return self.out.send(refusal(ErrorCode::ModelNotWhole, id))
                }
                Some(_) => {}
            }
        }
        let shared = Arc::new(StreamShared {
            id,
            label: self.config.label.clone(),
            out: self.out.clone(),
            received: AtomicU64::new(0),
            pieces: Mutex::default(),
        });
        let mut live = None;
        if let Some(model) = &preview_model {
            let words = Arc::clone(&shared);
            let updates: StreamSink = Box::new(move |update| words.update(update));
            let request = StreamRequest {
                language: language.clone(),
            };
            match self.engines.begin_live(model, &request, updates) {
                Ok(stream) => live = Some(stream),
                Err(LiveRefused::UnknownModel) => {
                    return self.out.send(refusal(ErrorCode::UnknownModel, id))
                }
                Err(LiveRefused::NotLive) => {
                    return self.out.send(refusal(ErrorCode::ModelNotLive, id))
                }
                Err(refused) => {
                    let reason = if refused == LiveRefused::Busy {
                        Refusal::LiveBusy
                    } else {
                        Refusal::LiveUnavailable
                    };
                    self.out.send(ServerMessage::StreamRefused { id, reason });
                    info!(
                        "{}: stream {id} gets no preview from {model} ({reason:?})",
                        self.config.label
                    );
                    // The text still comes, where a model writes one.
                    if text_model.is_none() {
                        return;
                    }
                }
            }
        }
        let preview = live.is_some();
        info!(
            "{}: stream {id} begins (preview: {}, text: {}, language: {})",
            self.config.label,
            preview_model
                .as_deref()
                .filter(|_| preview)
                .unwrap_or("none"),
            text_model.as_deref().unwrap_or("none"),
            language.as_deref().unwrap_or("left to the model")
        );
        self.operations.insert(
            id,
            Operation::Stream(StreamOp {
                live,
                text_model,
                language,
                shared,
                rest: Vec::new(),
                cut_at: 0,
                next_piece: 0,
            }),
        );
        self.out.send(ServerMessage::StreamBegun { id, preview });
    }

    fn stream_audio(&mut self, id: OpId, pcm: Vec<f32>) {
        let limits = self.config.limits;
        // Audio for no open stream is dropped in silence: after a cancel
        // some is still on its way.
        let Some(Operation::Stream(stream)) = self.operations.get_mut(&id) else {
            return;
        };
        if stream.shared.has_ended() {
            return;
        }
        let samples = pcm.len() as u64;
        let received = stream.shared.received.fetch_add(samples, Ordering::Relaxed) + samples;
        let too_long = if limits.stream_seconds > 0 && received > samples_in(limits.stream_seconds)
        {
            Some(ErrorCode::StreamTooLong)
        } else {
            if let Some(live) = stream.live.as_mut() {
                live.feed(&pcm);
            }
            if stream.text_model.is_some() {
                stream.rest.extend_from_slice(&pcm);
            }
            // Nothing is kept longer than a piece may be.
            let kept = stream.rest.len() as u64;
            (limits.piece_seconds > 0 && kept > samples_in(limits.piece_seconds))
                .then_some(ErrorCode::PieceTooLong)
        };
        if let Some(code) = too_long {
            info!(
                "{}: stream {id} dropped after {:.1} s of audio ({code:?})",
                self.config.label,
                seconds_of(received)
            );
            self.drop_operation(id);
            self.out.send(refusal(code, id));
        }
    }

    fn cut(&mut self, id: OpId, piece: u32, end: u64) {
        let engines = Arc::clone(&self.engines);
        let out = self.out.clone();
        let Some(Operation::Stream(stream)) = self.operations.get_mut(&id) else {
            return out.send(refusal(ErrorCode::UnknownOperation, id));
        };
        if stream.shared.has_ended() {
            return out.send(refusal(ErrorCode::UnknownOperation, id));
        }
        let bad_cut = ServerMessage::PieceFailed {
            id,
            piece,
            code: ErrorCode::BadCut,
        };
        let Some(model) = stream.text_model.clone() else {
            return out.send(bad_cut);
        };
        let received = stream.shared.received.load(Ordering::Relaxed);
        if end <= stream.cut_at || end > received {
            return out.send(bad_cut);
        }
        // The rest holds the audio from the last cut to what was received,
        // so the piece is its beginning.
        let length = usize::try_from(end - stream.cut_at)
            .unwrap_or(usize::MAX)
            .min(stream.rest.len());
        let pcm: Vec<f32> = stream.rest.drain(..length).collect();
        stream.cut_at = end;
        stream.next_piece = piece.wrapping_add(1);
        run_piece(
            engines.as_ref(),
            &stream.shared,
            &model,
            stream.language.clone(),
            piece,
            pcm,
        );
    }

    fn end_stream(&mut self, id: OpId, piece: Option<u32>) {
        let engines = Arc::clone(&self.engines);
        let out = self.out.clone();
        let Some(Operation::Stream(stream)) = self.operations.get_mut(&id) else {
            return out.send(refusal(ErrorCode::UnknownOperation, id));
        };
        if stream.shared.has_ended() {
            return out.send(refusal(ErrorCode::UnknownOperation, id));
        }
        // The preview ends with the audio.
        stream.live = None;
        let rest = std::mem::take(&mut stream.rest);
        if let Some(model) = stream.text_model.clone() {
            if !rest.is_empty() {
                run_piece(
                    engines.as_ref(),
                    &stream.shared,
                    &model,
                    stream.language.clone(),
                    piece.unwrap_or(stream.next_piece),
                    rest,
                );
            }
        }
        stream.shared.end();
    }

    fn begin_run(&mut self, id: OpId, model: String, language: Option<String>) {
        if !self.admits(id) {
            return;
        }
        let code = match self.offered(&model) {
            None => Some(ErrorCode::UnknownModel),
            Some(offered) if !offered.whole => Some(ErrorCode::ModelNotWhole),
            Some(_) => None,
        };
        if let Some(code) = code {
            return self.out.send(ServerMessage::RunFailed { id, code });
        }
        let shared = Arc::new(RunShared {
            id,
            label: self.config.label.clone(),
            out: self.out.clone(),
            state: Mutex::default(),
        });
        self.operations.insert(
            id,
            Operation::Run(RunOp {
                model,
                language,
                shared,
                awaits_audio: true,
            }),
        );
    }

    fn run_audio(&mut self, id: OpId, pcm: Vec<f32>) {
        let limits = self.config.limits;
        // Audio for no open run is dropped in silence.
        let Some(Operation::Run(run)) = self.operations.get_mut(&id) else {
            return;
        };
        // One binary message per run: a second one is dropped.
        if !std::mem::take(&mut run.awaits_audio) {
            return;
        }
        let samples = pcm.len() as u64;
        let seconds = seconds_of(samples);
        if limits.piece_seconds > 0 && samples > samples_in(limits.piece_seconds) {
            info!(
                "{}: run {id}: {seconds:.1} s of audio are more than a piece may be",
                self.config.label
            );
            return run.shared.answer(ServerMessage::RunFailed {
                id,
                code: ErrorCode::PieceTooLong,
            });
        }
        let answer = Arc::clone(&run.shared);
        let done: RunDone = Box::new(move |result| answer.done(seconds, result));
        let request = RunRequest {
            language: run.language.clone(),
            ..Default::default()
        };
        if let Err(refused) = self.engines.run(&run.model, pcm, request, done) {
            // The offer changed under the run.
            run.shared.answer(ServerMessage::RunFailed {
                id,
                code: run_refusal(refused),
            });
        }
    }

    fn cancel(&mut self, id: OpId) {
        // A cancel of what has ended, or never was, is nothing.
        if self.drop_operation(id) {
            info!("{}: operation {id} cancelled", self.config.label);
        }
    }

    /// Takes the operation `id` out, whether there was one: it shows and
    /// says nothing more, and its live stream ends. What the engines still
    /// run of it is finished, and its text dropped.
    fn drop_operation(&mut self, id: OpId) -> bool {
        let Some(operation) = self.operations.remove(&id) else {
            return false;
        };
        operation.drop_it();
        true
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests;

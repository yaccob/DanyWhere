//! DanyWhere Server: one session as logic without a network.
//!
//! A session takes the app's messages ([`Session::on_text`],
//! [`Session::on_binary`]), asks the engines ([`Engines`]) and answers
//! through its [`Outbox`]; the engines' threads answer through it too. It
//! has no clock of its own: whoever drives it says what time it is, so that
//! its limits are tested without waiting.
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
//! - **A cancel stops no engine.** The stream shows nothing more at once; a
//!   piece or a run under way is finished and its text dropped, since the
//!   engines are shared with other sessions.
//! - **A session that ends leaves nothing open:** its live streams end and
//!   their places are free.
//! - **The log never says what was said:** a line names the session, the
//!   operation, the model, how much audio and how long it took.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use danywhere_core::recognition::{RunError, RunRequest};
use danywhere_core::server_protocol::{
    fit_vocabulary, samples_from_pcm16, AudioHead, AudioKind, ClientMessage, ErrorCode, Limits,
    OfferedModel, OpId, Refusal, RunWishes, ServerMessage, PROTOCOL, SAMPLE_RATE,
};
use danywhere_core::speech_engine::{SpeechStream, StreamRequest, StreamSink, StreamUpdate};
use log::info;
use tokio::sync::mpsc::UnboundedSender;

use crate::engines::{Engines, LiveRefused, RunDone, RunOutcome, RunRefused};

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

/// What an engine is asked for a run or a piece: its language and what the
/// app wishes beside it, the word list within the protocol's limits. The app
/// fits its list before it sends it; whatever a client sends is fitted here
/// once more, and a list that is too long loses its end instead of failing
/// the run.
fn run_request(language: Option<String>, wishes: RunWishes) -> RunRequest {
    RunRequest {
        language,
        vocabulary: fit_vocabulary(&wishes.vocabulary),
        translate: wishes.translate,
        retry_failed: wishes.retry,
    }
}

/// Says in the log that the operation `what` `id` carries a word list: how
/// many terms the engine is asked with, and how many were sent where that is
/// another number. Never a term: a word list is as private as what was said.
fn note_word_list(label: &str, what: &str, id: OpId, sent: usize, asked: usize) {
    if sent == 0 {
        return;
    }
    if sent == asked {
        info!("{label}: {what} {id} carries a word list of {asked} terms");
    } else {
        info!("{label}: {what} {id} carries a word list of {asked} terms ({sent} were sent)");
    }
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
    /// What that model is asked for every piece: the stream's language and
    /// its wishes.
    request: RunRequest,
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
    /// What the model is asked: the run's language and its wishes.
    request: RunRequest,
    shared: Arc<RunShared>,
    /// Its one binary message hasn't come yet.
    awaits_audio: bool,
}

enum Operation {
    Stream(StreamOp),
    Run(RunOp),
}

impl Operation {
    /// Whether the operation has said its last word, so that its number is
    /// free again.
    fn over(&self) -> bool {
        match self {
            Self::Stream(stream) => lock(&stream.shared.pieces).over,
            Self::Run(run) => lock(&run.shared.state).answered,
        }
    }

    /// From now on nothing is said of the operation: what the engines still
    /// run of it is finished and goes nowhere.
    fn drop_it(&self) {
        match self {
            Self::Stream(stream) => lock(&stream.shared.pieces).dropped = true,
            Self::Run(run) => lock(&run.shared.state).dropped = true,
        }
    }
}

/// Hands piece `piece` of a stream to the engines, asked with the stream's
/// `request`; its answer goes out through `shared`.
fn run_piece(
    engines: &dyn Engines,
    shared: &Arc<StreamShared>,
    model: &str,
    request: RunRequest,
    piece: u32,
    pcm: Vec<f32>,
) {
    let seconds = seconds_of(pcm.len() as u64);
    shared.piece_begins();
    let answer = Arc::clone(shared);
    let done: RunDone = Box::new(move |result| answer.piece_done(piece, seconds, result));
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
    /// A session on `engines` that answers through `out`, begun at `now`.
    /// It says `hello` at once.
    pub fn new(
        engines: Arc<dyn Engines>,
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
        });
        info!("{}: session begins", config.label);
        Self {
            engines,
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
                wishes,
            }) => self.begin_stream(id, preview_model, text_model, language, wishes),
            Ok(ClientMessage::StreamCut { id, piece, end }) => self.cut(id, piece, end),
            Ok(ClientMessage::StreamEnd { id, piece }) => self.end_stream(id, piece),
            Ok(ClientMessage::Run {
                id,
                model,
                language,
                wishes,
            }) => self.begin_run(id, model, language, wishes),
            Ok(ClientMessage::Cancel { id }) => self.cancel(id),
        }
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
        wishes: RunWishes,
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
        // The wishes are for the model that writes the text; a stream
        // without one has nobody to ask.
        let sent = wishes.vocabulary.len();
        let request = run_request(language, wishes);
        if text_model.is_some() {
            note_word_list(
                &self.config.label,
                "stream",
                id,
                sent,
                request.vocabulary.len(),
            );
        }
        self.operations.insert(
            id,
            Operation::Stream(StreamOp {
                live,
                text_model,
                request,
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
            stream.request.clone(),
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
                    stream.request.clone(),
                    piece.unwrap_or(stream.next_piece),
                    rest,
                );
            }
        }
        stream.shared.end();
    }

    fn begin_run(&mut self, id: OpId, model: String, language: Option<String>, wishes: RunWishes) {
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
        let sent = wishes.vocabulary.len();
        let request = run_request(language, wishes);
        note_word_list(
            &self.config.label,
            "run",
            id,
            sent,
            request.vocabulary.len(),
        );
        self.operations.insert(
            id,
            Operation::Run(RunOp {
                model,
                request,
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
        // The run has its one binary message: nothing asks for it again.
        let request = std::mem::take(&mut run.request);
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
pub(crate) mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, Once, PoisonError};
    use std::time::Duration;

    use danywhere_core::recognition::testing::RecordingRuns;
    use danywhere_core::recognition::{RunEngine, RunError, RunRequest, RunText};
    use danywhere_core::server_protocol::{
        audio_message, AudioHead, AudioKind, ClientMessage as App, ErrorCode, OfferedModel, OpId,
        Refusal, RunWishes, ServerMessage as Server, UpdateKind, MAX_VOCABULARY_TERMS, PROTOCOL,
    };
    use danywhere_core::speech_engine::testing::RecordingEngine;
    use danywhere_core::speech_engine::{
        SpeechEngine, SpeechStream, StreamRequest, StreamSink, StreamUpdate,
    };
    use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

    use crate::engines::{LiveRefused, RunDone, RunOutcome, RunRefused};

    /// The model that shows words while a recording runs.
    const LIVE: &str = "nemotron-3.5-asr-streaming-0.6b";
    /// The model that writes the text.
    const TEXT: &str = "parakeet-ultra";
    /// One second of audio, in samples.
    const SECOND: usize = 16_000;

    /// The server's engines on the core's fakes: some places for a live
    /// stream, each a [`RecordingEngine`], and one [`RecordingRuns`] for the
    /// text. A run is asked of the fake at once; a test may hold its result
    /// back, as a run under way.
    struct TestEngines {
        places: Vec<RecordingEngine>,
        taken: Arc<Mutex<Vec<bool>>>,
        runs: RecordingRuns,
        unavailable: AtomicBool,
        hold: AtomicBool,
        held: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
    }

    impl TestEngines {
        fn with_places(places: usize) -> Arc<Self> {
            Arc::new(Self {
                places: (0..places).map(|_| RecordingEngine::default()).collect(),
                taken: Arc::new(Mutex::new(vec![false; places])),
                runs: RecordingRuns::default(),
                unavailable: AtomicBool::new(false),
                hold: AtomicBool::new(false),
                held: Mutex::new(Vec::new()),
            })
        }

        /// From now on a run's result waits for [`release_results`](Self::release_results).
        fn hold_results(&self) {
            self.hold.store(true, Ordering::SeqCst);
        }

        /// Hands out the results held back, in order; how many.
        fn release_results(&self) -> usize {
            let held = std::mem::take(&mut *self.held.lock().unwrap());
            let count = held.len();
            for deliver in held {
                deliver();
            }
            count
        }

        fn streams_begun(&self) -> usize {
            self.places.iter().map(|place| place.requests().len()).sum()
        }

        fn streams_ended(&self) -> usize {
            self.places.iter().map(RecordingEngine::ended).sum()
        }

        /// The samples of every run, in order.
        fn run_samples(&self) -> Vec<usize> {
            self.runs
                .runs()
                .iter()
                .map(|(samples, _)| *samples)
                .collect()
        }
    }

    impl Engines for TestEngines {
        fn offer(&self) -> Vec<OfferedModel> {
            vec![
                OfferedModel {
                    id: LIVE.to_string(),
                    live: true,
                    whole: false,
                    ..OfferedModel::default()
                },
                OfferedModel {
                    id: TEXT.to_string(),
                    live: false,
                    whole: true,
                    ..OfferedModel::default()
                },
            ]
        }

        fn begin_live(
            &self,
            model: &str,
            request: &StreamRequest,
            updates: StreamSink,
        ) -> Result<Box<dyn SpeechStream>, LiveRefused> {
            if model != LIVE {
                return Err(if model == TEXT {
                    LiveRefused::NotLive
                } else {
                    LiveRefused::UnknownModel
                });
            }
            if self.unavailable.load(Ordering::SeqCst) {
                return Err(LiveRefused::Unavailable);
            }
            let mut taken = self.taken.lock().unwrap();
            let Some(index) = taken.iter().position(|taken| !taken) else {
                return Err(LiveRefused::Busy);
            };
            let engine = &self.places[index];
            if !engine.load(Path::new(model)) {
                return Err(LiveRefused::Unavailable);
            }
            let stream = engine
                .begin_stream(request, updates)
                .ok_or(LiveRefused::Unavailable)?;
            taken[index] = true;
            Ok(Box::new(Place {
                stream: Some(stream),
                taken: Arc::clone(&self.taken),
                index,
            }))
        }

        fn run(
            &self,
            model: &str,
            pcm: Vec<f32>,
            request: RunRequest,
            done: RunDone,
        ) -> Result<(), RunRefused> {
            if model != TEXT {
                return Err(if model == LIVE {
                    RunRefused::NotWhole
                } else {
                    RunRefused::UnknownModel
                });
            }
            let result = self
                .runs
                .run(&pcm, &request, Duration::from_secs(1))
                .map(|text| RunOutcome {
                    text,
                    ms: 7,
                    engine: "fake",
                });
            if self.hold.load(Ordering::SeqCst) {
                self.held
                    .lock()
                    .unwrap()
                    .push(Box::new(move || done(result)));
            } else {
                done(result);
            }
            Ok(())
        }
    }

    /// A live stream in one of the fake's places; dropping it frees the
    /// place.
    struct Place {
        stream: Option<Box<dyn SpeechStream>>,
        taken: Arc<Mutex<Vec<bool>>>,
        index: usize,
    }

    impl SpeechStream for Place {
        fn feed(&mut self, pcm: &[f32]) {
            if let Some(stream) = self.stream.as_mut() {
                stream.feed(pcm);
            }
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            self.stream = None;
            self.taken.lock().unwrap()[self.index] = false;
        }
    }

    fn limits() -> Limits {
        Limits {
            stream_seconds: 600,
            piece_seconds: 60,
            idle_seconds: 60,
            sessions_per_key: 2,
        }
    }

    /// A session with its engines, what it sent and the time it is told.
    struct Rig {
        session: Session,
        engines: Arc<TestEngines>,
        received: UnboundedReceiver<Server>,
        now: Instant,
    }

    impl Rig {
        fn on(engines: Arc<TestEngines>, limits: Limits, label: &str) -> Self {
            let (sender, received) = unbounded_channel();
            let now = Instant::now();
            let config = SessionConfig {
                server: "testserver".to_string(),
                version: "0.0.0".to_string(),
                limits,
                max_operations: 4,
                label: label.to_string(),
            };
            let session = Session::new(engines.clone(), config, Outbox::new(sender), now);
            Self {
                session,
                engines,
                received,
                now,
            }
        }

        /// A session on one live place, its `hello` taken already.
        fn new() -> Self {
            let mut rig = Self::on(TestEngines::with_places(1), limits(), "test");
            rig.got();
            rig
        }

        fn say(&mut self, message: App) {
            self.session.on_text(&message.to_json(), self.now);
        }

        /// A binary message with `samples` of audio for operation `id`.
        fn audio(&mut self, kind: AudioKind, id: OpId, samples: usize) {
            let message = audio_message(AudioHead { kind, id }, &vec![0.25; samples]);
            self.session.on_binary(&message, self.now);
        }

        /// What the session sent since the last look.
        fn got(&mut self) -> Vec<Server> {
            let mut got = Vec::new();
            while let Ok(message) = self.received.try_recv() {
                got.push(message);
            }
            got
        }

        /// A tick `seconds` later.
        fn later(&mut self, seconds: u64) -> Verdict {
            self.now += Duration::from_secs(seconds);
            self.session.on_tick(self.now)
        }
    }

    fn nothing() -> Vec<Server> {
        Vec::new()
    }

    fn begin(id: OpId, preview: bool, text: bool) -> App {
        App::StreamBegin {
            id,
            preview_model: preview.then(|| LIVE.to_string()),
            text_model: text.then(|| TEXT.to_string()),
            language: Some("de".to_string()),
            wishes: RunWishes::default(),
        }
    }

    fn cut(id: OpId, piece: u32, end: usize) -> App {
        App::StreamCut {
            id,
            piece,
            end: end as u64,
        }
    }

    fn end(id: OpId) -> App {
        App::StreamEnd { id, piece: None }
    }

    fn run(id: OpId) -> App {
        App::Run {
            id,
            model: TEXT.to_string(),
            language: None,
            wishes: RunWishes::default(),
        }
    }

    fn begun(id: OpId, preview: bool) -> Server {
        Server::StreamBegun { id, preview }
    }

    /// The answer to a piece the fake ran without being told what to say.
    fn piece_done(id: OpId, piece: u32) -> Server {
        Server::PieceDone {
            id,
            piece,
            text: RecordingRuns::TEXT.to_string(),
            language: None,
            ms: 7,
            engine: "fake".to_string(),
        }
    }

    fn run_done(id: OpId) -> Server {
        Server::RunDone {
            id,
            text: RecordingRuns::TEXT.to_string(),
            language: None,
            ms: 7,
            engine: "fake".to_string(),
        }
    }

    fn refused(code: ErrorCode, id: OpId) -> Server {
        Server::Error { code, id: Some(id) }
    }

    #[test]
    fn a_session_begins_with_hello_the_offer_and_the_limits() {
        let mut rig = Rig::on(TestEngines::with_places(1), limits(), "hello");
        let offer = rig.engines.offer();
        assert_eq!(
            rig.got(),
            vec![Server::Hello {
                protocol: PROTOCOL,
                server: "testserver".to_string(),
                version: "0.0.0".to_string(),
                models: offer,
                limits: limits(),
            }]
        );
    }

    #[test]
    fn a_model_the_server_does_not_offer_is_an_error_and_never_another_model() {
        let mut rig = Rig::new();
        rig.say(App::StreamBegin {
            id: 1,
            preview_model: Some("whisper-small".to_string()),
            text_model: Some(TEXT.to_string()),
            language: None,
            wishes: RunWishes::default(),
        });
        rig.say(App::StreamBegin {
            id: 2,
            preview_model: Some(LIVE.to_string()),
            text_model: Some("canary-1b-v2".to_string()),
            language: None,
            wishes: RunWishes::default(),
        });
        rig.say(App::Run {
            id: 3,
            model: "whisper-large-v3-turbo".to_string(),
            language: None,
            wishes: RunWishes::default(),
        });
        rig.audio(AudioKind::Run, 3, SECOND);
        assert_eq!(
            rig.got(),
            vec![
                refused(ErrorCode::UnknownModel, 1),
                refused(ErrorCode::UnknownModel, 2),
                Server::RunFailed {
                    id: 3,
                    code: ErrorCode::UnknownModel
                },
            ]
        );
        assert_eq!(rig.engines.streams_begun(), 0);
        assert!(rig.engines.runs.runs().is_empty());
    }

    #[test]
    fn a_model_is_asked_only_for_what_it_offers() {
        let mut rig = Rig::new();
        rig.say(App::StreamBegin {
            id: 1,
            preview_model: Some(TEXT.to_string()),
            text_model: None,
            language: None,
            wishes: RunWishes::default(),
        });
        rig.say(App::StreamBegin {
            id: 2,
            preview_model: None,
            text_model: Some(LIVE.to_string()),
            language: None,
            wishes: RunWishes::default(),
        });
        rig.say(App::Run {
            id: 3,
            model: LIVE.to_string(),
            language: None,
            wishes: RunWishes::default(),
        });
        rig.say(App::StreamBegin {
            id: 4,
            preview_model: None,
            text_model: None,
            language: None,
            wishes: RunWishes::default(),
        });
        assert_eq!(
            rig.got(),
            vec![
                refused(ErrorCode::ModelNotLive, 1),
                refused(ErrorCode::ModelNotWhole, 2),
                Server::RunFailed {
                    id: 3,
                    code: ErrorCode::ModelNotWhole
                },
                refused(ErrorCode::NoModel, 4),
            ]
        );
        assert_eq!(rig.engines.streams_begun(), 0);
        assert!(rig.engines.runs.runs().is_empty());
    }

    #[test]
    fn a_stream_with_a_preview_model_passes_the_engines_words_on() {
        let mut rig = Rig::new();
        rig.say(begin(1, true, false));
        assert_eq!(rig.got(), vec![begun(1, true)]);

        rig.audio(AudioKind::Stream, 1, SECOND / 2);
        assert!(rig.engines.places[0].report(StreamUpdate::Partial(" Heute ist".to_string())));
        rig.audio(AudioKind::Stream, 1, SECOND / 2);
        assert!(rig.engines.places[0].report(StreamUpdate::Final(" Heute".to_string())));
        assert_eq!(
            rig.got(),
            vec![
                Server::StreamUpdate {
                    id: 1,
                    kind: UpdateKind::Partial,
                    text: " Heute ist".to_string(),
                    received_s: 0.5
                },
                Server::StreamUpdate {
                    id: 1,
                    kind: UpdateKind::Final,
                    text: " Heute".to_string(),
                    received_s: 1.0
                },
            ]
        );
        assert_eq!(rig.engines.places[0].loads(), vec![PathBuf::from(LIVE)]);
        assert_eq!(
            rig.engines.places[0].requests(),
            vec![StreamRequest {
                language: Some("de".to_string())
            }]
        );
        assert_eq!(rig.engines.places[0].samples(), SECOND);

        // Without a model for the text nothing is run at the end.
        rig.say(end(1));
        assert_eq!(rig.got(), vec![Server::StreamEnded { id: 1 }]);
        assert_eq!(rig.engines.places[0].ended(), 1);
        assert!(rig.engines.runs.runs().is_empty());
    }

    #[test]
    fn a_stream_with_a_text_model_runs_each_piece_from_the_last_cut_to_its_end() {
        let mut rig = Rig::new();
        rig.say(begin(1, false, true));
        assert_eq!(rig.got(), vec![begun(1, false)]);

        rig.audio(AudioKind::Stream, 1, 3 * SECOND);
        // The cut is certain only once audio after it has arrived: the
        // third second stays for the next piece.
        rig.say(cut(1, 0, 2 * SECOND));
        rig.audio(AudioKind::Stream, 1, 2 * SECOND);
        rig.say(cut(1, 1, 5 * SECOND));
        assert_eq!(rig.got(), vec![piece_done(1, 0), piece_done(1, 1)]);
        let german = RunRequest {
            language: Some("de".to_string()),
            ..Default::default()
        };
        assert_eq!(
            rig.engines.runs.runs(),
            vec![(2 * SECOND, german.clone()), (3 * SECOND, german)]
        );
        // No place for a live stream is taken without a preview.
        assert_eq!(rig.engines.streams_begun(), 0);
    }

    #[test]
    fn the_end_of_a_stream_runs_what_is_left_and_ends_once_every_piece_is_answered() {
        let mut rig = Rig::new();
        rig.engines.hold_results();
        rig.say(begin(1, true, true));
        rig.audio(AudioKind::Stream, 1, 4 * SECOND);
        rig.say(cut(1, 0, 3 * SECOND));
        rig.say(end(1));
        // The preview has ended with the audio; both pieces are under way.
        assert_eq!(rig.got(), vec![begun(1, true)]);
        assert_eq!(rig.engines.streams_ended(), 1);
        assert_eq!(rig.engines.places[0].samples(), 4 * SECOND);

        assert_eq!(rig.engines.release_results(), 2);
        assert_eq!(
            rig.got(),
            vec![
                piece_done(1, 0),
                piece_done(1, 1),
                Server::StreamEnded { id: 1 }
            ]
        );
        assert_eq!(rig.engines.run_samples(), vec![3 * SECOND, SECOND]);
    }

    #[test]
    fn the_last_piece_has_the_number_the_app_gives_it_and_an_empty_rest_is_no_piece() {
        let mut rig = Rig::new();
        rig.say(begin(1, false, true));
        rig.audio(AudioKind::Stream, 1, SECOND);
        rig.say(App::StreamEnd {
            id: 1,
            piece: Some(7),
        });
        rig.say(begin(2, false, true));
        rig.audio(AudioKind::Stream, 2, SECOND);
        rig.say(cut(2, 0, SECOND));
        rig.say(end(2));
        assert_eq!(
            rig.got(),
            vec![
                begun(1, false),
                piece_done(1, 7),
                Server::StreamEnded { id: 1 },
                begun(2, false),
                piece_done(2, 0),
                Server::StreamEnded { id: 2 },
            ]
        );
        assert_eq!(rig.engines.run_samples(), vec![SECOND, SECOND]);
    }

    #[test]
    fn a_cut_before_the_last_one_or_after_the_audio_received_fails_its_piece_alone() {
        let mut rig = Rig::new();
        let bad = |piece| Server::PieceFailed {
            id: 1,
            piece,
            code: ErrorCode::BadCut,
        };
        rig.say(begin(1, false, true));
        rig.audio(AudioKind::Stream, 1, 4 * SECOND);
        rig.say(cut(1, 0, 2 * SECOND));
        // Nothing since the last cut, before it, after the audio received.
        rig.say(cut(1, 1, 2 * SECOND));
        rig.say(cut(1, 2, SECOND));
        rig.say(cut(1, 3, 5 * SECOND));
        // The stream goes on.
        rig.say(cut(1, 4, 4 * SECOND));
        assert_eq!(
            rig.got(),
            vec![
                begun(1, false),
                piece_done(1, 0),
                bad(1),
                bad(2),
                bad(3),
                piece_done(1, 4)
            ]
        );
        assert_eq!(rig.engines.run_samples(), vec![2 * SECOND, 2 * SECOND]);

        // A stream without a model for the text has nothing to cut.
        rig.say(begin(2, true, false));
        rig.audio(AudioKind::Stream, 2, SECOND);
        rig.say(cut(2, 0, SECOND));
        assert_eq!(
            rig.got(),
            vec![
                begun(2, true),
                Server::PieceFailed {
                    id: 2,
                    piece: 0,
                    code: ErrorCode::BadCut
                }
            ]
        );
    }

    #[test]
    fn a_run_takes_one_binary_message_and_answers_with_its_text() {
        let mut rig = Rig::new();
        rig.engines.runs.answer_run(Ok(RunText {
            text: "Guten Morgen.".to_string(),
            language: Some("de".to_string()),
        }));
        rig.say(run(5));
        assert_eq!(rig.got(), nothing());
        rig.audio(AudioKind::Run, 5, 7 * SECOND);
        // A second binary message for the same run is dropped.
        rig.audio(AudioKind::Run, 5, SECOND);
        assert_eq!(
            rig.got(),
            vec![Server::RunDone {
                id: 5,
                text: "Guten Morgen.".to_string(),
                language: Some("de".to_string()),
                ms: 7,
                engine: "fake".to_string(),
            }]
        );
        assert_eq!(
            rig.engines.runs.runs(),
            vec![(7 * SECOND, RunRequest::default())]
        );
    }

    #[test]
    fn a_piece_or_a_run_the_engine_fails_is_answered_with_its_code_and_the_stream_goes_on() {
        let mut rig = Rig::new();
        rig.engines.runs.answer_run(Err(RunError::Failed(
            "the helper process ended".to_string(),
        )));
        rig.say(begin(1, false, true));
        rig.audio(AudioKind::Stream, 1, 2 * SECOND);
        rig.say(cut(1, 0, SECOND));
        rig.say(cut(1, 1, 2 * SECOND));
        rig.engines
            .runs
            .answer_run(Err(RunError::Failed("it took too long".to_string())));
        rig.say(run(2));
        rig.audio(AudioKind::Run, 2, SECOND);
        assert_eq!(
            rig.got(),
            vec![
                begun(1, false),
                Server::PieceFailed {
                    id: 1,
                    piece: 0,
                    code: ErrorCode::EngineFailed
                },
                piece_done(1, 1),
                Server::RunFailed {
                    id: 2,
                    code: ErrorCode::EngineFailed
                },
            ]
        );
    }

    #[test]
    fn a_cancel_drops_a_stream_at_once_and_a_piece_under_way_is_finished_and_its_text_dropped() {
        let mut rig = Rig::new();
        rig.engines.hold_results();
        rig.say(begin(1, true, true));
        rig.audio(AudioKind::Stream, 1, 2 * SECOND);
        rig.say(cut(1, 0, SECOND));
        rig.say(App::Cancel { id: 1 });
        assert_eq!(
            rig.engines.streams_ended(),
            1,
            "the preview's stream ends with the cancel"
        );
        // Audio and words still on their way are dropped in silence.
        rig.audio(AudioKind::Stream, 1, SECOND);
        assert!(!rig.engines.places[0].report(StreamUpdate::Partial(" zu spät".to_string())));
        assert_eq!(rig.engines.places[0].samples(), 2 * SECOND);
        // The piece was handed over and is run to its end: no engine is
        // stopped for a cancel. Its text goes nowhere.
        assert_eq!(rig.engines.run_samples(), vec![SECOND]);
        assert_eq!(rig.engines.release_results(), 1);
        assert_eq!(rig.got(), vec![begun(1, true)]);
        // A cancel of what is gone, or never was, is nothing.
        rig.say(App::Cancel { id: 1 });
        rig.say(App::Cancel { id: 99 });
        assert_eq!(rig.got(), nothing());
    }

    #[test]
    fn a_cancelled_run_is_finished_by_the_engine_and_its_text_dropped() {
        let mut rig = Rig::new();
        rig.engines.hold_results();
        rig.say(run(1));
        rig.audio(AudioKind::Run, 1, SECOND);
        rig.say(App::Cancel { id: 1 });
        assert_eq!(rig.engines.release_results(), 1);
        assert_eq!(rig.got(), nothing());
        // Its number is free again.
        rig.say(run(1));
        rig.audio(AudioKind::Run, 1, 2 * SECOND);
        assert_eq!(rig.engines.release_results(), 1);
        assert_eq!(rig.got(), vec![run_done(1)]);
        assert_eq!(rig.engines.run_samples(), vec![SECOND, 2 * SECOND]);
    }

    #[test]
    fn when_every_live_place_is_taken_the_stream_is_refused_and_its_text_still_comes() {
        let engines = TestEngines::with_places(1);
        let mut first = Rig::on(engines.clone(), limits(), "first");
        let mut second = Rig::on(engines.clone(), limits(), "second");
        first.got();
        second.got();

        first.say(begin(1, true, false));
        second.say(begin(1, true, true));
        assert_eq!(
            second.got(),
            vec![
                Server::StreamRefused {
                    id: 1,
                    reason: Refusal::LiveBusy
                },
                begun(1, false)
            ]
        );
        second.audio(AudioKind::Stream, 1, SECOND);
        second.say(end(1));
        assert_eq!(
            second.got(),
            vec![piece_done(1, 0), Server::StreamEnded { id: 1 }]
        );
        // None of it went to the place the other session holds.
        assert_eq!(engines.places[0].samples(), 0);

        // Without a model for the text nothing is left of a refused stream.
        second.say(begin(2, true, false));
        assert_eq!(
            second.got(),
            vec![Server::StreamRefused {
                id: 2,
                reason: Refusal::LiveBusy
            }]
        );
        second.audio(AudioKind::Stream, 2, SECOND);
        second.say(end(2));
        assert_eq!(second.got(), vec![refused(ErrorCode::UnknownOperation, 2)]);

        // The place is free again once its stream has ended.
        first.say(end(1));
        second.say(begin(3, true, false));
        assert_eq!(second.got(), vec![begun(3, true)]);
    }

    #[test]
    fn a_preview_that_cannot_run_is_refused_with_its_reason() {
        let mut rig = Rig::new();
        rig.engines.unavailable.store(true, Ordering::SeqCst);
        rig.say(begin(1, true, true));
        assert_eq!(
            rig.got(),
            vec![
                Server::StreamRefused {
                    id: 1,
                    reason: Refusal::LiveUnavailable
                },
                begun(1, false)
            ]
        );
    }

    #[test]
    fn a_stream_longer_than_the_limit_is_dropped_with_its_code() {
        let short = Limits {
            stream_seconds: 3,
            ..limits()
        };
        let mut rig = Rig::on(TestEngines::with_places(1), short, "long stream");
        rig.got();
        rig.say(begin(1, true, false));
        // Exactly the limit is within it.
        rig.audio(AudioKind::Stream, 1, 3 * SECOND);
        assert_eq!(rig.got(), vec![begun(1, true)]);
        rig.audio(AudioKind::Stream, 1, 1);
        assert_eq!(rig.got(), vec![refused(ErrorCode::StreamTooLong, 1)]);
        assert_eq!(rig.engines.streams_ended(), 1);
        rig.say(end(1));
        assert_eq!(rig.got(), vec![refused(ErrorCode::UnknownOperation, 1)]);
    }

    #[test]
    fn a_piece_longer_than_the_limit_is_refused_in_a_stream_and_as_a_run() {
        let short = Limits {
            piece_seconds: 2,
            ..limits()
        };
        let mut rig = Rig::on(TestEngines::with_places(1), short, "long piece");
        rig.got();
        rig.say(begin(1, false, true));
        rig.audio(AudioKind::Stream, 1, 2 * SECOND);
        rig.say(cut(1, 0, 2 * SECOND));
        // More audio after the last cut than a piece may hold.
        rig.audio(AudioKind::Stream, 1, 2 * SECOND + 1);
        rig.say(run(2));
        rig.audio(AudioKind::Run, 2, 2 * SECOND + 1);
        rig.say(run(3));
        rig.audio(AudioKind::Run, 3, 2 * SECOND);
        assert_eq!(
            rig.got(),
            vec![
                begun(1, false),
                piece_done(1, 0),
                refused(ErrorCode::PieceTooLong, 1),
                Server::RunFailed {
                    id: 2,
                    code: ErrorCode::PieceTooLong
                },
                run_done(3),
            ]
        );
        assert_eq!(rig.engines.run_samples(), vec![2 * SECOND, 2 * SECOND]);
    }

    #[test]
    fn a_number_in_use_and_more_operations_than_a_session_may_have_are_refused() {
        let mut rig = Rig::new();
        // Four runs that wait for their audio: as many as a session may
        // have open.
        for id in 1..=4 {
            rig.say(run(id));
        }
        rig.say(run(4));
        rig.say(begin(5, false, true));
        assert_eq!(
            rig.got(),
            vec![
                refused(ErrorCode::DuplicateOperation, 4),
                refused(ErrorCode::TooManyOperations, 5)
            ]
        );
        // One that has ended makes room.
        rig.say(App::Cancel { id: 1 });
        rig.say(begin(5, false, true));
        assert_eq!(rig.got(), vec![begun(5, false)]);
        // So does one that was answered.
        rig.audio(AudioKind::Run, 2, SECOND);
        rig.say(run(6));
        assert_eq!(rig.got(), vec![run_done(2)]);
    }

    #[test]
    fn a_session_without_a_message_ends_as_idle() {
        let mut rig = Rig::new();
        assert_eq!(rig.later(59), Verdict::Open);
        // A sign of life keeps it.
        rig.say(App::Ping { id: 1 });
        assert_eq!(rig.later(59), Verdict::Open);
        // So does an operation's audio, however long the operation runs.
        rig.say(begin(2, false, true));
        for _ in 0..10 {
            assert_eq!(rig.later(59), Verdict::Open);
            rig.audio(AudioKind::Stream, 2, SECOND);
        }
        rig.say(App::Cancel { id: 2 });
        assert_eq!(rig.got(), vec![Server::Pong { id: 1 }, begun(2, false)]);
        assert_eq!(rig.later(59), Verdict::Open);
        assert_eq!(rig.later(1), Verdict::Close);
        assert_eq!(
            rig.got(),
            vec![Server::Error {
                code: ErrorCode::Idle,
                id: None
            }]
        );
        // What has ended stays ended, and says nothing more.
        assert_eq!(rig.later(1), Verdict::Close);
        rig.say(App::Ping { id: 2 });
        assert_eq!(rig.got(), nothing());
    }

    #[test]
    fn a_session_that_went_silent_with_a_stream_open_ends_and_frees_its_place() {
        // A connection that died without closing (a network that dropped):
        // its stream is open, and nothing comes any more.
        let engines = TestEngines::with_places(1);
        let mut rig = Rig::on(engines.clone(), limits(), "silent");
        rig.got();
        rig.say(begin(1, true, true));
        rig.audio(AudioKind::Stream, 1, SECOND);
        assert_eq!(rig.got(), vec![begun(1, true)]);
        assert_eq!(rig.later(59), Verdict::Open);
        assert_eq!(rig.later(1), Verdict::Close);
        assert_eq!(
            rig.got(),
            vec![Server::Error {
                code: ErrorCode::Idle,
                id: None
            }]
        );
        assert_eq!(engines.streams_ended(), 1);
        // Its place is free for another session.
        let mut next = Rig::on(engines.clone(), limits(), "next");
        next.got();
        next.say(begin(1, true, false));
        assert_eq!(next.got(), vec![begun(1, true)]);
    }

    #[test]
    fn a_session_that_went_silent_with_a_run_open_ends_too() {
        let mut rig = Rig::new();
        // A run that waits for its audio, which never comes.
        rig.say(run(1));
        assert_eq!(rig.later(59), Verdict::Open);
        assert_eq!(rig.later(1), Verdict::Close);
        assert_eq!(
            rig.got(),
            vec![Server::Error {
                code: ErrorCode::Idle,
                id: None
            }]
        );
    }

    #[test]
    fn when_the_connection_ends_nothing_of_the_session_is_left_open() {
        let engines = TestEngines::with_places(1);
        let mut rig = Rig::on(engines.clone(), limits(), "gone");
        rig.got();
        engines.hold_results();
        rig.say(begin(1, true, true));
        rig.audio(AudioKind::Stream, 1, 2 * SECOND);
        rig.say(cut(1, 0, SECOND));
        rig.say(run(2));
        rig.audio(AudioKind::Run, 2, SECOND);
        assert_eq!(rig.got(), vec![begun(1, true)]);

        rig.session.close();
        assert_eq!(engines.streams_begun(), 1);
        assert_eq!(engines.streams_ended(), 1);
        // Its place is free for another session.
        let mut next = Rig::on(engines.clone(), limits(), "next");
        next.got();
        next.say(begin(1, true, false));
        assert_eq!(next.got(), vec![begun(1, true)]);
        // What was under way is finished and goes nowhere, and a session
        // that has ended takes nothing more.
        assert_eq!(engines.release_results(), 2);
        rig.say(App::Ping { id: 3 });
        rig.audio(AudioKind::Stream, 1, SECOND);
        assert_eq!(rig.got(), nothing());
        assert_eq!(rig.later(1), Verdict::Close);
    }

    #[test]
    fn a_session_that_is_dropped_ends_its_streams_too() {
        let mut rig = Rig::new();
        rig.say(begin(1, true, false));
        let Rig {
            session, engines, ..
        } = rig;
        assert_eq!(engines.streams_ended(), 0);
        drop(session);
        assert_eq!(engines.streams_ended(), 1);
    }

    #[test]
    fn what_is_no_message_is_answered_with_its_code_and_the_session_goes_on() {
        let mut rig = Rig::new();
        let now = rig.now;
        let bad = |code| Server::Error { code, id: None };
        rig.session.on_text("not json", now);
        rig.session
            .on_text(r#"{"type":"post_process","id":1,"job":{}}"#, now);
        // Less than a head, and a kind of audio nobody knows.
        rig.session.on_binary(&[1, 2, 3], now);
        rig.session.on_binary(&[9, 1, 0, 0, 0, 0, 0], now);
        rig.say(begin(1, true, false));
        // Half a sample.
        rig.session.on_binary(&[1, 1, 0, 0, 0, 7], now);
        rig.say(App::Ping { id: 3 });
        assert_eq!(
            rig.got(),
            vec![
                bad(ErrorCode::BadMessage),
                bad(ErrorCode::UnknownMessage),
                bad(ErrorCode::BadAudio),
                bad(ErrorCode::BadAudio),
                begun(1, true),
                refused(ErrorCode::BadAudio, 1),
                Server::Pong { id: 3 },
            ]
        );
    }

    #[test]
    fn audio_for_no_open_operation_is_dropped_in_silence() {
        let mut rig = Rig::new();
        rig.audio(AudioKind::Stream, 9, SECOND);
        rig.audio(AudioKind::Run, 9, SECOND);
        // A stream's audio for a run, and a run's for a stream.
        rig.say(run(1));
        rig.audio(AudioKind::Stream, 1, SECOND);
        rig.say(begin(2, true, true));
        rig.audio(AudioKind::Run, 2, SECOND);
        assert_eq!(rig.got(), vec![begun(2, true)]);
        assert!(rig.engines.runs.runs().is_empty());
        assert_eq!(rig.engines.places[0].samples(), 0);
    }

    #[test]
    fn a_cut_or_an_end_for_no_open_stream_is_an_error_with_its_code() {
        let mut rig = Rig::new();
        rig.say(cut(9, 0, SECOND));
        rig.say(end(9));
        // A run is no stream.
        rig.say(run(1));
        rig.say(cut(1, 0, SECOND));
        // A stream that has ended takes no cut and no second end.
        rig.engines.hold_results();
        rig.say(begin(2, false, true));
        rig.audio(AudioKind::Stream, 2, 2 * SECOND);
        rig.say(end(2));
        rig.say(cut(2, 1, SECOND));
        rig.say(end(2));
        assert_eq!(
            rig.got(),
            vec![
                refused(ErrorCode::UnknownOperation, 9),
                refused(ErrorCode::UnknownOperation, 9),
                refused(ErrorCode::UnknownOperation, 1),
                begun(2, false),
                refused(ErrorCode::UnknownOperation, 2),
                refused(ErrorCode::UnknownOperation, 2),
            ]
        );
        assert_eq!(rig.engines.release_results(), 1);
        assert_eq!(
            rig.got(),
            vec![piece_done(2, 0), Server::StreamEnded { id: 2 }]
        );
    }

    pub(crate) static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// Keeps every line of the log, of every test of this crate.
    struct Capture;

    impl log::Log for Capture {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }

        fn log(&self, record: &log::Record) {
            LINES
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(record.args().to_string());
        }

        fn flush(&self) {}
    }

    static CAPTURE: Capture = Capture;

    pub(crate) fn capture_the_log() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            log::set_logger(&CAPTURE).expect("no other logger in this crate's tests");
            log::set_max_level(log::LevelFilter::Trace);
        });
    }

    #[test]
    fn no_line_of_the_log_holds_what_was_said() {
        capture_the_log();
        const SPOKEN: &str = "Zitronenfalter";
        const WRITTEN: &str = "Quittengelee";
        let mut rig = Rig::on(TestEngines::with_places(1), limits(), "logtest");
        rig.engines.runs.answer_run(Ok(RunText {
            text: format!("Das {WRITTEN} steht im Keller."),
            language: Some("de".to_string()),
        }));
        rig.engines.runs.answer_run(Ok(RunText {
            text: format!("Noch ein Glas {WRITTEN}."),
            language: None,
        }));

        rig.say(begin(1, true, true));
        rig.audio(AudioKind::Stream, 1, 2 * SECOND);
        rig.engines.places[0].report(StreamUpdate::Partial(format!(" Der {SPOKEN} fliegt")));
        rig.engines.places[0].report(StreamUpdate::Final(format!(" Der {SPOKEN}")));
        rig.say(cut(1, 0, SECOND));
        rig.say(end(1));
        rig.say(run(2));
        rig.audio(AudioKind::Run, 2, SECOND);
        rig.say(App::Cancel { id: 3 });
        // A message nobody knows may hold anything.
        let now = rig.now;
        rig.session
            .on_text(&format!(r#"{{"type":"dictate","text":"{SPOKEN}"}}"#), now);
        rig.session.close();

        // The session did carry the words …
        let sent = format!("{:?}", rig.got());
        assert!(sent.contains(SPOKEN) && sent.contains(WRITTEN), "{sent}");
        // … and wrote about itself …
        let lines = LINES.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let own = lines.iter().filter(|line| line.contains("logtest")).count();
        assert!(own >= 5, "only {own} lines of this session: {lines:?}");
        // … but no line holds them.
        for line in &lines {
            assert!(
                !line.contains(SPOKEN) && !line.contains(WRITTEN),
                "a line of the log holds what was said: {line}"
            );
        }
    }

    /// The terms of a word list.
    fn words() -> Vec<String> {
        vec!["Okonkwo".to_string(), "Brehmer".to_string()]
    }

    /// Everything a run can ask for beside its language.
    fn wishes() -> RunWishes {
        RunWishes {
            vocabulary: words(),
            translate: true,
            retry: true,
        }
    }

    /// What the engine is asked for a German run with [`wishes`].
    fn german_with_wishes() -> RunRequest {
        RunRequest {
            language: Some("de".to_string()),
            vocabulary: words(),
            translate: true,
            retry_failed: true,
        }
    }

    #[test]
    fn a_runs_wishes_reach_the_engine() {
        let mut rig = Rig::new();
        rig.say(App::Run {
            id: 1,
            model: TEXT.to_string(),
            language: Some("de".to_string()),
            wishes: wishes(),
        });
        rig.audio(AudioKind::Run, 1, SECOND);
        assert_eq!(rig.got(), vec![run_done(1)]);
        // A run that asks for nothing is run as it always was.
        rig.say(run(2));
        rig.audio(AudioKind::Run, 2, SECOND);
        assert_eq!(rig.got(), vec![run_done(2)]);
        assert_eq!(
            rig.engines.runs.runs(),
            vec![
                (SECOND, german_with_wishes()),
                (SECOND, RunRequest::default())
            ]
        );
    }

    #[test]
    fn every_piece_of_a_stream_carries_the_streams_wishes() {
        let mut rig = Rig::new();
        rig.say(App::StreamBegin {
            id: 1,
            preview_model: None,
            text_model: Some(TEXT.to_string()),
            language: Some("de".to_string()),
            wishes: wishes(),
        });
        rig.audio(AudioKind::Stream, 1, 3 * SECOND);
        rig.say(cut(1, 0, 2 * SECOND));
        // What is left at the end is a piece like any other.
        rig.say(end(1));
        assert_eq!(
            rig.got(),
            vec![
                begun(1, false),
                piece_done(1, 0),
                piece_done(1, 1),
                Server::StreamEnded { id: 1 }
            ]
        );
        assert_eq!(
            rig.engines.runs.runs(),
            vec![
                (2 * SECOND, german_with_wishes()),
                (SECOND, german_with_wishes())
            ]
        );
    }

    #[test]
    fn a_word_list_beyond_the_limits_loses_its_end_and_the_run_goes_on() {
        // The app fits its list before it sends it; the server fits what
        // any client sends once more, and refuses nothing for it.
        let many: Vec<String> = (0..MAX_VOCABULARY_TERMS + 40)
            .map(|n| format!("t{n}"))
            .collect();
        let mut rig = Rig::new();
        rig.say(App::Run {
            id: 1,
            model: TEXT.to_string(),
            language: None,
            wishes: RunWishes {
                vocabulary: many.clone(),
                ..RunWishes::default()
            },
        });
        rig.audio(AudioKind::Run, 1, SECOND);
        assert_eq!(rig.got(), vec![run_done(1)]);
        let runs = rig.engines.runs.runs();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].1.vocabulary, many[..MAX_VOCABULARY_TERMS]);
    }

    #[test]
    fn no_line_of_the_log_holds_a_term_of_a_word_list() {
        capture_the_log();
        const FIRST: &str = "Zwetschgenroester";
        const LATER: &str = "Marillenknoedel";
        let listed = RunWishes {
            vocabulary: vec![FIRST.to_string(), LATER.to_string()],
            translate: false,
            retry: true,
        };
        let mut rig = Rig::on(TestEngines::with_places(1), limits(), "wordlog");
        // A run the engine fails, with its terms in what the engine says of
        // it; a stream; and a run whose list is beyond the limits.
        rig.engines
            .runs
            .answer_run(Err(RunError::Failed(format!("no prompt of {FIRST}"))));
        rig.say(App::Run {
            id: 1,
            model: TEXT.to_string(),
            language: None,
            wishes: listed.clone(),
        });
        rig.audio(AudioKind::Run, 1, SECOND);
        rig.say(App::StreamBegin {
            id: 2,
            preview_model: None,
            text_model: Some(TEXT.to_string()),
            language: None,
            wishes: listed,
        });
        rig.audio(AudioKind::Stream, 2, SECOND);
        rig.say(end(2));
        let mut long = vec![FIRST.to_string()];
        long.extend((0..MAX_VOCABULARY_TERMS + 5).map(|n| format!("{LATER}{n}")));
        rig.say(App::Run {
            id: 3,
            model: TEXT.to_string(),
            language: None,
            wishes: RunWishes {
                vocabulary: long,
                ..RunWishes::default()
            },
        });
        rig.audio(AudioKind::Run, 3, SECOND);
        rig.session.close();

        // The engines did get the terms …
        let asked = format!("{:?}", rig.engines.runs.runs());
        assert!(asked.contains(FIRST) && asked.contains(LATER), "{asked}");
        // … and the session wrote that a list came, and how long it was …
        let lines = LINES.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let own: Vec<&String> = lines
            .iter()
            .filter(|line| line.contains("wordlog"))
            .collect();
        assert!(
            own.iter().any(|line| line.contains("2 terms")),
            "no line of this session names a list of 2 terms: {own:?}"
        );
        // … but no line holds one of them.
        for line in &lines {
            assert!(
                !line.contains(FIRST) && !line.contains(LATER),
                "a line of the log holds a term of a word list: {line}"
            );
        }
    }
}

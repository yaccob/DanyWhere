//! DanyWhere: the protocol between the app and a DanyWhere server.
//!
//! One WebSocket session carries what the app does during a dictation: a
//! stream (the live preview's words and the pieces of the text), whole
//! recordings, and their cancel. A text message is one JSON object with a
//! `type` ([`ClientMessage`] from the app, [`ServerMessage`] from the
//! server). A binary message is audio: a head of five bytes ([`AudioHead`]:
//! what the audio is for and the number of its operation), then 16-bit
//! samples, 16 kHz mono, little-endian.
//!
//! The types are here so that the app and the server share them; nothing in
//! this module reaches a network. The version is agreed when the connection
//! is made, as the WebSocket's subprotocol ([`SUBPROTOCOLS`]). Within one
//! version messages and fields are only added: a reader skips the fields it
//! doesn't know and answers a message it doesn't know with
//! [`ErrorCode::UnknownMessage`]. An error is a code, never a text: nothing
//! of a dictation's content belongs in one.
//!
//! The app numbers its operations (`id`); a number names one stream, one
//! run or one post-processing while it is under way.
//!
//! A post-processing is a whole step too: the app sends a job of resolved
//! values (`post_process_job`) and the model it is for, and the server
//! answers with the checked text and the request it sent, or with why not.
//! What a job needs of a later build it names under `requires`
//! ([`required_by`], [`unmet`]): a server that doesn't know one of them
//! refuses the job rather than leave something out. The first such value
//! is the way a job's request takes at OpenRouter ([`OPENROUTER_WAY`]),
//! the second the collected context a job carries ([`COLLECTED_CONTEXT`]),
//! the third a job that checks the word lists' names instead of
//! post-processing ([`NAME_CHECK`]), the fourth a job whose text goes in
//! parts ([`TEXT_PARTS`]), the fifth a job with the text worked on last
//! ([`LAST_TEXT`]).

use serde::{Deserialize, Serialize};

use crate::post_process_job::{Job, JobDone, JobFailure, JobModel};
use crate::speech_engine::StreamUpdate;

/// The first version of the protocol, as the WebSocket's subprotocol.
pub const SUBPROTOCOL_V1: &str = "danywhere.v1";

/// Every version this build speaks, the newest first.
pub const SUBPROTOCOLS: [&str; 1] = [SUBPROTOCOL_V1];

/// The version `hello` names for [`SUBPROTOCOL_V1`].
pub const PROTOCOL: u32 = 1;

/// The rate of every audio message: what the recorder hands out.
pub const SAMPLE_RATE: u32 = 16_000;

/// The number of an operation (a stream or a run), given by the app.
pub type OpId = u32;

/// The newest version both sides speak: the first of [`SUBPROTOCOLS`] that
/// `offered` (what the app named in its request) holds; `None` when they
/// share none, and no session is made.
pub fn choose_subprotocol<'a>(offered: impl IntoIterator<Item = &'a str>) -> Option<&'static str> {
    let offered: Vec<&str> = offered.into_iter().map(str::trim).collect();
    SUBPROTOCOLS
        .iter()
        .copied()
        .find(|version| offered.contains(version))
}

/// Reads `text` as a message of one of `types`.
fn parse_message<T: serde::de::DeserializeOwned>(
    text: &str,
    types: &[&str],
) -> Result<T, ErrorCode> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| ErrorCode::BadMessage)?;
    let kind = value
        .get("type")
        .and_then(|kind| kind.as_str())
        .ok_or(ErrorCode::BadMessage)?;
    if !types.contains(&kind) {
        return Err(ErrorCode::UnknownMessage);
    }
    serde_json::from_value(value).map_err(|_| ErrorCode::BadMessage)
}

/// Why something was refused or failed. A reader that meets a code a later
/// build added reads it as [`ErrorCode::Unknown`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// No JSON object with a `type`, or one of a known type without its
    /// fields.
    BadMessage,
    /// A message of a type this build doesn't know.
    UnknownMessage,
    /// A binary message without a whole head, of an unknown kind, with half
    /// a sample, or for an operation that takes no audio now.
    BadAudio,
    /// The number names no operation of this session.
    UnknownOperation,
    /// The number is in use by an operation of this session.
    DuplicateOperation,
    /// The server doesn't offer the model. It never runs another one
    /// instead.
    UnknownModel,
    /// The model shows no words while a recording runs.
    ModelNotLive,
    /// The model writes no text of a whole recording or a piece.
    ModelNotWhole,
    /// A stream that names neither a model for the preview nor one for the
    /// text.
    NoModel,
    /// A cut that ends before the last one or after the audio received.
    BadCut,
    /// The stream ran longer than the server's limit.
    StreamTooLong,
    /// A piece or a recording longer than the server's limit.
    PieceTooLong,
    /// More operations at once than a session may have.
    TooManyOperations,
    /// More sessions at once than the access key may have.
    TooManySessions,
    /// The session sent no message for longer than the server's limit, not
    /// even a sign of life.
    Idle,
    /// The model's engine failed, ended or took too long.
    EngineFailed,
    /// As many post-processings wait for the model as the server lets wait.
    QueueFull,
    /// The job requires something this server doesn't know ([`unmet`]).
    UnmetRequirement,
    /// The server hands this job on to no provider: it forwards none at
    /// all, doesn't know the provider, or the job is for OpenRouter and
    /// doesn't say the way its request takes there
    /// (`Job::says_its_way_to`).
    NotForwarded,
    /// A post-processing's message is larger than the server's limit.
    RequestTooLarge,
    /// The post-processing ran and failed; the answer's `reason` says why.
    PostProcessFailed,
    /// A code this build doesn't know.
    #[serde(other)]
    Unknown,
}

/// What a job may require of a server of this build, by name. Everything
/// a job of the first build carried, every server knows; a value added
/// later gets a name here, and a job that carries it names it under
/// `requires` ([`required_by`]). A reader skips the fields it doesn't know,
/// so this is what keeps an older server from running a job without a
/// value it must not leave out.
pub const REQUIREMENTS: [&str; 5] = [
    OPENROUTER_WAY,
    COLLECTED_CONTEXT,
    NAME_CHECK,
    TEXT_PARTS,
    LAST_TEXT,
];

/// The requirement of a job whose parts hold the text worked on last
/// (`context_collection::PartKind::LastText`, for a spoken instruction
/// alone): a server that knows it puts them into the section `last_text`
/// (`llm_request::names::LAST_TEXT`). A server of a build before can't
/// read such a part; the app sends it the job with them as ordinary text
/// pieces, as before (`PostProcessOffer::knows`).
pub const LAST_TEXT: &str = "last_text";

/// The requirement of a job that carries its text in parts
/// (`JobContext::parts`: what was spoken and each text piece by itself): a
/// server that knows them sends each part by itself and joins the answer's
/// entries. A server that skipped them would post-process the text as one
/// part and could run its parts together; the app sends a server that
/// doesn't know them the job without its parts, with the text joined as
/// before (`PostProcessOffer::knows`).
pub const TEXT_PARTS: &str = "text_parts";

/// The requirement of a job that checks the word lists' names
/// (`Job::name_check`, `word_list_check`): a server that knows it asks its
/// model the check's question and answers with the model's words. A server
/// that skipped it would post-process the transcript instead, and its
/// answer would read as no check.
pub const NAME_CHECK: &str = "name_check";

/// The requirement of a job that carries collected context
/// (`JobContext::pieces`): a server that knows the pieces and puts them
/// into the request. A server that skipped them would post-process the
/// dictation without the text its spoken instruction is about.
pub const COLLECTED_CONTEXT: &str = "collected_context";

/// The requirement of a job that says the way its request takes at
/// OpenRouter (`Job::openrouter_way`): a server that knows the way and
/// builds the request's fields from it. A server that skipped the way
/// would hand a dictation on without the data policy its sign-in asks for.
pub const OPENROUTER_WAY: &str = "openrouter_way";

/// What `job` requires of the server that is to run it, by name: what goes
/// under `requires` in its message. Only what the job carries: a job
/// without any such value requires nothing, and its message is what it
/// was before the value had a name.
pub fn required_by(job: &Job) -> Vec<String> {
    let mut requires = Vec::new();
    if job.openrouter_way.is_some() {
        requires.push(OPENROUTER_WAY.to_string());
    }
    let carries_pieces = job
        .context
        .as_ref()
        .is_some_and(|context| !context.pieces.is_empty());
    if carries_pieces {
        requires.push(COLLECTED_CONTEXT.to_string());
    }
    if job.name_check.is_some() {
        requires.push(NAME_CHECK.to_string());
    }
    let carries_parts = job
        .context
        .as_ref()
        .is_some_and(|context| !context.parts.is_empty());
    if carries_parts {
        requires.push(TEXT_PARTS.to_string());
    }
    let carries_last_text = job.context.as_ref().is_some_and(|context| {
        context
            .parts
            .iter()
            .any(crate::context_collection::TextPart::is_last_text)
    });
    if carries_last_text {
        requires.push(LAST_TEXT.to_string());
    }
    requires
}

/// The first of `requires` this build doesn't meet; `None`: it meets them
/// all, and may run the job.
pub fn unmet(requires: &[String]) -> Option<&str> {
    unmet_among(requires, &REQUIREMENTS)
}

/// [`unmet`] for a build that knows `known`.
fn unmet_among<'a>(requires: &'a [String], known: &[&str]) -> Option<&'a str> {
    requires
        .iter()
        .map(String::as_str)
        .find(|name| !known.contains(name))
}

/// Why a stream gets no live preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// Every place for a live stream is taken.
    LiveBusy,
    /// The preview's model can't run now.
    LiveUnavailable,
    /// A reason this build doesn't know.
    #[serde(other)]
    Unknown,
}

/// What a stream's update is: tentative or confirmed text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateKind {
    /// The whole text after the last confirmed one; it may still change.
    Partial,
    /// Confirmed text, to append.
    Final,
}

/// A model of the server's offer, by its id in the catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferedModel {
    pub id: String,
    /// It shows words while a recording runs (a stream's `preview_model`).
    #[serde(default)]
    pub live: bool,
    /// It writes the text of a whole recording or a piece (a stream's
    /// `text_model`, a run's `model`).
    #[serde(default)]
    pub whole: bool,
}

/// The server's limits, for the app to keep within; 0 where it sets none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    /// The longest stream, in seconds of audio.
    #[serde(default)]
    pub stream_seconds: u32,
    /// The longest piece or whole recording, in seconds of audio.
    #[serde(default)]
    pub piece_seconds: u32,
    /// How long a session may send no message, in seconds: the app sends a
    /// sign of life more often.
    #[serde(default)]
    pub idle_seconds: u32,
    /// How many sessions one access key may have at once.
    #[serde(default)]
    pub sessions_per_key: u32,
}

/// A model of the server's own that post-processes, by its id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferedLlm {
    pub id: String,
}

/// What the server offers for post-processing; empty: nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostProcessOffer {
    /// Its own models ([`JobModel::Own`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<OfferedLlm>,
    /// The providers it hands a job on to with the key that comes along
    /// ([`JobModel::Forwarded`]), by their ids; empty: it forwards none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forwards: Vec<String>,
    /// How many jobs may wait for one model; 0 where it sets no limit.
    #[serde(default)]
    pub queue: u32,
    /// The largest message of a post-processing, in bytes; 0 where it sets
    /// no limit.
    #[serde(default)]
    pub request_bytes: u32,
    /// What of a job it knows by name ([`REQUIREMENTS`]): a job that
    /// requires what it doesn't name here it would refuse only after it got
    /// it. Empty for a server of a build from before it said so, which
    /// knows the requirements of its time but says none of them; the app
    /// asks it nothing it would have to know by name first ([`NAME_CHECK`]:
    /// the word lists' check goes elsewhere).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub knows: Vec<String>,
}

impl PostProcessOffer {
    /// The server post-processes nothing.
    pub fn is_empty(&self) -> bool {
        self.models.is_empty() && self.forwards.is_empty()
    }

    /// The server says it knows `requirement` ([`Self::knows`]).
    pub fn knows(&self, requirement: &str) -> bool {
        self.knows.iter().any(|known| known == requirement)
    }

    /// Every requirement this build knows ([`REQUIREMENTS`]), as a server
    /// of this build says them in its offer.
    pub fn known_requirements() -> Vec<String> {
        REQUIREMENTS.iter().map(|name| name.to_string()).collect()
    }

    /// The server runs a job for `model`.
    pub fn takes(&self, model: &JobModel) -> bool {
        match model {
            JobModel::Own { id } => self.models.iter().any(|offered| &offered.id == id),
            JobModel::Forwarded { provider, .. } => self.forwards.contains(provider),
        }
    }
}

/// What the app sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ClientMessage {
    /// Begins a stream: the recording's audio follows as binary messages of
    /// [`AudioKind::Stream`]. `preview_model` shows its words while it runs
    /// ([`ServerMessage::StreamUpdate`]); `text_model` writes the text of
    /// each piece the app cuts ([`ClientMessage::StreamCut`]). One of the
    /// two may be missing.
    #[serde(rename = "stream.begin")]
    StreamBegin {
        id: OpId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preview_model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text_model: Option<String>,
        /// The language spoken, as the models name it; without one they
        /// find it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language: Option<String>,
    },
    /// A cut: the stream's audio from the last cut (or its beginning) to
    /// sample `end`, counted from the stream's beginning, is piece `piece`
    /// for the `text_model`. The app sends it once the cut is certain, when
    /// audio after `end` is on its way already.
    #[serde(rename = "stream.cut")]
    StreamCut { id: OpId, piece: u32, end: u64 },
    /// The audio has ended: what is left after the last cut is the last
    /// piece (`piece`, or the number after the last cut's), then the stream
    /// ends.
    #[serde(rename = "stream.end")]
    StreamEnd {
        id: OpId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        piece: Option<u32>,
    },
    /// A whole recording or one piece: exactly one binary message of
    /// [`AudioKind::Run`] with the same number follows.
    #[serde(rename = "run")]
    Run {
        id: OpId,
        model: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language: Option<String>,
    },
    /// Post-processes one dictation: `job` with `model`. The server answers
    /// [`ServerMessage::PostProcessQueued`] while it waits for the model,
    /// then [`ServerMessage::PostProcessDone`] or
    /// [`ServerMessage::PostProcessFailed`]. `requires`: what of a later
    /// build the job needs ([`unmet`]).
    #[serde(rename = "post_process")]
    PostProcess {
        id: OpId,
        model: JobModel,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        requires: Vec<String>,
        job: Job,
    },
    /// Lets `model` read ahead what a job will begin with, before its
    /// dictation has ended: `job` as it will come, with no text yet. The
    /// server answers [`ServerMessage::PostProcessWarmed`] or
    /// [`ServerMessage::PostProcessFailed`]; a warm-up never waits for a
    /// model that is busy.
    #[serde(rename = "post_process.warm")]
    PostProcessWarm {
        id: OpId,
        model: JobModel,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        requires: Vec<String>,
        job: Job,
    },
    /// Drops the operation: a stream shows nothing more, and a piece or a
    /// run under way is finished by the server and its text dropped. A
    /// post-processing that waits leaves its queue; one under way is ended
    /// where its model lets it, and its text dropped.
    #[serde(rename = "cancel")]
    Cancel { id: OpId },
    /// A sign of life; the server answers [`ServerMessage::Pong`] at once.
    #[serde(rename = "ping")]
    Ping { id: OpId },
}

/// What the server sends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ServerMessage {
    /// The first message of a session: the server, its offer and its
    /// limits.
    #[serde(rename = "hello")]
    Hello {
        protocol: u32,
        /// The server's name, as its operator set it.
        server: String,
        /// The server's build.
        version: String,
        #[serde(default)]
        models: Vec<OfferedModel>,
        #[serde(default)]
        limits: Limits,
        /// What it post-processes with; a server that does none says
        /// nothing here.
        #[serde(default, skip_serializing_if = "PostProcessOffer::is_empty")]
        post_process: PostProcessOffer,
    },
    /// The stream takes audio; `preview`: its words show.
    #[serde(rename = "stream.begun")]
    StreamBegun {
        id: OpId,
        #[serde(default)]
        preview: bool,
    },
    /// The stream gets no live preview. With a `text_model` it goes on
    /// without one ([`ServerMessage::StreamBegun`] follows).
    #[serde(rename = "stream.refused")]
    StreamRefused { id: OpId, reason: Refusal },
    /// The preview's text changed. `received_s`: the stream's audio the
    /// server had received by then.
    #[serde(rename = "stream.update")]
    StreamUpdate {
        id: OpId,
        kind: UpdateKind,
        text: String,
        #[serde(default)]
        received_s: f64,
    },
    /// The text of a stream's piece.
    #[serde(rename = "piece.done")]
    PieceDone {
        id: OpId,
        piece: u32,
        text: String,
        /// The language the model found, when it reports one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language: Option<String>,
        /// What the recognition took.
        #[serde(default)]
        ms: u64,
        /// The engine that ran it (`sharplight`).
        #[serde(default)]
        engine: String,
    },
    /// A stream's piece got no text.
    #[serde(rename = "piece.failed")]
    PieceFailed {
        id: OpId,
        piece: u32,
        code: ErrorCode,
    },
    /// The stream has ended: every piece is answered.
    #[serde(rename = "stream.ended")]
    StreamEnded { id: OpId },
    /// The text of a run.
    #[serde(rename = "run.done")]
    RunDone {
        id: OpId,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language: Option<String>,
        #[serde(default)]
        ms: u64,
        #[serde(default)]
        engine: String,
    },
    /// A run got no text.
    #[serde(rename = "run.failed")]
    RunFailed { id: OpId, code: ErrorCode },
    /// The post-processing waits for its model: `position` jobs are before
    /// it. Sent when it joins the queue, and again whenever its position
    /// changes; none is sent for a job that runs at once.
    #[serde(rename = "post_process.queued")]
    PostProcessQueued { id: OpId, position: u32 },
    /// The post-processing's text and what produced it.
    #[serde(rename = "post_process.done")]
    PostProcessDone { id: OpId, result: JobDone },
    /// The post-processing gave no text. `code` says whether the server
    /// took the job at all; with [`ErrorCode::PostProcessFailed`] it ran,
    /// and `reason` is why it failed, `status` the provider's status where
    /// the reason is one. `answer`: what the model answered where that
    /// couldn't be used without losing text (`llm_request::read_answer`,
    /// `reply_check`), for the app's History, which keeps it as it keeps
    /// such an answer of a provider asked from the app; the server keeps
    /// nothing of it. A server of an older build sends none, and an app of
    /// an older build skips it.
    #[serde(rename = "post_process.failed")]
    PostProcessFailed {
        id: OpId,
        code: ErrorCode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<JobFailure>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answer: Option<crate::post_process_job::UnusableAnswer>,
    },
    /// The model has read a warm-up's job.
    #[serde(rename = "post_process.warmed")]
    PostProcessWarmed {
        id: OpId,
        #[serde(default)]
        ms: u64,
    },
    /// The answer to [`ClientMessage::Ping`].
    #[serde(rename = "pong")]
    Pong { id: OpId },
    /// Something was refused: the operation `id`, or without one the
    /// message itself or the session.
    #[serde(rename = "error")]
    Error {
        code: ErrorCode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<OpId>,
    },
}

impl ClientMessage {
    /// The `type` of every message the app sends.
    pub const TYPES: [&'static str; 8] = [
        "stream.begin",
        "stream.cut",
        "stream.end",
        "run",
        "post_process",
        "post_process.warm",
        "cancel",
        "ping",
    ];

    /// Reads one text message: [`ErrorCode::UnknownMessage`] for a type this
    /// build doesn't know, [`ErrorCode::BadMessage`] for anything else that
    /// is no message.
    pub fn parse(text: &str) -> Result<Self, ErrorCode> {
        parse_message(text, &Self::TYPES)
    }

    /// The message as one text message.
    pub fn to_json(&self) -> String {
        // Nothing in a message fails to serialize.
        serde_json::to_string(self).unwrap_or_default()
    }
}

impl ServerMessage {
    /// The `type` of every message the server sends.
    pub const TYPES: [&'static str; 15] = [
        "hello",
        "stream.begun",
        "stream.refused",
        "stream.update",
        "piece.done",
        "piece.failed",
        "stream.ended",
        "run.done",
        "run.failed",
        "post_process.queued",
        "post_process.done",
        "post_process.failed",
        "post_process.warmed",
        "pong",
        "error",
    ];

    /// Reads one text message, as [`ClientMessage::parse`] does.
    pub fn parse(text: &str) -> Result<Self, ErrorCode> {
        parse_message(text, &Self::TYPES)
    }

    /// The message as one text message.
    pub fn to_json(&self) -> String {
        // Nothing in a message fails to serialize.
        serde_json::to_string(self).unwrap_or_default()
    }

    /// `update` of the stream `id`, as the engine's port reports it, with
    /// the audio received by then.
    pub fn update(id: OpId, update: &StreamUpdate, received_s: f64) -> Self {
        let (kind, text) = match update {
            StreamUpdate::Final(text) => (UpdateKind::Final, text),
            StreamUpdate::Partial(text) => (UpdateKind::Partial, text),
        };
        Self::StreamUpdate {
            id,
            kind,
            text: text.clone(),
            received_s,
        }
    }
}

/// A stream's update as the engine's port names it.
pub fn port_update(kind: UpdateKind, text: String) -> StreamUpdate {
    match kind {
        UpdateKind::Final => StreamUpdate::Final(text),
        UpdateKind::Partial => StreamUpdate::Partial(text),
    }
}

/// The header of an answer that opens no session: why not ([`Refused`]).
pub const REFUSED_HEADER: &str = "x-danywhere-refused";

/// Why a request opened no session. The answer's status says so to any
/// client, its header [`REFUSED_HEADER`] to the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The request names no version of the protocol this server speaks.
    NoCommonVersion,
    /// The request carries no access key of the server's.
    Unauthorized,
    /// The access key has as many sessions open as it may have.
    TooManySessions,
}

impl Refused {
    /// Every reason.
    pub const ALL: [Self; 3] = [
        Self::NoCommonVersion,
        Self::Unauthorized,
        Self::TooManySessions,
    ];

    /// The reason as [`REFUSED_HEADER`] names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoCommonVersion => "no_common_version",
            Self::Unauthorized => "unauthorized",
            Self::TooManySessions => "too_many_sessions",
        }
    }

    /// The HTTP status of the answer.
    pub fn status(self) -> u16 {
        match self {
            Self::NoCommonVersion => 400,
            Self::Unauthorized => 401,
            Self::TooManySessions => 429,
        }
    }

    /// The reason [`REFUSED_HEADER`] names with `value`; `None` for one
    /// this build doesn't know.
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|refused| refused.as_str() == value.trim())
    }
}

/// What a binary message's audio is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioKind {
    /// The next audio of a stream.
    Stream,
    /// The whole audio of a run.
    Run,
}

/// The head of a binary message: one byte for its kind, the operation's
/// number as four bytes, little-endian. The samples follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioHead {
    pub kind: AudioKind,
    pub id: OpId,
}

/// The length of [`AudioHead`] in a binary message.
pub const AUDIO_HEAD_BYTES: usize = 5;

impl AudioHead {
    /// The head's bytes.
    pub fn encode(self) -> [u8; AUDIO_HEAD_BYTES] {
        let kind = match self.kind {
            AudioKind::Stream => KIND_STREAM,
            AudioKind::Run => KIND_RUN,
        };
        let id = self.id.to_le_bytes();
        [kind, id[0], id[1], id[2], id[3]]
    }

    /// The head of the binary message `message` and the bytes after it;
    /// [`ErrorCode::BadAudio`] without a whole head or for a kind this
    /// build doesn't know.
    pub fn parse(message: &[u8]) -> Result<(Self, &[u8]), ErrorCode> {
        let Some((head, samples)) = message.split_at_checked(AUDIO_HEAD_BYTES) else {
            return Err(ErrorCode::BadAudio);
        };
        let kind = match head[0] {
            KIND_STREAM => AudioKind::Stream,
            KIND_RUN => AudioKind::Run,
            _ => return Err(ErrorCode::BadAudio),
        };
        let id = OpId::from_le_bytes([head[1], head[2], head[3], head[4]]);
        Ok((Self { kind, id }, samples))
    }
}

/// The head's first byte for [`AudioKind::Stream`].
const KIND_STREAM: u8 = 1;
/// The head's first byte for [`AudioKind::Run`].
const KIND_RUN: u8 = 2;

/// One binary message: `head`, then `pcm` as 16-bit samples.
pub fn audio_message(head: AudioHead, pcm: &[f32]) -> Vec<u8> {
    let mut message = Vec::with_capacity(AUDIO_HEAD_BYTES + pcm.len() * 2);
    message.extend_from_slice(&head.encode());
    message.extend(pcm16_from_samples(pcm));
    message
}

/// 16-bit samples (little-endian) as the floats the engines' ports take:
/// each value divided by 32768, which loses nothing.
/// [`ErrorCode::BadAudio`] for half a sample.
pub fn samples_from_pcm16(bytes: &[u8]) -> Result<Vec<f32>, ErrorCode> {
    if !bytes.len().is_multiple_of(2) {
        return Err(ErrorCode::BadAudio);
    }
    Ok(bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| f32::from(i16::from_le_bytes(*pair)) / FULL_SCALE)
        .collect())
}

/// What a 16-bit sample is divided by to become a float.
const FULL_SCALE: f32 = 32_768.0;

/// Floats as 16-bit samples (little-endian): each value times 32768,
/// rounded, and clipped at full scale. What came from 16-bit samples goes
/// back to the same ones.
pub fn pcm16_from_samples(pcm: &[f32]) -> Vec<u8> {
    pcm.iter()
        .flat_map(|sample| {
            // The cast clips at full scale, and what is no number is silence.
            let value = (sample * FULL_SCALE).round() as i16;
            value.to_le_bytes()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client_samples() -> Vec<ClientMessage> {
        vec![
            ClientMessage::StreamBegin {
                id: 1,
                preview_model: Some("nemotron-3.5-asr-streaming-0.6b".to_string()),
                text_model: Some("parakeet-ultra".to_string()),
                language: Some("de".to_string()),
            },
            ClientMessage::StreamBegin {
                id: 2,
                preview_model: None,
                text_model: Some("parakeet-ultra".to_string()),
                language: None,
            },
            ClientMessage::StreamCut {
                id: 1,
                piece: 0,
                end: 480_000,
            },
            ClientMessage::StreamEnd {
                id: 1,
                piece: Some(1),
            },
            ClientMessage::StreamEnd { id: 2, piece: None },
            ClientMessage::Run {
                id: 3,
                model: "parakeet-ultra".to_string(),
                language: Some("en".to_string()),
            },
            ClientMessage::Run {
                id: 4,
                model: "parakeet-ultra".to_string(),
                language: None,
            },
            ClientMessage::PostProcess {
                id: 5,
                model: own_model(),
                requires: Vec::new(),
                job: job(),
            },
            ClientMessage::PostProcess {
                id: 6,
                model: forwarded_model(),
                requires: vec!["selection_ranges".to_string()],
                job: Job {
                    text: "nur der Text".to_string(),
                    ..Job::default()
                },
            },
            ClientMessage::PostProcessWarm {
                id: 7,
                model: own_model(),
                requires: Vec::new(),
                job: Job {
                    text: String::new(),
                    ..job()
                },
            },
            ClientMessage::Cancel { id: 1 },
            ClientMessage::Ping { id: 77 },
        ]
    }

    fn own_model() -> JobModel {
        JobModel::Own {
            id: "gemma-4-12b".to_string(),
        }
    }

    fn forwarded_model() -> JobModel {
        JobModel::Forwarded {
            provider: "anthropic".to_string(),
            model: "claude-haiku-5-5".to_string(),
            api_key: crate::settings::Secret::new("sk-ant-secret"),
        }
    }

    fn job() -> Job {
        Job {
            text: "heute ist ein schöner tag".to_string(),
            instruction: Some("mach daraus eine Liste".to_string()),
            prompts: vec![crate::post_process_job::JobPrompt {
                name: "Clean Up".to_string(),
                text: "Correct the punctuation.".to_string(),
            }],
            known_terms: vec!["DanyWhere".to_string()],
            time_limit_ms: 60_000,
            ..Job::default()
        }
    }

    fn done() -> JobDone {
        JobDone {
            text: "Heute ist ein schöner Tag.".to_string(),
            request: crate::post_process_job::JobRequest {
                system: Some("Correct the punctuation.".to_string()),
                user: "<transcript>heute ist ein schöner tag</transcript>".to_string(),
            },
            prompt: "Correct the punctuation.".to_string(),
            effort_refused: false,
            waited_ms: 1200,
            ms: 3400,
        }
    }

    fn offer() -> PostProcessOffer {
        PostProcessOffer {
            models: vec![OfferedLlm {
                id: "gemma-4-12b".to_string(),
            }],
            forwards: vec!["anthropic".to_string(), "openai".to_string()],
            queue: 8,
            request_bytes: 262_144,
            knows: Vec::new(),
        }
    }

    fn server_samples() -> Vec<ServerMessage> {
        vec![
            ServerMessage::Hello {
                protocol: PROTOCOL,
                server: "wohnzimmer".to_string(),
                version: "0.9.4".to_string(),
                models: vec![
                    OfferedModel {
                        id: "nemotron-3.5-asr-streaming-0.6b".to_string(),
                        live: true,
                        whole: false,
                    },
                    OfferedModel {
                        id: "parakeet-ultra".to_string(),
                        live: false,
                        whole: true,
                    },
                ],
                limits: Limits {
                    stream_seconds: 600,
                    piece_seconds: 60,
                    idle_seconds: 60,
                    sessions_per_key: 2,
                },
                post_process: PostProcessOffer::default(),
            },
            ServerMessage::Hello {
                protocol: PROTOCOL,
                server: "trooper-frankfurt".to_string(),
                version: "0.9.6".to_string(),
                models: Vec::new(),
                limits: Limits::default(),
                post_process: offer(),
            },
            ServerMessage::StreamBegun {
                id: 1,
                preview: true,
            },
            ServerMessage::StreamRefused {
                id: 1,
                reason: Refusal::LiveBusy,
            },
            ServerMessage::StreamUpdate {
                id: 1,
                kind: UpdateKind::Partial,
                text: " Heute ist".to_string(),
                received_s: 1.25,
            },
            ServerMessage::StreamUpdate {
                id: 1,
                kind: UpdateKind::Final,
                text: " Heute".to_string(),
                received_s: 0.5,
            },
            ServerMessage::PieceDone {
                id: 1,
                piece: 0,
                text: "Heute ist ein schöner Tag.".to_string(),
                language: Some("de".to_string()),
                ms: 110,
                engine: "sharplight".to_string(),
            },
            ServerMessage::PieceDone {
                id: 1,
                piece: 1,
                text: String::new(),
                language: None,
                ms: 0,
                engine: "sharplight".to_string(),
            },
            ServerMessage::PieceFailed {
                id: 1,
                piece: 2,
                code: ErrorCode::EngineFailed,
            },
            ServerMessage::StreamEnded { id: 1 },
            ServerMessage::RunDone {
                id: 3,
                text: "A whole recording.".to_string(),
                language: None,
                ms: 503,
                engine: "sharplight".to_string(),
            },
            ServerMessage::RunFailed {
                id: 3,
                code: ErrorCode::PieceTooLong,
            },
            ServerMessage::PostProcessQueued { id: 5, position: 2 },
            ServerMessage::PostProcessDone {
                id: 5,
                result: done(),
            },
            ServerMessage::PostProcessFailed {
                id: 6,
                code: ErrorCode::NotForwarded,
                reason: None,
                status: None,
                answer: None,
            },
            ServerMessage::PostProcessFailed {
                id: 5,
                code: ErrorCode::PostProcessFailed,
                reason: Some(JobFailure::Status),
                status: Some(503),
                answer: None,
            },
            ServerMessage::PostProcessWarmed { id: 7, ms: 800 },
            ServerMessage::Pong { id: 77 },
            ServerMessage::Error {
                code: ErrorCode::UnknownModel,
                id: Some(5),
            },
            ServerMessage::Error {
                code: ErrorCode::Idle,
                id: None,
            },
        ]
    }

    fn type_of(json: &str) -> String {
        let value: serde_json::Value = serde_json::from_str(json).expect("a JSON object");
        value["type"].as_str().expect("its type").to_string()
    }

    #[test]
    fn every_message_of_the_app_survives_the_wire() {
        for message in client_samples() {
            let json = message.to_json();
            assert_eq!(ClientMessage::parse(&json), Ok(message), "{json}");
        }
    }

    #[test]
    fn every_message_of_the_server_survives_the_wire() {
        for message in server_samples() {
            let json = message.to_json();
            assert_eq!(ServerMessage::parse(&json), Ok(message), "{json}");
        }
    }

    #[test]
    fn the_lists_of_types_name_every_message_once() {
        let mut client: Vec<String> = client_samples()
            .iter()
            .map(|message| type_of(&message.to_json()))
            .collect();
        client.dedup();
        assert_eq!(client, ClientMessage::TYPES);
        let mut server: Vec<String> = server_samples()
            .iter()
            .map(|message| type_of(&message.to_json()))
            .collect();
        server.dedup();
        assert_eq!(server, ServerMessage::TYPES);
    }

    #[test]
    fn the_messages_are_named_as_the_design_names_them() {
        let cut = ClientMessage::StreamCut {
            id: 7,
            piece: 2,
            end: 96_000,
        };
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&cut.to_json()).ok(),
            Some(serde_json::json!({"type": "stream.cut", "id": 7, "piece": 2, "end": 96_000}))
        );
        let done = ServerMessage::PieceDone {
            id: 7,
            piece: 2,
            text: "Hallo.".to_string(),
            language: None,
            ms: 54,
            engine: "sharplight".to_string(),
        };
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&done.to_json()).ok(),
            Some(serde_json::json!({
                "type": "piece.done", "id": 7, "piece": 2, "text": "Hallo.", "ms": 54,
                "engine": "sharplight"
            }))
        );
    }

    #[test]
    fn a_field_that_has_no_value_is_left_out() {
        let json = ClientMessage::StreamBegin {
            id: 1,
            preview_model: None,
            text_model: Some("parakeet-ultra".to_string()),
            language: None,
        }
        .to_json();
        assert!(json.contains("text_model"), "{json}");
        assert!(!json.contains("preview_model"), "{json}");
        assert!(!json.contains("language"), "{json}");
        let json = ServerMessage::Error {
            code: ErrorCode::Idle,
            id: None,
        }
        .to_json();
        assert!(!json.contains("\"id\""), "{json}");
    }

    #[test]
    fn fields_a_reader_does_not_know_are_skipped() {
        assert_eq!(
            ClientMessage::parse(
                r#"{"type":"stream.cut","id":1,"piece":2,"end":3,"later":{"a":[1,2]}}"#
            ),
            Ok(ClientMessage::StreamCut {
                id: 1,
                piece: 2,
                end: 3
            })
        );
        assert_eq!(
            ServerMessage::parse(
                r#"{"type":"hello","protocol":1,"server":"s","version":"v","later":true,
                    "models":[{"id":"m","live":true,"speed":9}],
                    "limits":{"stream_seconds":600,"queue":8}}"#
            ),
            Ok(ServerMessage::Hello {
                protocol: 1,
                server: "s".to_string(),
                version: "v".to_string(),
                models: vec![OfferedModel {
                    id: "m".to_string(),
                    live: true,
                    whole: false,
                }],
                limits: Limits {
                    stream_seconds: 600,
                    ..Limits::default()
                },
                post_process: PostProcessOffer::default(),
            })
        );
    }

    #[test]
    fn a_message_of_an_unknown_type_is_an_error_with_its_code() {
        assert_eq!(
            ClientMessage::parse(r#"{"type":"translate","id":1,"job":{}}"#),
            Err(ErrorCode::UnknownMessage)
        );
        assert_eq!(
            ServerMessage::parse(r#"{"type":"translate.queued","id":1,"position":2}"#),
            Err(ErrorCode::UnknownMessage)
        );
        // The other side's messages are unknown ones too.
        assert_eq!(
            ClientMessage::parse(r#"{"type":"pong","id":1}"#),
            Err(ErrorCode::UnknownMessage)
        );
    }

    #[test]
    fn what_is_no_message_is_a_bad_message() {
        for text in [
            "",
            "not json",
            "[1,2]",
            "42",
            r#"{"id":1}"#,
            r#"{"type":7,"id":1}"#,
            // A known type without its fields, or with a value of another
            // kind.
            r#"{"type":"stream.cut","id":1}"#,
            r#"{"type":"run","id":"three","model":"parakeet-ultra"}"#,
            r#"{"type":"cancel","id":-1}"#,
        ] {
            assert_eq!(
                ClientMessage::parse(text),
                Err(ErrorCode::BadMessage),
                "{text}"
            );
        }
        assert_eq!(
            ServerMessage::parse(r#"{"type":"piece.done","id":1}"#),
            Err(ErrorCode::BadMessage)
        );
    }

    #[test]
    fn a_code_or_a_reason_a_reader_does_not_know_reads_as_unknown() {
        assert_eq!(
            ServerMessage::parse(r#"{"type":"error","code":"from_a_later_build"}"#),
            Ok(ServerMessage::Error {
                code: ErrorCode::Unknown,
                id: None
            })
        );
        assert_eq!(
            ServerMessage::parse(r#"{"type":"stream.refused","id":1,"reason":"maintenance"}"#),
            Ok(ServerMessage::StreamRefused {
                id: 1,
                reason: Refusal::Unknown
            })
        );
    }

    #[test]
    fn the_codes_are_named_in_snake_case() {
        let named = |code: ErrorCode| serde_json::to_value(code).unwrap();
        assert_eq!(named(ErrorCode::BadMessage), "bad_message");
        assert_eq!(named(ErrorCode::UnknownMessage), "unknown_message");
        assert_eq!(named(ErrorCode::BadAudio), "bad_audio");
        assert_eq!(named(ErrorCode::UnknownOperation), "unknown_operation");
        assert_eq!(named(ErrorCode::DuplicateOperation), "duplicate_operation");
        assert_eq!(named(ErrorCode::UnknownModel), "unknown_model");
        assert_eq!(named(ErrorCode::ModelNotLive), "model_not_live");
        assert_eq!(named(ErrorCode::ModelNotWhole), "model_not_whole");
        assert_eq!(named(ErrorCode::NoModel), "no_model");
        assert_eq!(named(ErrorCode::BadCut), "bad_cut");
        assert_eq!(named(ErrorCode::StreamTooLong), "stream_too_long");
        assert_eq!(named(ErrorCode::PieceTooLong), "piece_too_long");
        assert_eq!(named(ErrorCode::TooManyOperations), "too_many_operations");
        assert_eq!(named(ErrorCode::TooManySessions), "too_many_sessions");
        assert_eq!(named(ErrorCode::Idle), "idle");
        assert_eq!(named(ErrorCode::EngineFailed), "engine_failed");
        assert_eq!(named(ErrorCode::QueueFull), "queue_full");
        assert_eq!(named(ErrorCode::UnmetRequirement), "unmet_requirement");
        assert_eq!(named(ErrorCode::NotForwarded), "not_forwarded");
        assert_eq!(named(ErrorCode::RequestTooLarge), "request_too_large");
        assert_eq!(named(ErrorCode::PostProcessFailed), "post_process_failed");
        assert_eq!(
            serde_json::to_value(Refusal::LiveBusy).unwrap(),
            "live_busy"
        );
        assert_eq!(
            serde_json::to_value(Refusal::LiveUnavailable).unwrap(),
            "live_unavailable"
        );
    }

    #[test]
    fn a_post_processing_is_named_as_the_design_names_it() {
        let as_value = |json: String| serde_json::from_str::<serde_json::Value>(&json).ok();
        let asked = ClientMessage::PostProcess {
            id: 5,
            model: own_model(),
            requires: Vec::new(),
            job: Job {
                text: "nur der Text".to_string(),
                ..Job::default()
            },
        };
        assert_eq!(
            as_value(asked.to_json()),
            Some(serde_json::json!({
                "type": "post_process", "id": 5,
                "model": {"kind": "own", "id": "gemma-4-12b"},
                "job": {"text": "nur der Text"}
            }))
        );
        let warm = ClientMessage::PostProcessWarm {
            id: 7,
            model: own_model(),
            requires: vec!["selection_ranges".to_string()],
            job: Job::default(),
        };
        assert_eq!(
            as_value(warm.to_json()),
            Some(serde_json::json!({
                "type": "post_process.warm", "id": 7,
                "model": {"kind": "own", "id": "gemma-4-12b"},
                "requires": ["selection_ranges"],
                "job": {"text": ""}
            }))
        );
        assert_eq!(
            as_value(ServerMessage::PostProcessQueued { id: 5, position: 2 }.to_json()),
            Some(serde_json::json!({"type": "post_process.queued", "id": 5, "position": 2}))
        );
        let answered = ServerMessage::PostProcessDone {
            id: 5,
            result: JobDone {
                text: "Nur der Text.".to_string(),
                request: crate::post_process_job::JobRequest {
                    system: None,
                    user: "eine Nachricht".to_string(),
                },
                prompt: "Correct the punctuation.".to_string(),
                ..JobDone::default()
            },
        };
        assert_eq!(
            as_value(answered.to_json()),
            Some(serde_json::json!({
                "type": "post_process.done", "id": 5,
                "result": {
                    "text": "Nur der Text.",
                    "request": {"user": "eine Nachricht"},
                    "prompt": "Correct the punctuation."
                }
            }))
        );
        let refused = ServerMessage::PostProcessFailed {
            id: 6,
            code: ErrorCode::QueueFull,
            reason: None,
            status: None,
            answer: None,
        };
        assert_eq!(
            as_value(refused.to_json()),
            Some(serde_json::json!({"type": "post_process.failed", "id": 6, "code": "queue_full"}))
        );
        let failed = ServerMessage::PostProcessFailed {
            id: 5,
            code: ErrorCode::PostProcessFailed,
            reason: Some(JobFailure::Status),
            status: Some(503),
            answer: None,
        };
        assert_eq!(
            as_value(failed.to_json()),
            Some(serde_json::json!({
                "type": "post_process.failed", "id": 5, "code": "post_process_failed",
                "reason": "status", "status": 503
            }))
        );
    }

    #[test]
    fn a_failure_carries_the_answer_that_could_not_be_used_and_no_log_holds_it() {
        const CAME: &str = r#"{"parts":["Sehr geehrte Frau Berger"]}"#;
        let as_value = |json: String| serde_json::from_str::<serde_json::Value>(&json).ok();
        let failed = ServerMessage::PostProcessFailed {
            id: 5,
            code: ErrorCode::PostProcessFailed,
            reason: Some(JobFailure::ImplausibleReply),
            status: None,
            answer: Some(crate::post_process_job::UnusableAnswer::new(CAME)),
        };
        assert_eq!(
            as_value(failed.to_json()),
            Some(serde_json::json!({
                "type": "post_process.failed", "id": 5, "code": "post_process_failed",
                "reason": "implausible_reply", "answer": CAME
            }))
        );
        assert_eq!(ServerMessage::parse(&failed.to_json()), Ok(failed.clone()));
        // A log line that names the message names the answer's length only.
        assert!(!format!("{failed:?}").contains("Berger"), "{failed:?}");
        // A server of an older build sends none.
        assert_eq!(
            ServerMessage::parse(
                r#"{"type":"post_process.failed","id":5,"code":"post_process_failed","reason":"empty_reply"}"#
            ),
            Ok(ServerMessage::PostProcessFailed {
                id: 5,
                code: ErrorCode::PostProcessFailed,
                reason: Some(JobFailure::EmptyReply),
                status: None,
                answer: None,
            })
        );
    }

    #[test]
    fn a_post_processing_without_its_model_or_its_job_is_a_bad_message() {
        for text in [
            r#"{"type":"post_process","id":1,"job":{"text":"t"}}"#,
            r#"{"type":"post_process","id":1,"model":{"kind":"own","id":"m"}}"#,
            r#"{"type":"post_process","id":1,"model":{"kind":"own","id":"m"},"job":{}}"#,
            // A kind of model a later build added.
            r#"{"type":"post_process","id":1,"model":{"kind":"pooled","id":"m"},"job":{"text":"t"}}"#,
            r#"{"type":"post_process.warm","id":1,"model":"m","job":{"text":""}}"#,
        ] {
            assert_eq!(
                ClientMessage::parse(text),
                Err(ErrorCode::BadMessage),
                "{text}"
            );
        }
    }

    /// A server says what of a job it knows by name, so that the app asks
    /// it nothing it would refuse after it got the text; an older one says
    /// nothing and knows nothing for the app.
    #[test]
    fn an_offer_says_what_its_server_knows_and_an_older_one_knows_nothing() {
        let current = PostProcessOffer {
            knows: PostProcessOffer::known_requirements(),
            ..offer()
        };
        let value = serde_json::to_value(&current).expect("JSON");
        assert_eq!(
            value["knows"],
            serde_json::json!([
                "openrouter_way",
                "collected_context",
                "name_check",
                "text_parts",
                "last_text"
            ])
        );
        let read: PostProcessOffer = serde_json::from_value(value).expect("read back");
        assert_eq!(read, current);
        assert!(read.knows(NAME_CHECK));
        // A hello of 0.9.6: no field, nothing known; and an offer that knows
        // nothing writes no field.
        let older: PostProcessOffer = serde_json::from_value(serde_json::json!({
            "models": [{"id": "gemma-4-12b"}],
            "forwards": ["openai"],
        }))
        .expect("read");
        assert!(!older.knows(NAME_CHECK));
        assert!(serde_json::to_value(offer())
            .expect("JSON")
            .get("knows")
            .is_none());
    }

    #[test]
    fn a_server_that_post_processes_nothing_says_nothing_of_it() {
        let hello = ServerMessage::Hello {
            protocol: PROTOCOL,
            server: "wohnzimmer".to_string(),
            version: "0.9.5".to_string(),
            models: Vec::new(),
            limits: Limits::default(),
            post_process: PostProcessOffer::default(),
        };
        let json = hello.to_json();
        assert!(!json.contains("post_process"), "{json}");
        // And an older server's hello reads as one that post-processes
        // nothing.
        assert_eq!(
            ServerMessage::parse(
                r#"{"type":"hello","protocol":1,"server":"wohnzimmer","version":"0.9.5"}"#
            ),
            Ok(hello)
        );
        let with_offer = ServerMessage::Hello {
            protocol: PROTOCOL,
            server: "trooper-frankfurt".to_string(),
            version: "0.9.6".to_string(),
            models: Vec::new(),
            limits: Limits::default(),
            post_process: offer(),
        };
        let value: serde_json::Value =
            serde_json::from_str(&with_offer.to_json()).expect("a JSON object");
        assert_eq!(
            value["post_process"],
            serde_json::json!({
                "models": [{"id": "gemma-4-12b"}],
                "forwards": ["anthropic", "openai"],
                "queue": 8,
                "request_bytes": 262_144
            })
        );
    }

    #[test]
    fn the_offer_says_which_models_a_job_may_name() {
        let offer = offer();
        assert!(!offer.is_empty());
        assert!(offer.takes(&own_model()));
        assert!(offer.takes(&forwarded_model()));
        assert!(!offer.takes(&JobModel::Own {
            id: "gemma-4-e4b".to_string()
        }));
        // A provider's id is no model of the server's own, nor the other
        // way round.
        assert!(!offer.takes(&JobModel::Own {
            id: "anthropic".to_string()
        }));
        assert!(!offer.takes(&JobModel::Forwarded {
            provider: "gemma-4-12b".to_string(),
            model: "x".to_string(),
            api_key: crate::settings::Secret::new("k"),
        }));
        assert!(!offer.takes(&JobModel::Forwarded {
            provider: "custom".to_string(),
            model: "x".to_string(),
            api_key: crate::settings::Secret::new("k"),
        }));
        let nothing = PostProcessOffer::default();
        assert!(nothing.is_empty());
        assert!(!nothing.takes(&own_model()));
        assert!(!nothing.takes(&forwarded_model()));
        // Limits alone are no offer.
        assert!(PostProcessOffer {
            queue: 8,
            request_bytes: 1,
            ..PostProcessOffer::default()
        }
        .is_empty());
    }

    #[test]
    fn a_job_that_requires_what_a_build_does_not_know_is_unmet() {
        let requires =
            |names: &[&str]| -> Vec<String> { names.iter().map(|name| name.to_string()).collect() };
        // A job that names no requirement may run; one that names what this
        // build doesn't know may not.
        assert_eq!(unmet(&[]), None);
        assert_eq!(
            unmet(&requires(&["selection_ranges"])),
            Some("selection_ranges")
        );
        // A build that knows some meets those and no others; the first one
        // it lacks is named.
        let known = ["selection_ranges", "images"];
        assert_eq!(unmet_among(&requires(&["images"]), &known), None);
        assert_eq!(
            unmet_among(&requires(&["images", "selection_ranges"]), &known),
            None
        );
        assert_eq!(
            unmet_among(&requires(&["images", "tools", "voices"]), &known),
            Some("tools")
        );
        // A name is met as it is written, nothing else.
        assert_eq!(unmet_among(&requires(&["Images"]), &known), Some("Images"));
    }

    /// A job for OpenRouter that says `way`.
    fn job_on(way: crate::openrouter_way::OpenRouterWay) -> Job {
        Job {
            text: "nur der Text".to_string(),
            openrouter_way: Some(way),
            ..Job::default()
        }
    }

    fn openrouter_model() -> JobModel {
        JobModel::Forwarded {
            provider: "openrouter".to_string(),
            model: "anthropic/claude-haiku-5.5".to_string(),
            api_key: crate::settings::Secret::new("sk-or-secret"),
        }
    }

    #[test]
    fn a_job_that_says_its_way_at_openrouter_requires_a_server_that_knows_it() {
        use crate::openrouter_way::OpenRouterWay;
        let free = OpenRouterWay::Free {
            models: vec!["a:free".to_string()],
        };
        // Whatever the way is: also a key entered by hand, which adds
        // nothing to the request, is said and required.
        for way in [OpenRouterWay::Credit, free, OpenRouterWay::ByHand] {
            assert_eq!(
                required_by(&job_on(way.clone())),
                vec![OPENROUTER_WAY.to_string()],
                "{way:?}"
            );
        }
        // A job that says no way requires nothing, however much it carries.
        assert_eq!(required_by(&job()), Vec::<String>::new());
        assert_eq!(required_by(&Job::default()), Vec::<String>::new());
    }

    // New app, old server: a server of a build before the way skips the
    // field it doesn't know (`fields_a_reader_does_not_know_are_skipped`),
    // and would hand the job on without what the way asks for. What it
    // can't skip is the requirement: its list is empty, so it refuses.
    #[test]
    fn this_build_knows_the_openrouter_way_and_an_older_build_refuses_a_job_that_says_it() {
        let requires = vec![OPENROUTER_WAY.to_string()];
        assert_eq!(unmet(&requires), None);
        assert!(REQUIREMENTS.contains(&OPENROUTER_WAY));
        let older: [&str; 0] = [];
        assert_eq!(unmet_among(&requires, &older), Some(OPENROUTER_WAY));
        assert_eq!(OPENROUTER_WAY, "openrouter_way");
    }

    #[test]
    fn a_post_processing_for_openrouter_goes_out_with_its_way_and_what_it_requires() {
        use crate::openrouter_way::OpenRouterWay;
        let job = Job {
            time_limit_ms: 60_000,
            ..job_on(OpenRouterWay::Credit)
        };
        let message = ClientMessage::PostProcess {
            id: 7,
            model: openrouter_model(),
            requires: required_by(&job),
            job,
        };
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&message.to_json()).ok(),
            Some(serde_json::json!({
                "type": "post_process", "id": 7,
                "model": {
                    "kind": "forwarded", "provider": "openrouter",
                    "model": "anthropic/claude-haiku-5.5", "api_key": "sk-or-secret"
                },
                "requires": ["openrouter_way"],
                "job": {
                    "text": "nur der Text",
                    "openrouter_way": {"kind": "credit"},
                    "time_limit_ms": 60_000
                }
            }))
        );
        assert_eq!(ClientMessage::parse(&message.to_json()), Ok(message));
    }

    // A job for another provider, or for a model of the server's own, is on
    // the wire what it was before a job could say a way: every byte.
    #[test]
    fn a_job_that_says_no_way_is_on_the_wire_as_it_was() {
        let only = |text: &str| Job {
            text: text.to_string(),
            ..Job::default()
        };
        let forwarded = ClientMessage::PostProcess {
            id: 6,
            model: forwarded_model(),
            requires: required_by(&only("nur der Text")),
            job: only("nur der Text"),
        };
        let as_it_was = r#"{"type":"post_process","id":6,"model":{"kind":"forwarded","provider":"anthropic","model":"claude-haiku-5-5","api_key":"sk-ant-secret"},"job":{"text":"nur der Text"}}"#;
        assert_eq!(forwarded.to_json(), as_it_was);
        let own = ClientMessage::PostProcess {
            id: 5,
            model: own_model(),
            requires: required_by(&only("nur der Text")),
            job: only("nur der Text"),
        };
        assert_eq!(
            own.to_json(),
            r#"{"type":"post_process","id":5,"model":{"kind":"own","id":"gemma-4-12b"},"job":{"text":"nur der Text"}}"#
        );
        // Old app, new server: a message of a build before the way reads
        // as a job that says none and requires nothing.
        assert_eq!(ClientMessage::parse(as_it_was), Ok(forwarded));
    }

    #[test]
    fn an_update_goes_to_the_wire_and_back_to_the_ports_type() {
        let confirmed = StreamUpdate::Final(" Heute".to_string());
        assert_eq!(
            ServerMessage::update(4, &confirmed, 0.5),
            ServerMessage::StreamUpdate {
                id: 4,
                kind: UpdateKind::Final,
                text: " Heute".to_string(),
                received_s: 0.5
            }
        );
        let tentative = StreamUpdate::Partial(" ist ein".to_string());
        assert_eq!(
            ServerMessage::update(4, &tentative, 1.0),
            ServerMessage::StreamUpdate {
                id: 4,
                kind: UpdateKind::Partial,
                text: " ist ein".to_string(),
                received_s: 1.0
            }
        );
        // The whitespace that separates it from what came before stays.
        assert_eq!(
            port_update(UpdateKind::Final, " Heute".to_string()),
            confirmed
        );
        assert_eq!(
            port_update(UpdateKind::Partial, " ist ein".to_string()),
            tentative
        );
    }

    #[test]
    fn the_audio_head_names_what_the_audio_is_for_and_its_operation() {
        let stream = AudioHead {
            kind: AudioKind::Stream,
            id: 0x0403_0201,
        };
        assert_eq!(stream.encode(), [1, 1, 2, 3, 4]);
        let run = AudioHead {
            kind: AudioKind::Run,
            id: 9,
        };
        assert_eq!(run.encode(), [2, 9, 0, 0, 0]);
        assert_eq!(
            AudioHead::parse(&[1, 1, 2, 3, 4, 0xAA, 0xBB]),
            Ok((stream, &[0xAA, 0xBB][..]))
        );
        // A head alone is audio without samples.
        assert_eq!(AudioHead::parse(&[2, 9, 0, 0, 0]), Ok((run, &[][..])));
    }

    #[test]
    fn audio_without_a_whole_head_or_of_an_unknown_kind_is_bad_audio() {
        assert_eq!(AudioHead::parse(&[]), Err(ErrorCode::BadAudio));
        assert_eq!(AudioHead::parse(&[1, 0, 0, 0]), Err(ErrorCode::BadAudio));
        assert_eq!(
            AudioHead::parse(&[0, 1, 0, 0, 0, 0, 0]),
            Err(ErrorCode::BadAudio)
        );
        assert_eq!(
            AudioHead::parse(&[3, 1, 0, 0, 0, 0, 0]),
            Err(ErrorCode::BadAudio)
        );
    }

    #[test]
    fn sixteen_bit_audio_becomes_the_ports_floats_and_goes_back_without_loss() {
        let every_value: Vec<i16> = (i16::MIN..=i16::MAX).collect();
        let bytes: Vec<u8> = every_value
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        let floats = samples_from_pcm16(&bytes).expect("whole samples");
        assert_eq!(floats.len(), every_value.len());
        assert_eq!(floats[0], -1.0);
        assert_eq!(floats[32_768], 0.0);
        assert_eq!(floats[32_768 + 16_384], 0.5);
        assert!(floats.iter().all(|sample| (-1.0..1.0).contains(sample)));
        assert_eq!(pcm16_from_samples(&floats), bytes);
    }

    #[test]
    fn floats_beyond_full_scale_are_clipped_and_half_a_sample_is_bad_audio() {
        let bytes = pcm16_from_samples(&[1.0, 2.5, -1.0, -3.0, f32::NAN, 0.25]);
        let values: Vec<i16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair))
            .collect();
        assert_eq!(values, [32_767, 32_767, -32_768, -32_768, 0, 8_192]);
        assert_eq!(samples_from_pcm16(&[0, 1, 2]), Err(ErrorCode::BadAudio));
        assert_eq!(samples_from_pcm16(&[]), Ok(Vec::new()));
    }

    #[test]
    fn an_audio_message_carries_its_head_and_its_samples() {
        let head = AudioHead {
            kind: AudioKind::Stream,
            id: 6,
        };
        let message = audio_message(head, &[0.5, -0.5]);
        assert_eq!(message.len(), AUDIO_HEAD_BYTES + 4);
        let (read, samples) = AudioHead::parse(&message).expect("a whole head");
        assert_eq!(read, head);
        assert_eq!(samples_from_pcm16(samples), Ok(vec![0.5, -0.5]));
    }

    #[test]
    fn a_refused_request_says_why_in_its_status_and_its_header() {
        assert_eq!(Refused::NoCommonVersion.as_str(), "no_common_version");
        assert_eq!(Refused::Unauthorized.as_str(), "unauthorized");
        assert_eq!(Refused::TooManySessions.as_str(), "too_many_sessions");
        assert_eq!(Refused::NoCommonVersion.status(), 400);
        assert_eq!(Refused::Unauthorized.status(), 401);
        assert_eq!(Refused::TooManySessions.status(), 429);
        for refused in Refused::ALL {
            assert_eq!(Refused::parse(refused.as_str()), Some(refused));
        }
        assert_eq!(Refused::parse("maintenance"), None);
        assert_eq!(Refused::parse(""), None);
    }

    #[test]
    fn the_newest_version_both_sides_speak_is_chosen() {
        assert_eq!(
            choose_subprotocol(["danywhere.v2", "danywhere.v1"]),
            Some(SUBPROTOCOL_V1)
        );
        // As a request's header lists them, with spaces after the commas.
        assert_eq!(
            choose_subprotocol("danywhere.v9, danywhere.v1".split(',')),
            Some(SUBPROTOCOL_V1)
        );
        assert_eq!(choose_subprotocol(["danywhere.v2", "chat"]), None);
        assert_eq!(choose_subprotocol([]), None);
    }

    fn job_with_pieces() -> Job {
        Job {
            text: "nur der Text".to_string(),
            context: Some(crate::post_process_job::JobContext {
                pieces: vec![
                    crate::collected_context::ContextPiece {
                        text: "Kommst du morgen?".to_string(),
                        app: Some("Mail".to_string()),
                    },
                    crate::collected_context::ContextPiece {
                        text: "ohne App".to_string(),
                        app: None,
                    },
                ],
                ..Default::default()
            }),
            ..Job::default()
        }
    }

    #[test]
    fn a_job_that_carries_collected_context_requires_a_server_that_knows_it() {
        assert_eq!(
            required_by(&job_with_pieces()),
            vec![COLLECTED_CONTEXT.to_string()]
        );
        // With the way at OpenRouter too, both, in the list's order.
        let both = Job {
            openrouter_way: Some(crate::openrouter_way::OpenRouterWay::Credit),
            ..job_with_pieces()
        };
        assert_eq!(
            required_by(&both),
            vec![OPENROUTER_WAY.to_string(), COLLECTED_CONTEXT.to_string()]
        );
        // A context without pieces requires nothing.
        let without = Job {
            context: Some(crate::post_process_job::JobContext {
                earlier: vec!["früher".to_string()],
                ..Default::default()
            }),
            ..job_with_pieces()
        };
        assert_eq!(required_by(&without), Vec::<String>::new());
    }

    // New app, old server: a server of a build before the pieces skips the
    // field, and would post-process the dictation without them; it refuses
    // the requirement instead. This build runs it.
    #[test]
    fn this_build_knows_collected_context_and_an_older_build_refuses_a_job_that_carries_it() {
        let requires = required_by(&job_with_pieces());
        assert_eq!(unmet(&requires), None);
        assert!(REQUIREMENTS.contains(&COLLECTED_CONTEXT));
        let older = [OPENROUTER_WAY];
        assert_eq!(unmet_among(&requires, &older), Some(COLLECTED_CONTEXT));
        assert_eq!(COLLECTED_CONTEXT, "collected_context");
    }

    #[test]
    fn a_job_with_pieces_goes_out_with_them_and_what_it_requires() {
        let job = job_with_pieces();
        let message = ClientMessage::PostProcess {
            id: 8,
            model: own_model(),
            requires: required_by(&job),
            job,
        };
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&message.to_json()).ok(),
            Some(serde_json::json!({
                "type": "post_process", "id": 8,
                "model": {"kind": "own", "id": "gemma-4-12b"},
                "requires": ["collected_context"],
                "job": {
                    "text": "nur der Text",
                    "context": {"pieces": [
                        {"text": "Kommst du morgen?", "app": "Mail"},
                        {"text": "ohne App"}
                    ]}
                }
            }))
        );
        assert_eq!(ClientMessage::parse(&message.to_json()), Ok(message));
    }

    // A job of an app from before the pieces reads as it did.
    #[test]
    fn an_old_job_without_pieces_reads_as_before() {
        let old = r#"{"type":"post_process","id":3,"model":{"kind":"own","id":"gemma-4-12b"},"job":{"text":"hallo","context":{"earlier":["früher"],"selection":{"text":"Auswahl","used":"context"}}}}"#;
        let ClientMessage::PostProcess { job, requires, .. } =
            ClientMessage::parse(old).expect("a message")
        else {
            panic!("not a post-processing");
        };
        assert!(requires.is_empty());
        let context = job.context.expect("its context");
        assert!(context.pieces.is_empty());
        assert_eq!(context.earlier, vec!["früher".to_string()]);
        assert_eq!(
            unmet(&required_by(&Job {
                context: Some(context),
                ..job
            })),
            None
        );
    }
}

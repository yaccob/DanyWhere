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
//! The app numbers its operations (`id`); a number names one stream or one
//! run for the life of the session.

use serde::{Deserialize, Serialize};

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
    /// A code this build doesn't know.
    #[serde(other)]
    Unknown,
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
    /// Drops the operation: a stream shows nothing more, and a piece or a
    /// run under way is finished by the server and its text dropped.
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
    pub const TYPES: [&'static str; 6] = [
        "stream.begin",
        "stream.cut",
        "stream.end",
        "run",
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
    pub const TYPES: [&'static str; 11] = [
        "hello",
        "stream.begun",
        "stream.refused",
        "stream.update",
        "piece.done",
        "piece.failed",
        "stream.ended",
        "run.done",
        "run.failed",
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
            ClientMessage::Cancel { id: 1 },
            ClientMessage::Ping { id: 77 },
        ]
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
            })
        );
    }

    #[test]
    fn a_message_of_an_unknown_type_is_an_error_with_its_code() {
        assert_eq!(
            ClientMessage::parse(r#"{"type":"post_process","id":1,"job":{}}"#),
            Err(ErrorCode::UnknownMessage)
        );
        assert_eq!(
            ServerMessage::parse(r#"{"type":"post_process.queued","id":1,"position":2}"#),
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
}

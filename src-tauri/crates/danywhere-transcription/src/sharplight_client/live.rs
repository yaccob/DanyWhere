//! DanyWhere: a recording's live words from a Sharplight server, as the
//! core's `SpeechEngine` ([`SharplightStreams`]).
//!
//! Each recording gets a WebSocket of its own on the pieces' path
//! (`danywhere_core::sharplight_server::Endpoint::live`), with the app's key
//! or a sign-in's token, asked for as it opens, as `Authorization: Bearer`. The audio goes out as binary messages of
//! 16-bit samples at 16 kHz; the server answers with events, of which the
//! preview takes two:
//!
//! - `transcript.final`: newly confirmed text, appended
//!   ([`StreamUpdate::Final`]);
//! - `transcript.partial`: the unconfirmed rest after it, which replaces the
//!   one before ([`StreamUpdate::Partial`]).
//!
//! A stream begins at once and keeps its audio until the WebSocket is open.
//! A server that refuses it (a model busy in all its places, `429`, a key it
//! doesn't know; a sign-in's token is renewed once first) or doesn't open
//! it within [`OPEN_LIMIT`] shows no words for
//! that recording, as a DanyWhere server that refuses a stream does; the
//! recording itself goes on. Sharplight answers a busy model only after half
//! a minute, which is why the app doesn't wait that long. The first stream
//! after a server's start waits once more after the handshake while the
//! server prepares its model (11 s on the DGX Spark, sidecar note
//! `qa/2026-12-10_2340_sharplight-testserver-auf-der-spark.md`); the limit
//! doesn't touch that wait. Dropping a stream closes its WebSocket without
//! `input_audio_buffer.end`, so the server confirms nothing more, and no
//! update reaches the sink after the drop.
//!
//! The log names the server's status and its error code, never its message
//! and never the key.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use danywhere_core::speech_engine::{
    Rewarm, SpeechEngine, SpeechStream, StreamRequest, StreamSink, StreamUpdate,
};
use danywhere_core::speech_server::{offers_live, ServerLink};
use futures_util::{SinkExt, StreamExt};
use log::info;
use serde::Deserialize;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{client_async_tls_with_config, MaybeTlsStream, WebSocketStream};

use super::{
    in_between_by, is_code, BearerFault, ErrorBody, ErrorDetail, SharplightClient,
    SharplightTarget, Unauthorized,
};

#[cfg(test)]
mod tests;

/// How long a stream's WebSocket may take to open: connection, encryption
/// and handshake. A busy model's refusal comes only after 30 s, and a
/// recording's words are worth little that late.
pub const OPEN_LIMIT: Duration = Duration::from_secs(3);

/// A Sharplight server's live words with one of its models.
pub struct SharplightStreams {
    client: SharplightClient,
    /// The model's id in the catalog.
    model: String,
    open_limit: Duration,
}

impl SharplightStreams {
    pub(super) fn new(client: SharplightClient, model: &str, open_limit: Duration) -> Self {
        Self {
            client,
            model: model.to_string(),
            open_limit,
        }
    }
}

impl SpeechEngine for SharplightStreams {
    /// The server holds its models itself: there is nothing to load, only a
    /// server to be set.
    fn load(&self, _model: &std::path::Path) -> bool {
        self.client.wanted()
    }

    fn begin_stream(
        &self,
        request: &StreamRequest,
        updates: StreamSink,
    ) -> Option<Box<dyn SpeechStream>> {
        if !offers_live(&self.client, &self.model) {
            return None;
        }
        let name = self
            .client
            .map()
            .model_of(&self.model)
            .filter(|model| model.live)?
            .name
            .clone();
        let target = self.client.target()?;
        let address = target.endpoint.live(&name, request.language.as_deref());
        let (audio, queued) = mpsc::unbounded_channel();
        let (ended, dropped) = oneshot::channel();
        let sink = Arc::new(Mutex::new(Some(updates)));
        self.client.0.tasks.spawn(run(
            address,
            target,
            self.open_limit,
            queued,
            dropped,
            Arc::clone(&sink),
        ));
        Some(Box::new(SharplightStream {
            audio,
            sink,
            _ended: ended,
        }))
    }

    /// The server keeps its models in memory itself.
    fn rewarm(&self) -> Rewarm {
        Rewarm::NotLoaded
    }

    fn unload(&self) {}

    fn failing(&self) -> bool {
        self.client.failing()
    }
}

/// Where a stream's updates go until it is dropped.
type Sink = Arc<Mutex<Option<StreamSink>>>;

/// One recording's stream on the server. Dropping it closes its WebSocket.
struct SharplightStream {
    audio: mpsc::UnboundedSender<Vec<u8>>,
    sink: Sink,
    /// Dropped with the stream, which tells its task.
    _ended: oneshot::Sender<()>,
}

impl SpeechStream for SharplightStream {
    fn feed(&mut self, pcm: &[f32]) {
        if pcm.is_empty() {
            return;
        }
        // Into the task's queue: never waits for the server.
        let _ = self.audio.send(pcm16_of(pcm));
    }
}

impl Drop for SharplightStream {
    fn drop(&mut self) {
        // Under the sink's lock: an update the task is handing over now ends
        // before the drop does, and none comes after it.
        self.sink
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

/// `pcm` (16 kHz mono) as 16-bit samples, little-endian.
fn pcm16_of(pcm: &[f32]) -> Vec<u8> {
    pcm.iter()
        .flat_map(|sample| {
            ((sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16).to_le_bytes()
        })
        .collect()
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Why a stream's WebSocket didn't open, as the log may say it.
enum Refusal {
    /// The address or the key can't be sent.
    Invalid,
    /// No connection to the server.
    Unreachable,
    /// The server answered the handshake with `status` and maybe a code.
    Status(u16, Option<String>),
    /// Something in between answered the handshake with `status` in the
    /// server's place ([`in_between_by`]): no refusal of the server's, and
    /// no reason to renew a token.
    InBetween(u16),
    /// The handshake broke off.
    Broken,
    /// The sign-in gave no token.
    NoToken(BearerFault),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid => write!(f, "the address or the key can't be sent"),
            Self::Unreachable => write!(f, "no connection"),
            Self::Status(status, Some(code)) => write!(f, "{status} {code}"),
            Self::Status(status, None) => write!(f, "{status}"),
            Self::InBetween(status) => write!(f, "{status} from something in between"),
            Self::Broken => write!(f, "the handshake broke off"),
            Self::NoToken(fault) => write!(f, "the sign-in gives no token ({fault:?})"),
        }
    }
}

/// A stream's task: opens the WebSocket at `address` with what `target`
/// asks with (a sign-in's token is asked for within `limit` too) within
/// `limit`, sends what `queued` brings and hands the server's words to
/// `sink`, until the stream is dropped (`dropped`) or the server ends.
async fn run(
    address: String,
    target: SharplightTarget,
    limit: Duration,
    mut queued: mpsc::UnboundedReceiver<Vec<u8>>,
    mut dropped: oneshot::Receiver<()>,
    sink: Sink,
) {
    let socket = tokio::select! {
        biased;
        _ = &mut dropped => return,
        opened = tokio::time::timeout(limit, open_for(&address, &target)) => match opened {
            Ok(Ok(socket)) => socket,
            Ok(Err(refusal)) => {
                info!("The Sharplight server shows no words for a recording ({refusal})");
                return;
            }
            Err(_) => {
                info!(
                    "The Sharplight server shows no words for a recording (not open within {} ms)",
                    limit.as_millis()
                );
                return;
            }
        },
    };
    let (mut out, mut incoming) = socket.split();
    loop {
        tokio::select! {
            biased;
            _ = &mut dropped => {
                // `StreamReset`: closed without `input_audio_buffer.end`.
                let _ = out.send(Message::Close(None)).await;
                return;
            }
            audio = queued.recv() => {
                let Some(audio) = audio else {
                    let _ = out.send(Message::Close(None)).await;
                    return;
                };
                if out.send(Message::binary(audio)).await.is_err() {
                    info!("The Sharplight server's live words broke off (sending)");
                    return;
                }
            }
            message = incoming.next() => match message {
                Some(Ok(Message::Text(text))) => take(text.as_str(), &sink),
                Some(Ok(Message::Close(_))) | None => return,
                Some(Ok(_)) => {}
                Some(Err(_)) => {
                    info!("The Sharplight server's live words broke off (receiving)");
                    return;
                }
            },
        }
    }
}

/// Opens a WebSocket to `address` with what `target` asks with now: a
/// sign-in's token the server refuses (401) is renewed once and the
/// WebSocket opened again with the new one
/// ([`SharplightTarget::after_unauthorized`]); a page of something in
/// between renews nothing.
async fn open_for(address: &str, target: &SharplightTarget) -> Result<Socket, Refusal> {
    let mut bearer = target.bearer().await.map_err(Refusal::NoToken)?;
    let mut renewed = false;
    loop {
        match open(address, bearer.as_deref()).await {
            Err(Refusal::Status(401, code)) => {
                match target.after_unauthorized(bearer.as_deref(), renewed).await {
                    Unauthorized::AskAgain(token) => {
                        bearer = Some(token);
                        renewed = true;
                    }
                    Unauthorized::Stands => return Err(Refusal::Status(401, code)),
                    Unauthorized::NoToken(fault) => return Err(Refusal::NoToken(fault)),
                }
            }
            opened => return opened,
        }
    }
}

/// Opens a WebSocket to `address` with `bearer`, where there is one:
/// encrypted for `wss://`.
async fn open(address: &str, bearer: Option<&str>) -> Result<Socket, Refusal> {
    let mut request = address
        .into_client_request()
        .map_err(|_| Refusal::Invalid)?;
    if let Some(bearer) = bearer {
        let bearer =
            HeaderValue::from_str(&format!("Bearer {bearer}")).map_err(|_| Refusal::Invalid)?;
        request.headers_mut().insert("Authorization", bearer);
    }
    let uri = request.uri();
    let encrypted = uri.scheme_str() == Some("wss");
    // The host without the brackets of an IPv6 address.
    let host = uri
        .host()
        .map(|host| host.trim_start_matches('[').trim_end_matches(']'))
        .filter(|host| !host.is_empty())
        .ok_or(Refusal::Invalid)?
        .to_string();
    let port = uri.port_u16().unwrap_or(if encrypted { 443 } else { 80 });
    let stream = TcpStream::connect((host.as_str(), port))
        .await
        .map_err(|_| Refusal::Unreachable)?;
    // The audio comes in small messages that must not wait for more to fill
    // a packet.
    let _ = stream.set_nodelay(true);
    match client_async_tls_with_config(request, stream, None, None).await {
        Ok((socket, _)) => Ok(socket),
        Err(WsError::Http(response)) => {
            let status = response.status().as_u16();
            let kind = response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok());
            if in_between_by(status, kind) {
                return Err(Refusal::InBetween(status));
            }
            let code = response
                .body()
                .as_deref()
                .and_then(|body| serde_json::from_slice::<ErrorBody>(body).ok())
                .and_then(|body| body.error.code)
                .filter(|code| is_code(code));
            Err(Refusal::Status(status, code))
        }
        Err(_) => Err(Refusal::Broken),
    }
}

/// One of the server's events, as far as the preview reads it.
#[derive(Deserialize)]
struct Event {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    error: Option<ErrorDetail>,
}

/// Hands the event `text` to `sink`, if it changes the words and the stream
/// still runs.
fn take(text: &str, sink: &Sink) {
    let Ok(event) = serde_json::from_str::<Event>(text) else {
        return;
    };
    let update = match (event.kind.as_str(), event.text) {
        ("transcript.final", Some(text)) => StreamUpdate::Final(text),
        ("transcript.partial", Some(text)) => StreamUpdate::Partial(text),
        ("error", _) => {
            let code = event
                .error
                .and_then(|error| error.code)
                .filter(|code| is_code(code));
            info!(
                "The Sharplight server reports an error in a recording's live words ({})",
                code.as_deref().unwrap_or("no code")
            );
            return;
        }
        _ => return,
    };
    if let Some(sink) = sink.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
        sink(update);
    }
}

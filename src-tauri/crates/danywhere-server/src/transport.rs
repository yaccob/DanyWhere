//! DanyWhere Server: a session over a connection.
//!
//! A connection is a WebSocket over any stream of bytes: a socket the server
//! listens on, or two pipes in a test. Whoever connects names the versions of
//! the protocol it speaks (the WebSocket's subprotocols) and its access key
//! (`Authorization: Bearer <key>`); a request that names neither a version
//! both speak nor a key of the server's opens no session, and its answer
//! says why (`danywhere_core::server_protocol::Refused`).
//!
//! After that the connection carries one [`Session`]: its text messages and
//! binary messages in, the session's messages out, and a tick every second
//! for the session's limits. When the connection ends, however it ends, the
//! session ends with it and leaves nothing open in the engines.
//!
//! No TLS here: a server in the open belongs behind something that
//! encrypts, or in a network that does.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use danywhere_core::server_protocol::{
    choose_subprotocol, Limits, Refused, REFUSED_HEADER, SAMPLE_RATE,
};
use futures_util::{SinkExt, StreamExt};
use log::info;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::mpsc::unbounded_channel;
use tokio::time::MissedTickBehavior;
use tokio_tungstenite::accept_hdr_async_with_config;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

use crate::access::{Access, Admission, Denied};
use crate::engines::Engines;
use crate::post_process::PostProcessing;
use crate::session::{Outbox, Session, SessionConfig, Verdict};

/// How often a session is told what time it is.
const TICK: Duration = Duration::from_secs(1);

/// How long a connection may take to ask for its session: the request is a
/// few hundred bytes, so this is generous for any network.
const REQUEST_LIMIT: Duration = Duration::from_secs(10);

/// The time, as the runtime tells it (a test may pause its clock).
fn now() -> Instant {
    tokio::time::Instant::now().into_std()
}

/// The answer that opens no session, for `refused`.
fn refuse(refused: Refused) -> ErrorResponse {
    info!("A request opened no session ({})", refused.as_str());
    let mut response = ErrorResponse::new(None);
    *response.status_mut() =
        StatusCode::from_u16(refused.status()).unwrap_or(StatusCode::BAD_REQUEST);
    response
        .headers_mut()
        .insert(REFUSED_HEADER, HeaderValue::from_static(refused.as_str()));
    response
}

/// What a server tells of itself and holds its sessions to.
#[derive(Debug, Clone)]
pub struct ServerSetup {
    /// The server's name, for `hello`.
    pub name: String,
    /// The server's build, for `hello`.
    pub version: String,
    pub limits: Limits,
    /// How many operations one session may have open at once.
    pub max_operations: usize,
    /// The largest message of a post-processing a session takes, in bytes;
    /// 0: of any size. What the post-processing's offer names.
    pub post_process_request_bytes: u32,
}

/// The largest message a connection takes; `None`: as large as the library
/// lets it be. A run's audio comes as one message, and so does a
/// post-processing: twice what a piece may hold, or twice what a session
/// takes of a post-processing where that is more, so that a piece too long
/// and a post-processing too large are answered with their code, and only
/// far more breaks the connection.
fn message_bytes(piece_seconds: u32, request_bytes: u32) -> Option<usize> {
    if piece_seconds == 0 {
        return None;
    }
    let samples = piece_seconds as usize * SAMPLE_RATE as usize;
    let audio = samples * 2 * 2 + 4096;
    let request = (request_bytes as usize)
        .saturating_mul(2)
        .saturating_add(4096);
    Some(audio.max(request))
}

/// The server: its engines and its post-processing, who may use them, and
/// what it holds every session to.
pub struct Server {
    engines: Arc<dyn Engines>,
    post_processing: Arc<dyn PostProcessing>,
    access: Access,
    setup: ServerSetup,
    /// The sessions opened so far, for their numbers in the log.
    sessions: AtomicU64,
}

impl Server {
    pub fn new(
        engines: Arc<dyn Engines>,
        post_processing: Arc<dyn PostProcessing>,
        access: Access,
        setup: ServerSetup,
    ) -> Self {
        Self {
            engines,
            post_processing,
            access,
            setup,
            sessions: AtomicU64::new(0),
        }
    }

    /// Serves one connection over `stream` until it ends: lets the request
    /// in or refuses it, then carries its session.
    pub async fn serve<S>(&self, stream: S)
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let mut admission: Option<Admission> = None;
        // The type is tungstenite's: its callback refuses with a response.
        #[allow(clippy::result_large_err)]
        let admit =
            |request: &Request, response: Response| self.admit(request, response, &mut admission);
        let accepting = accept_hdr_async_with_config(stream, admit, Some(self.socket_config()));
        // Whoever connects and asks for nothing is let go, or it would
        // hold its connection for good.
        let Ok(accepted) = tokio::time::timeout(REQUEST_LIMIT, accepting).await else {
            info!(
                "A connection asked for no session within {} s",
                REQUEST_LIMIT.as_secs()
            );
            return;
        };
        let (Ok(mut socket), Some(admission)) = (accepted, admission) else {
            return;
        };
        let number = self.sessions.fetch_add(1, Ordering::Relaxed) + 1;
        let (sender, mut outgoing) = unbounded_channel();
        let mut session = Session::new(
            Arc::clone(&self.engines),
            Arc::clone(&self.post_processing),
            SessionConfig {
                server: self.setup.name.clone(),
                version: self.setup.version.clone(),
                limits: self.setup.limits,
                max_operations: self.setup.max_operations,
                post_process_request_bytes: self.setup.post_process_request_bytes,
                label: format!("{}#{number}", admission.name()),
            },
            Outbox::new(sender),
            now(),
        );
        let mut ticks = tokio::time::interval(TICK);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                incoming = socket.next() => match incoming {
                    Some(Ok(Message::Text(text))) => session.on_text(text.as_str(), now()),
                    Some(Ok(Message::Binary(bytes))) => session.on_binary(&bytes, now()),
                    // The library answers a ping itself; a pong needs nothing.
                    Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => {}
                    // A goodbye, a broken connection or its end.
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                },
                message = outgoing.recv() => {
                    let Some(message) = message else { break };
                    if socket.send(Message::text(message.to_json())).await.is_err() {
                        break;
                    }
                }
                _ = ticks.tick() => {
                    if session.on_tick(now()) == Verdict::Close {
                        // What the session said last still goes out.
                        while let Ok(message) = outgoing.try_recv() {
                            if socket.send(Message::text(message.to_json())).await.is_err() {
                                break;
                            }
                        }
                        let _ = socket.close(None).await;
                        break;
                    }
                }
            }
        }
        // However the connection ended: nothing of the session stays open,
        // and its key has one session less.
        session.close();
        drop(admission);
    }

    /// Lets a request in: it must name a version of the protocol both
    /// speak, and carry an access key of the server's that has a session
    /// left. `admission` keeps the session's place. The result's type is
    /// the one tungstenite's callback asks for: it refuses with a response.
    #[allow(clippy::result_large_err)]
    fn admit(
        &self,
        request: &Request,
        mut response: Response,
        admission: &mut Option<Admission>,
    ) -> Result<Response, ErrorResponse> {
        let offered = request
            .headers()
            .get_all("sec-websocket-protocol")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','));
        let Some(version) = choose_subprotocol(offered) else {
            return Err(refuse(Refused::NoCommonVersion));
        };
        let authorization = request
            .headers()
            .get("authorization")
            .and_then(|value| value.to_str().ok());
        match self.access.admit(authorization) {
            Ok(admitted) => *admission = Some(admitted),
            Err(Denied::TooManySessions) => return Err(refuse(Refused::TooManySessions)),
            Err(Denied::NoKey | Denied::UnknownKey) => return Err(refuse(Refused::Unauthorized)),
        }
        response
            .headers_mut()
            .insert("sec-websocket-protocol", HeaderValue::from_static(version));
        Ok(response)
    }

    /// How large a message of the app may be ([`message_bytes`]).
    fn socket_config(&self) -> WebSocketConfig {
        let config = WebSocketConfig::default();
        let piece_seconds = self.setup.limits.piece_seconds;
        match message_bytes(piece_seconds, self.setup.post_process_request_bytes) {
            None => config,
            Some(bytes) => config
                .max_message_size(Some(bytes))
                .max_frame_size(Some(bytes)),
        }
    }

    /// Serves every connection `listener` takes, each in a task of its own,
    /// for as long as the server runs.
    pub async fn listen(self: Arc<Self>, listener: TcpListener) {
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    // A stream's words are small messages that must not wait
                    // for more to fill a packet.
                    let _ = stream.set_nodelay(true);
                    let server = Arc::clone(&self);
                    tokio::spawn(async move { server.serve(stream).await });
                }
                Err(error) => {
                    log::warn!("A connection couldn't be taken: {error}");
                    // Out of sockets, most likely: not in a tight loop.
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    use danywhere_core::post_process_job::{Job, JobDone, JobModel};
    use danywhere_core::recognition::testing::RecordingRuns;
    use danywhere_core::recognition::RunEngine;
    use danywhere_core::server_protocol::{
        audio_message, AudioHead, AudioKind, ClientMessage, ErrorCode, OfferedModel, Refused,
        ServerMessage, UpdateKind, PROTOCOL, REFUSED_HEADER,
    };
    use danywhere_core::settings::Secret;
    use danywhere_core::speech_engine::testing::RecordingEngine;
    use danywhere_core::speech_engine::{SpeechEngine, StreamRequest, StreamUpdate};
    use danywhere_core::speech_server::ServerLink;
    use danywhere_transcription::server_client::wire::{BoxedWire, Dialing};
    use danywhere_transcription::server_client::{Dial, Down, LinkState, ServerClient, Target};
    use futures_util::{SinkExt, StreamExt};
    use tokio::io::DuplexStream;
    use tokio::time::timeout;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::{Error as WsError, Message};
    use tokio_tungstenite::{client_async, WebSocketStream};

    use crate::access::{key_sha256, AccessKey};
    use crate::pool::{LiveModel, Pool, TextModel};
    use crate::post_process::{JobError, NoPostProcessing, OwnModel};
    use crate::post_process_queue::{OwnLlm, PostProcessQueue, QueueLimits};

    const LIVE: &str = "nemotron-3.5-asr-streaming-0.6b";
    const TEXT: &str = "parakeet-ultra";
    /// The model the server post-processes with, where it does.
    const LLM: &str = "gemma-4-12b";
    const ANNAS_KEY: &str = "annas-key";
    /// How long a test waits before it gives up.
    const WAIT: Duration = Duration::from_secs(5);

    type Socket = WebSocketStream<DuplexStream>;

    fn limits() -> Limits {
        Limits {
            stream_seconds: 600,
            piece_seconds: 60,
            idle_seconds: 60,
            sessions_per_key: 2,
        }
    }

    /// A server on the core's fakes that post-processes nothing: one place
    /// for a live stream and one model that writes text; "anna" has a key.
    fn server_with(place: &RecordingEngine, runs: &RecordingRuns, limits: Limits) -> Arc<Server> {
        serving(place, runs, limits, Arc::new(NoPostProcessing), 0)
    }

    /// The same server on `post_processing`, taking a post-processing's
    /// message of `request_bytes` at most.
    fn serving(
        place: &RecordingEngine,
        runs: &RecordingRuns,
        limits: Limits,
        post_processing: Arc<dyn PostProcessing>,
        request_bytes: u32,
    ) -> Arc<Server> {
        let pool = Pool::new(
            vec![LiveModel {
                id: LIVE.to_string(),
                model: PathBuf::from("/models/live.gguf"),
                places: vec![Arc::new(place.clone()) as Arc<dyn SpeechEngine>],
            }],
            vec![TextModel {
                id: TEXT.to_string(),
                model: PathBuf::from("/models/text.gguf"),
                engine: Arc::new(runs.clone()) as Arc<dyn RunEngine>,
                engine_name: "sharplight",
                run_limit: |_| Duration::from_secs(30),
            }],
        );
        let access = Access::new(
            vec![AccessKey {
                name: "anna".to_string(),
                key_sha256: key_sha256(ANNAS_KEY),
            }],
            limits.sessions_per_key,
        );
        Arc::new(Server::new(
            Arc::new(pool),
            post_processing,
            access,
            ServerSetup {
                name: "testserver".to_string(),
                version: "0.0.0".to_string(),
                limits,
                max_operations: 4,
                post_process_request_bytes: request_bytes,
            },
        ))
    }

    /// A model of the server's own that answers at once, in capitals.
    struct Shouts;

    impl OwnModel for Shouts {
        fn run(&self, job: &Job, _: &AtomicBool) -> Result<JobDone, JobError> {
            Ok(JobDone {
                text: job.text.to_uppercase(),
                ..JobDone::default()
            })
        }

        fn warm(&self, _: &Job, _: &AtomicBool) -> Result<(), JobError> {
            Ok(())
        }
    }

    fn server() -> (Arc<Server>, RecordingEngine, RecordingRuns) {
        let place = RecordingEngine::default();
        let runs = RecordingRuns::default();
        (server_with(&place, &runs, limits()), place, runs)
    }

    /// Connects to `server` over two pipes in memory, with `key` as the
    /// access key and `versions` as the subprotocols the request names.
    async fn connect(
        server: &Arc<Server>,
        key: Option<&str>,
        versions: Option<&str>,
    ) -> Result<Socket, WsError> {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let serving = Arc::clone(server);
        tokio::spawn(async move { serving.serve(theirs).await });
        let mut request = "ws://server.test/".into_client_request()?;
        if let Some(key) = key {
            let value = format!("Bearer {key}").parse().expect("a header value");
            request.headers_mut().insert("authorization", value);
        }
        if let Some(versions) = versions {
            let value = versions.parse().expect("a header value");
            request
                .headers_mut()
                .insert("sec-websocket-protocol", value);
        }
        client_async(request, ours).await.map(|(socket, _)| socket)
    }

    /// A session as "anna", its `hello` read already.
    async fn session(server: &Arc<Server>) -> Socket {
        let mut socket = connect(server, Some(ANNAS_KEY), Some("danywhere.v1"))
            .await
            .expect("a session");
        assert!(matches!(
            next(&mut socket).await,
            ServerMessage::Hello { .. }
        ));
        socket
    }

    /// The next message of the server.
    async fn next(socket: &mut Socket) -> ServerMessage {
        loop {
            let message = timeout(WAIT, socket.next())
                .await
                .expect("a message in time")
                .expect("the connection is open")
                .expect("no error");
            if let Message::Text(text) = message {
                return ServerMessage::parse(text.as_str()).expect("a message of the protocol");
            }
        }
    }

    async fn say(socket: &mut Socket, message: ClientMessage) {
        socket
            .send(Message::text(message.to_json()))
            .await
            .expect("sent");
    }

    async fn audio(socket: &mut Socket, kind: AudioKind, id: u32, samples: usize) {
        let message = audio_message(AudioHead { kind, id }, &vec![0.25; samples]);
        socket.send(Message::binary(message)).await.expect("sent");
    }

    /// Waits until `holds` does.
    async fn until(what: &str, mut holds: impl FnMut() -> bool) {
        let waited = timeout(WAIT, async {
            while !holds() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;
        assert!(waited.is_ok(), "waited in vain for: {what}");
    }

    /// The status and the reason of an answer that opened no session.
    fn refusal(result: Result<Socket, WsError>) -> (u16, Option<Refused>) {
        match result {
            Err(WsError::Http(response)) => (
                response.status().as_u16(),
                response
                    .headers()
                    .get(REFUSED_HEADER)
                    .and_then(|value| value.to_str().ok())
                    .and_then(Refused::parse),
            ),
            Err(other) => panic!("no answer that refuses: {other}"),
            Ok(_) => panic!("a session was opened"),
        }
    }

    #[tokio::test]
    async fn a_whole_session_runs_over_a_connection_in_memory() {
        let (server, place, runs) = server();
        let mut socket = connect(&server, Some(ANNAS_KEY), Some("danywhere.v1"))
            .await
            .expect("a session");
        assert_eq!(
            next(&mut socket).await,
            ServerMessage::Hello {
                protocol: PROTOCOL,
                server: "testserver".to_string(),
                version: "0.0.0".to_string(),
                models: vec![
                    OfferedModel {
                        id: LIVE.to_string(),
                        live: true,
                        whole: false
                    },
                    OfferedModel {
                        id: TEXT.to_string(),
                        live: false,
                        whole: true
                    },
                ],
                limits: limits(),
                post_process: danywhere_core::server_protocol::PostProcessOffer::default(),
            }
        );

        say(
            &mut socket,
            ClientMessage::StreamBegin {
                id: 1,
                preview_model: Some(LIVE.to_string()),
                text_model: Some(TEXT.to_string()),
                language: Some("de".to_string()),
            },
        )
        .await;
        assert_eq!(
            next(&mut socket).await,
            ServerMessage::StreamBegun {
                id: 1,
                preview: true
            }
        );
        audio(&mut socket, AudioKind::Stream, 1, 16_000).await;
        until("the audio to reach the engine", || {
            place.samples() == 16_000
        })
        .await;
        assert!(place.report(StreamUpdate::Final(" Heute".to_string())));
        assert_eq!(
            next(&mut socket).await,
            ServerMessage::StreamUpdate {
                id: 1,
                kind: UpdateKind::Final,
                text: " Heute".to_string(),
                received_s: 1.0
            }
        );

        say(
            &mut socket,
            ClientMessage::StreamCut {
                id: 1,
                piece: 0,
                end: 8_000,
            },
        )
        .await;
        let ServerMessage::PieceDone {
            id: 1,
            piece: 0,
            text,
            engine,
            ..
        } = next(&mut socket).await
        else {
            panic!("no piece");
        };
        assert_eq!(text, RecordingRuns::TEXT);
        assert_eq!(engine, "sharplight");
        say(&mut socket, ClientMessage::StreamEnd { id: 1, piece: None }).await;
        assert!(matches!(
            next(&mut socket).await,
            ServerMessage::PieceDone {
                id: 1,
                piece: 1,
                ..
            }
        ));
        assert_eq!(
            next(&mut socket).await,
            ServerMessage::StreamEnded { id: 1 }
        );
        assert_eq!(place.ended(), 1);

        say(
            &mut socket,
            ClientMessage::Run {
                id: 2,
                model: TEXT.to_string(),
                language: None,
            },
        )
        .await;
        audio(&mut socket, AudioKind::Run, 2, 4_000).await;
        assert!(matches!(
            next(&mut socket).await,
            ServerMessage::RunDone { id: 2, .. }
        ));
        say(&mut socket, ClientMessage::Ping { id: 9 }).await;
        assert_eq!(next(&mut socket).await, ServerMessage::Pong { id: 9 });
        // What is no message of the protocol is answered, and the session
        // goes on.
        socket
            .send(Message::text("{\"type\":\"dictate\"}"))
            .await
            .expect("sent");
        assert_eq!(
            next(&mut socket).await,
            ServerMessage::Error {
                code: ErrorCode::UnknownMessage,
                id: None
            }
        );
        let samples: Vec<usize> = runs.runs().iter().map(|(samples, _)| *samples).collect();
        assert_eq!(samples, vec![8_000, 8_000, 4_000]);
    }

    #[tokio::test]
    async fn a_post_processing_runs_over_a_connection_within_the_servers_limit() {
        let queue = Arc::new(PostProcessQueue::new(
            vec![OwnLlm {
                id: LLM.to_string(),
                model: Arc::new(Shouts),
            }],
            None,
            QueueLimits {
                waiting: 2,
                request_bytes: 400,
            },
        ));
        let offer = queue.offer();
        let server = serving(
            &RecordingEngine::default(),
            &RecordingRuns::default(),
            limits(),
            queue,
            400,
        );
        let mut socket = connect(&server, Some(ANNAS_KEY), Some("danywhere.v1"))
            .await
            .expect("a session");
        // The session's hello names what the server post-processes with.
        let ServerMessage::Hello { post_process, .. } = next(&mut socket).await else {
            panic!("no hello");
        };
        assert!(!offer.is_empty());
        assert_eq!(post_process, offer);

        let own = JobModel::Own {
            id: LLM.to_string(),
        };
        let job = |text: &str| Job {
            text: text.to_string(),
            ..Job::default()
        };
        let message = |id, model: &JobModel, text: &str| ClientMessage::PostProcess {
            id,
            model: model.clone(),
            requires: Vec::new(),
            job: job(text),
        };
        say(&mut socket, message(1, &own, "heute ist ein schöner tag")).await;
        let ServerMessage::PostProcessDone { id: 1, result } = next(&mut socket).await else {
            panic!("no text");
        };
        assert_eq!(result.text, "HEUTE IST EIN SCHÖNER TAG");
        say(
            &mut socket,
            ClientMessage::PostProcessWarm {
                id: 2,
                model: own.clone(),
                requires: Vec::new(),
                job: job(""),
            },
        )
        .await;
        assert!(matches!(
            next(&mut socket).await,
            ServerMessage::PostProcessWarmed { id: 2, .. }
        ));

        // A message over the server's limit is answered with its code, and
        // so is a job for a provider, which this server hands nothing to.
        let refused = |id, code| ServerMessage::PostProcessFailed {
            id,
            code,
            reason: None,
            status: None,
            answer: None,
        };
        say(&mut socket, message(3, &own, &"zu lang ".repeat(60))).await;
        assert_eq!(
            next(&mut socket).await,
            refused(3, ErrorCode::RequestTooLarge)
        );
        let elsewhere = JobModel::Forwarded {
            provider: "anthropic".to_string(),
            model: "claude-haiku-5-5".to_string(),
            api_key: Secret::new("sk-ant-secret"),
        };
        say(&mut socket, message(4, &elsewhere, "kurz")).await;
        assert_eq!(next(&mut socket).await, refused(4, ErrorCode::NotForwarded));
        // The session goes on.
        say(&mut socket, ClientMessage::Ping { id: 9 }).await;
        assert_eq!(next(&mut socket).await, ServerMessage::Pong { id: 9 });
    }

    #[test]
    fn a_connection_takes_a_message_twice_as_large_as_a_session_answers() {
        // Without a limit for a piece the library's own limit holds.
        assert_eq!(message_bytes(0, 0), None);
        assert_eq!(message_bytes(0, 262_144), None);
        // A run's audio comes as one message: twice a piece of a minute.
        let audio = 60 * 16_000 * 2 * 2 + 4096;
        assert_eq!(message_bytes(60, 0), Some(audio));
        // A post-processing that is smaller than that changes nothing.
        assert_eq!(message_bytes(60, 262_144), Some(audio));
        // Where it may be larger than the audio, the connection takes
        // twice what the session does, so that the session answers one too
        // large with its code and only far more breaks the connection.
        assert_eq!(message_bytes(1, 262_144), Some(2 * 262_144 + 4096));
    }

    #[tokio::test]
    async fn a_request_without_a_key_or_with_a_wrong_one_opens_no_session() {
        let (server, place, _runs) = server();
        let version = Some("danywhere.v1");
        assert_eq!(
            refusal(connect(&server, None, version).await),
            (401, Some(Refused::Unauthorized))
        );
        assert_eq!(
            refusal(connect(&server, Some("bens-key"), version).await),
            (401, Some(Refused::Unauthorized))
        );
        // The checksum the server holds is no key.
        assert_eq!(
            refusal(connect(&server, Some(&key_sha256(ANNAS_KEY)), version).await),
            (401, Some(Refused::Unauthorized))
        );
        assert!(place.loads().is_empty());
    }

    #[tokio::test]
    async fn a_request_opens_a_session_only_with_a_version_both_speak() {
        let (server, _place, _runs) = server();
        assert_eq!(
            refusal(connect(&server, Some(ANNAS_KEY), Some("danywhere.v9")).await),
            (400, Some(Refused::NoCommonVersion))
        );
        assert_eq!(
            refusal(connect(&server, Some(ANNAS_KEY), None).await),
            (400, Some(Refused::NoCommonVersion))
        );
        // A newer app names what it speaks, the newest first.
        let mut socket = connect(&server, Some(ANNAS_KEY), Some("danywhere.v9, danywhere.v1"))
            .await
            .expect("a session in the version both speak");
        assert!(matches!(
            next(&mut socket).await,
            ServerMessage::Hello {
                protocol: PROTOCOL,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn the_third_session_of_a_key_is_refused_until_one_of_them_ends() {
        let (server, _place, _runs) = server();
        let first = session(&server).await;
        let _second = session(&server).await;
        assert_eq!(
            refusal(connect(&server, Some(ANNAS_KEY), Some("danywhere.v1")).await),
            (429, Some(Refused::TooManySessions))
        );
        drop(first);
        // Its place is free once the server has seen the connection end.
        let mut tries = 0;
        let third = loop {
            match connect(&server, Some(ANNAS_KEY), Some("danywhere.v1")).await {
                Ok(socket) => break socket,
                Err(_) if tries < 200 => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                Err(error) => panic!("the place never became free: {error}"),
            }
        };
        drop(third);
    }

    #[tokio::test]
    async fn when_the_connection_breaks_the_sessions_stream_ends_in_the_engine() {
        let (server, place, _runs) = server();
        let mut socket = session(&server).await;
        say(
            &mut socket,
            ClientMessage::StreamBegin {
                id: 1,
                preview_model: Some(LIVE.to_string()),
                text_model: None,
                language: None,
            },
        )
        .await;
        assert!(matches!(
            next(&mut socket).await,
            ServerMessage::StreamBegun { id: 1, .. }
        ));
        assert_eq!(place.ended(), 0);
        // No goodbye: the pipes are just gone.
        drop(socket);
        until("the stream to end in the engine", || place.ended() == 1).await;
        // Its place is free for the next session.
        let mut again = session(&server).await;
        say(
            &mut again,
            ClientMessage::StreamBegin {
                id: 1,
                preview_model: Some(LIVE.to_string()),
                text_model: None,
                language: None,
            },
        )
        .await;
        assert_eq!(
            next(&mut again).await,
            ServerMessage::StreamBegun {
                id: 1,
                preview: true
            }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_that_says_nothing_is_told_so_and_closed() {
        let place = RecordingEngine::default();
        let runs = RecordingRuns::default();
        let brief = Limits {
            idle_seconds: 2,
            ..limits()
        };
        let server = server_with(&place, &runs, brief);
        let mut socket = session(&server).await;
        assert_eq!(
            next(&mut socket).await,
            ServerMessage::Error {
                code: ErrorCode::Idle,
                id: None
            }
        );
        // Then the server closes the connection.
        let closed = timeout(WAIT, socket.next()).await.expect("in time");
        assert!(
            matches!(closed, None | Some(Ok(Message::Close(_))) | Some(Err(_))),
            "{closed:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_connection_that_died_in_a_stream_gives_its_place_back() {
        let place = RecordingEngine::default();
        let runs = RecordingRuns::default();
        let brief = Limits {
            idle_seconds: 2,
            ..limits()
        };
        let server = server_with(&place, &runs, brief);
        let mut socket = session(&server).await;
        say(
            &mut socket,
            ClientMessage::StreamBegin {
                id: 1,
                preview_model: Some(LIVE.to_string()),
                text_model: None,
                language: None,
            },
        )
        .await;
        assert_eq!(
            next(&mut socket).await,
            ServerMessage::StreamBegun {
                id: 1,
                preview: true
            }
        );
        // From here the app says nothing and never closes, as behind a
        // network that dropped. The server ends the session by itself …
        until("the stream's end", || place.ended() == 1).await;
        // … and the place is another session's.
        let mut again = session(&server).await;
        say(
            &mut again,
            ClientMessage::StreamBegin {
                id: 1,
                preview_model: Some(LIVE.to_string()),
                text_model: None,
                language: None,
            },
        )
        .await;
        assert_eq!(
            next(&mut again).await,
            ServerMessage::StreamBegun {
                id: 1,
                preview: true
            }
        );
        drop(socket);
    }

    /// Dials `server` over two pipes in memory, as the app's link dials a
    /// socket.
    struct InMemory(Arc<Server>);

    impl Dial for InMemory {
        fn dial(&self, _host: &str, _port: u16) -> Dialing {
            let (ours, theirs) = tokio::io::duplex(1 << 16);
            let serving = Arc::clone(&self.0);
            tokio::spawn(async move { serving.serve(theirs).await });
            Box::pin(async move { Ok(Box::new(ours) as BoxedWire) })
        }
    }

    /// The app's client (`danywhere_transcription::server_client`) with
    /// `server` set, under `key`.
    fn app(server: &Arc<Server>, key: &str) -> ServerClient {
        let (client, link) = ServerClient::new(Arc::new(InMemory(Arc::clone(server))));
        tokio::spawn(link);
        client.set_target(Some(Target {
            address: "ws://server.test:8443".to_string(),
            key: key.to_string(),
        }));
        client
    }

    #[tokio::test(start_paused = true)]
    async fn the_apps_client_gets_a_recordings_words_from_this_server() {
        let (server, place, _runs) = server();
        let client = app(&server, ANNAS_KEY);
        until("the session", || client.offer().is_some()).await;
        let offer = client.offer().expect("a session");
        assert!(offer.contains(&OfferedModel {
            id: LIVE.to_string(),
            live: true,
            whole: false
        }));
        assert!(offer.contains(&OfferedModel {
            id: TEXT.to_string(),
            live: false,
            whole: true
        }));

        let got = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = {
            let got = Arc::clone(&got);
            Box::new(move |update: StreamUpdate| got.lock().unwrap().push(update))
        };
        let german = StreamRequest {
            language: Some("de".to_string()),
        };
        let mut stream = client
            .streams(LIVE)
            .begin_stream(&german, sink)
            .expect("a stream");
        stream.feed(&[0.25; 512]);
        stream.feed(&[0.25; 256]);
        until("the audio", || place.samples() == 768).await;
        assert_eq!(place.requests(), vec![german]);
        assert!(place.report(StreamUpdate::Partial("Heu".to_string())));
        assert!(place.report(StreamUpdate::Final("Heute".to_string())));
        until("the words", || got.lock().unwrap().len() == 2).await;
        assert_eq!(
            *got.lock().unwrap(),
            vec![
                StreamUpdate::Partial("Heu".to_string()),
                StreamUpdate::Final("Heute".to_string())
            ]
        );
        // The recording's end frees the place, and the session stays for
        // the next one for as long as the app sends its signs of life.
        drop(stream);
        until("the stream's end", || place.ended() == 1).await;
        tokio::time::sleep(Duration::from_secs(300)).await;
        assert!(matches!(client.state(), LinkState::Connected(_)));
    }

    #[tokio::test(start_paused = true)]
    async fn the_apps_client_is_told_that_its_key_is_none_of_the_servers() {
        let (server, _place, _runs) = server();
        let client = app(&server, "nobodys-key");
        until("the answer", || {
            client.state() == LinkState::Down(Down::Refused(Refused::Unauthorized))
        })
        .await;
        assert_eq!(client.offer(), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_connection_that_never_asks_for_a_session_is_let_go() {
        let (server, _place, _runs) = server();
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let serving = tokio::spawn(async move { server.serve(theirs).await });
        // Whoever connected sends nothing and keeps the connection open.
        let ended = timeout(Duration::from_secs(120), serving).await;
        assert!(
            ended.is_ok(),
            "the server still waits for a request after two minutes"
        );
        drop(ours);
    }
}

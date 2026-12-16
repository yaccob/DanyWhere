//! A DanyWhere server for the client's tests: in memory, on the test's
//! clock. Every connection the client dials runs over a line the test can
//! slow down or stall (nothing passes, nothing closes: a network that
//! dropped), and ends at a guest the test tells what to say.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use danywhere_core::server_protocol::{
    AudioHead, ClientMessage, Limits, OfferedLlm, OfferedModel, PostProcessOffer, Refused,
    ServerMessage, PROTOCOL, REFUSED_HEADER, SUBPROTOCOL_V1,
};
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, ReadHalf, WriteHalf};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{accept_hdr_async, WebSocketStream};

use super::link::Command;
use super::wire::{BoxedWire, Dial, Dialing, Target};
use super::{Hello, LinkState, ServerClient, Shared, Status};

/// How long a test waits, on its own clock, before it gives up.
pub const WAIT: Duration = Duration::from_secs(60);

/// What a test does to the lines between the client and its servers.
#[derive(Default)]
pub struct Line {
    /// Nothing passes any more, in either direction, and nothing closes.
    stalled: AtomicBool,
    /// The app's bytes pass in steps: so many bytes, then a pause.
    slow: Mutex<Option<(usize, Duration)>>,
    /// Nothing answers at the address.
    unreachable: AtomicBool,
}

impl Line {
    pub fn stall(&self) {
        self.stalled.store(true, Ordering::SeqCst);
    }

    pub fn slow(&self, bytes: usize, pause: Duration) {
        *self.slow.lock().unwrap() = Some((bytes, pause));
    }

    pub fn unreachable(&self, unreachable: bool) {
        self.unreachable.store(unreachable, Ordering::SeqCst);
    }

    fn stalled(&self) -> bool {
        self.stalled.load(Ordering::SeqCst)
    }
}

/// Carries bytes one way over `line`; `throttled`: at the line's pace.
async fn carry(
    mut from: ReadHalf<DuplexStream>,
    mut to: WriteHalf<DuplexStream>,
    line: Arc<Line>,
    throttled: bool,
) {
    let mut buffer = vec![0u8; 4096];
    loop {
        if line.stalled() {
            tokio::time::sleep(Duration::from_millis(20)).await;
            continue;
        }
        let step = if throttled {
            *line.slow.lock().unwrap()
        } else {
            None
        };
        let most = step.map_or(buffer.len(), |(bytes, _)| bytes.min(buffer.len()));
        let read = match from.read(&mut buffer[..most]).await {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        // What was under way when the line stalled is lost.
        if line.stalled() {
            continue;
        }
        if to.write_all(&buffer[..read]).await.is_err() {
            break;
        }
        if let Some((_, pause)) = step {
            tokio::time::sleep(pause).await;
        }
    }
}

/// Dials in memory: each dial is a new line to whoever takes the next
/// arrival.
pub struct MemoryDial {
    arrivals: UnboundedSender<DuplexStream>,
    dials: AtomicUsize,
    asked: Mutex<Vec<(String, u16)>>,
    /// The line every dial from now on runs over.
    line: Mutex<Arc<Line>>,
    /// The far ends of the dials over a stalled line.
    lost: Mutex<Vec<DuplexStream>>,
}

impl MemoryDial {
    pub fn new() -> (Arc<Self>, Arrivals) {
        let (arrivals, taken) = unbounded_channel();
        (
            Arc::new(Self {
                arrivals,
                dials: AtomicUsize::new(0),
                asked: Mutex::default(),
                line: Mutex::default(),
                lost: Mutex::default(),
            }),
            Arrivals(taken),
        )
    }

    /// How often the client dialled.
    pub fn dials(&self) -> usize {
        self.dials.load(Ordering::SeqCst)
    }

    /// The host and port of every dial, in order.
    pub fn asked(&self) -> Vec<(String, u16)> {
        self.asked.lock().unwrap().clone()
    }

    /// The line of the dials so far and of those to come.
    pub fn line(&self) -> Arc<Line> {
        Arc::clone(&self.line.lock().unwrap())
    }

    /// From now on a dial gets a line of its own, as after a network came
    /// back: what was done to the old line stays with the old connections.
    pub fn new_line(&self) -> Arc<Line> {
        let line = Arc::new(Line::default());
        *self.line.lock().unwrap() = Arc::clone(&line);
        line
    }
}

impl Dial for MemoryDial {
    fn dial(&self, host: &str, port: u16) -> Dialing {
        self.dials.fetch_add(1, Ordering::SeqCst);
        self.asked.lock().unwrap().push((host.to_string(), port));
        let line = self.line();
        if line.unreachable.load(Ordering::SeqCst) {
            return Box::pin(async {
                Err(std::io::Error::from(std::io::ErrorKind::ConnectionRefused))
            });
        }
        // A small buffer on the app's side, so that a large message waits
        // for the line as it would for a network.
        let (ours, near) = tokio::io::duplex(1024);
        let (far, theirs) = tokio::io::duplex(1 << 16);
        let (near_read, near_write) = tokio::io::split(near);
        let (far_read, far_write) = tokio::io::split(far);
        // Over a line that stalled already nothing arrives anywhere: the
        // far end stays open and nobody gets it.
        if line.stalled() {
            self.lost.lock().unwrap().push(theirs);
        } else {
            let _ = self.arrivals.send(theirs);
        }
        tokio::spawn(carry(near_read, far_write, Arc::clone(&line), true));
        tokio::spawn(carry(far_read, near_write, line, false));
        Box::pin(async move { Ok(Box::new(ours) as BoxedWire) })
    }
}

/// The connections the client dialled, in order.
pub struct Arrivals(UnboundedReceiver<DuplexStream>);

/// What the app said to a guest, its signs of life left out.
// A message with a post-processing's job is far larger than the rest; a
// test's handful of them needs no box.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, PartialEq)]
pub enum Said {
    Text(ClientMessage),
    /// A binary message: its head and how many samples follow it.
    Audio(AudioHead, usize),
    /// The connection ended.
    Closed,
}

enum Tell {
    Say(ServerMessage),
    /// A text message as it is, as a server of another build words it.
    Text(String),
    /// Answers no sign of life any more.
    Mute,
    Close,
}

/// A server's side of one connection. It answers the app's signs of life by
/// itself.
pub struct Guest {
    /// The request's `Authorization`.
    pub key: Option<String>,
    /// The request's `Sec-WebSocket-Protocol`.
    pub versions: Option<String>,
    said: UnboundedReceiver<Said>,
    tell: UnboundedSender<Tell>,
    pings: Arc<AtomicUsize>,
}

impl Arrivals {
    /// The next connection as it arrives, nothing answered.
    pub async fn raw(&mut self) -> DuplexStream {
        tokio::time::timeout(WAIT, self.0.recv())
            .await
            .expect("a dial in time")
            .expect("the dial is there")
    }

    /// Lets the next connection in and says `hello` with `models`, as a
    /// server that post-processes nothing.
    pub async fn accept(&mut self, models: Vec<OfferedModel>) -> Guest {
        self.accept_offering(models, PostProcessOffer::default())
            .await
    }

    /// Lets the next connection in and says `hello` with `models` and what
    /// the server post-processes with.
    pub async fn accept_offering(
        &mut self,
        models: Vec<OfferedModel>,
        post_process: PostProcessOffer,
    ) -> Guest {
        let mut guest = self.accept_silent().await;
        guest.say(ServerMessage::Hello {
            protocol: PROTOCOL,
            server: "testserver".to_string(),
            version: "0.0.0".to_string(),
            models,
            limits: Limits::default(),
            post_process,
        });
        guest
    }

    /// Lets the next connection in and says nothing yet.
    pub async fn accept_silent(&mut self) -> Guest {
        let stream = self.raw().await;
        let mut key = None;
        let mut versions = None;
        // The type is tungstenite's: its callback refuses with a response.
        #[allow(clippy::result_large_err)]
        let admit = |request: &Request, mut response: Response| {
            let header = |name: &str| {
                request
                    .headers()
                    .get(name)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string)
            };
            key = header("authorization");
            versions = header("sec-websocket-protocol");
            response.headers_mut().insert(
                "sec-websocket-protocol",
                HeaderValue::from_static(SUBPROTOCOL_V1),
            );
            Ok(response)
        };
        let socket = accept_hdr_async(stream, admit)
            .await
            .expect("the client's request");
        let (said_tx, said) = unbounded_channel();
        let (tell, told) = unbounded_channel();
        let pings = Arc::new(AtomicUsize::new(0));
        tokio::spawn(serve(socket, said_tx, told, Arc::clone(&pings)));
        Guest {
            key,
            versions,
            said,
            tell,
            pings,
        }
    }

    /// Answers the next connection's request with `refused`.
    pub async fn refuse(&mut self, refused: Refused) {
        let stream = self.raw().await;
        // The type is tungstenite's: its callback refuses with a response.
        #[allow(clippy::result_large_err)]
        let deny = |_: &Request, _: Response| {
            let mut response = ErrorResponse::new(None);
            *response.status_mut() =
                StatusCode::from_u16(refused.status()).unwrap_or(StatusCode::BAD_REQUEST);
            response
                .headers_mut()
                .insert(REFUSED_HEADER, HeaderValue::from_static(refused.as_str()));
            Err(response)
        };
        assert!(accept_hdr_async(stream, deny).await.is_err());
    }
}

/// One guest's connection: the app's messages out to the test, the test's
/// into the connection.
async fn serve(
    mut socket: WebSocketStream<DuplexStream>,
    said: UnboundedSender<Said>,
    mut told: UnboundedReceiver<Tell>,
    pings: Arc<AtomicUsize>,
) {
    let mut muted = false;
    loop {
        tokio::select! {
            incoming = socket.next() => match incoming {
                Some(Ok(Message::Text(text))) => {
                    match ClientMessage::parse(text.as_str()).expect("a message of the protocol") {
                        ClientMessage::Ping { id } => {
                            pings.fetch_add(1, Ordering::SeqCst);
                            if !muted {
                                let pong = ServerMessage::Pong { id }.to_json();
                                if socket.send(Message::text(pong)).await.is_err() {
                                    break;
                                }
                            }
                        }
                        message => {
                            let _ = said.send(Said::Text(message));
                        }
                    }
                }
                Some(Ok(Message::Binary(bytes))) => {
                    let (head, samples) = AudioHead::parse(&bytes).expect("an audio message");
                    let _ = said.send(Said::Audio(head, samples.len() / 2));
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
            tell = told.recv() => match tell {
                Some(Tell::Say(message)) => {
                    if socket.send(Message::text(message.to_json())).await.is_err() {
                        break;
                    }
                }
                Some(Tell::Text(text)) => {
                    if socket.send(Message::text(text)).await.is_err() {
                        break;
                    }
                }
                Some(Tell::Mute) => muted = true,
                Some(Tell::Close) | None => {
                    let _ = socket.close(None).await;
                    break;
                }
            }
        }
    }
    let _ = said.send(Said::Closed);
}

impl Guest {
    pub fn say(&mut self, message: ServerMessage) {
        let _ = self.tell.send(Tell::Say(message));
    }

    /// Says `text` as it is: a message as a server of another build words
    /// it.
    pub fn say_text(&mut self, text: &str) {
        let _ = self.tell.send(Tell::Text(text.to_string()));
    }

    /// From now on the guest reads and answers nothing: a server that hangs.
    pub fn mute(&mut self) {
        let _ = self.tell.send(Tell::Mute);
    }

    /// Closes the connection, as a server that ends does.
    pub fn close(&mut self) {
        let _ = self.tell.send(Tell::Close);
    }

    /// What the app said next, its signs of life left out.
    pub async fn next(&mut self) -> Said {
        tokio::time::timeout(WAIT, self.said.recv())
            .await
            .expect("a message in time")
            .unwrap_or(Said::Closed)
    }

    /// What the app has said by now and nobody took.
    pub fn so_far(&mut self) -> Vec<Said> {
        let mut said = Vec::new();
        while let Ok(next) = self.said.try_recv() {
            said.push(next);
        }
        said
    }

    /// How many signs of life the app sent.
    pub fn pings(&self) -> usize {
        self.pings.load(Ordering::SeqCst)
    }
}

/// The model the test server shows words with.
pub const PREVIEW: &str = "nemotron-3.5-asr-streaming-0.6b";
/// The model the test server writes text with.
pub const TEXT: &str = "parakeet-ultra";

/// What the test server offers.
pub fn offer() -> Vec<OfferedModel> {
    vec![
        OfferedModel {
            id: PREVIEW.to_string(),
            live: true,
            whole: false,
        },
        OfferedModel {
            id: TEXT.to_string(),
            live: false,
            whole: true,
        },
    ]
}

/// The model of its own the test server post-processes with.
pub const LLM: &str = "gemma-4-12b";

/// What the test server post-processes with, where it does: a model of its
/// own, and two providers it hands a job on to.
pub fn llm_offer() -> PostProcessOffer {
    PostProcessOffer {
        models: vec![OfferedLlm {
            id: LLM.to_string(),
        }],
        forwards: vec!["anthropic".to_string(), "openai".to_string()],
        queue: 8,
        request_bytes: 262_144,
        knows: PostProcessOffer::known_requirements(),
    }
}

/// A server at `address`, with a key.
pub fn target(address: &str) -> Option<Target> {
    Some(Target {
        address: address.to_string(),
        key: "annas-key".to_string(),
    })
}

/// A client whose link runs on the test's runtime, with no server set.
pub fn client() -> (ServerClient, Arc<MemoryDial>, Arrivals) {
    let (dial, arrivals) = MemoryDial::new();
    let (client, link) = ServerClient::new(dial.clone());
    tokio::spawn(link);
    (client, dial, arrivals)
}

/// What a server that offers [`offer`] and post-processes with
/// `post_process` said of itself.
pub fn hello(post_process: PostProcessOffer) -> Hello {
    Hello {
        server: "testserver".to_string(),
        version: "0.0.0".to_string(),
        models: offer(),
        limits: Limits::default(),
        post_process,
    }
}

/// The link of a client the test plays itself: the commands the client
/// hands its link, and where the client is told the link stands.
pub struct LinkByHand {
    pub taken: UnboundedReceiver<Command>,
    told: tokio::sync::watch::Sender<Status>,
}

impl LinkByHand {
    /// The link stands at `state`, in its first session or after it.
    pub fn stands(&self, state: LinkState) {
        self.told.send_replace(Status {
            state,
            failures: 0,
            sessions: 1,
        });
    }

    /// A session is open: the link's `number`-th.
    pub fn opens(&self, number: u64, hello: Hello) {
        self.told.send_replace(Status {
            state: LinkState::Connected(hello),
            failures: 0,
            sessions: number,
        });
    }
}

/// A client whose link the test plays itself, standing at `state`. For
/// what the real link does only in a moment no test can hit on purpose: a
/// command that reaches it just after its session went, while the client
/// still saw the session open.
pub fn by_hand(state: LinkState) -> (ServerClient, LinkByHand) {
    let (commands, taken) = unbounded_channel();
    let (told, status) = tokio::sync::watch::channel(Status {
        state,
        failures: 0,
        sessions: 1,
    });
    let client = ServerClient(Arc::new(Shared {
        commands,
        status,
        next_id: std::sync::atomic::AtomicU32::new(1),
        tasks: tokio::runtime::Handle::current(),
    }));
    (client, LinkByHand { taken, told })
}

/// A client with a session open to a server that offers [`offer`] and
/// post-processes nothing.
pub async fn connected() -> (ServerClient, Arc<MemoryDial>, Arrivals, Guest) {
    connected_offering(PostProcessOffer::default()).await
}

/// A client with a session open to a server that offers [`offer`] and
/// post-processes with `post_process`.
pub async fn connected_offering(
    post_process: PostProcessOffer,
) -> (ServerClient, Arc<MemoryDial>, Arrivals, Guest) {
    let (client, dial, mut arrivals) = client();
    client.set_target(target("ws://server.test:8443"));
    let guest = arrivals.accept_offering(offer(), post_process).await;
    until("the session", || {
        matches!(client.state(), LinkState::Connected(_))
    })
    .await;
    (client, dial, arrivals, guest)
}

/// Waits, on the test's clock, until `holds` does.
pub async fn until(what: &str, mut holds: impl FnMut() -> bool) {
    let waited = tokio::time::timeout(WAIT, async {
        while !holds() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "waited in vain for: {what}");
}

//! DanyWhere: the app's side of a DanyWhere server
//! (`danywhere_core::server_protocol`, `danywhere_core::speech_server`).
//!
//! With a server set ([`ServerClient::set_target`]) the app holds one
//! session with it, open before any dictation, so that making the connection
//! costs no dictation its first words. The session's task ([`link`]) keeps
//! it open with signs of life, takes a connection that says nothing for two
//! seconds as dead although it never closed, and dials again.
//!
//! On that session:
//!
//! - [`ServerStreams`] is the core's `SpeechEngine`: a recording's audio goes
//!   to the server as it comes, and the words the server's model hears come
//!   back for the live preview. Nothing in it waits for the server.
//! - [`ServerRuns`] is the core's `RunEngine`: a whole recording or a piece
//!   of a long one goes to the server and its text comes back. A run whose
//!   connection is lost is sent again once in a new session, and gives up
//!   three seconds after the loss: then this computer runs the same audio.
//! - [`ServerClient`] itself is the core's `ServerPostProcess`
//!   (`post_process`): a post-processing's job goes to the server once and
//!   its answer comes back. A job without a session, or whose session ends
//!   first, is lost and never sent again: it would run, and with a provider
//!   behind the server cost, twice.
//!
//! Without a server set nothing here dials, and every engine says that it
//! has nothing: the app is what it was.
//!
//! **A thread and a runtime of the client's own** ([`ServerClient::start`]).
//! The session's task and the tasks that wait for it on a run's behalf run
//! there, not on the app's runtime. The app transcribes a recording in a
//! task of its runtime and keeps that task's thread until the text is there;
//! a task woken or started from such a thread is kept for that thread by
//! tokio (its LIFO slot, which no other thread takes from), and would wait
//! behind the very wait that needs it. On a thread of its own the session
//! goes on whatever the app's threads wait for.

#[cfg(test)]
mod fake;
mod link;
mod post_process;
mod runs;
#[cfg(test)]
mod short_hold_tests;
pub mod wire;

use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use danywhere_core::server_protocol::{
    audio_message, AudioHead, AudioKind, Limits, OfferedModel, OpId, PostProcessOffer, Refused,
};
use danywhere_core::speech_engine::{
    Rewarm, SpeechEngine, SpeechStream, StreamRequest, StreamSink,
};
use danywhere_core::speech_server::{offers_live, ServerDown, ServerLink};
use log::error;
use serde::Serialize;
use specta::Type;
use tokio::runtime::Handle;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use tokio::sync::watch;

use link::Command;
pub use runs::ServerRuns;
pub use wire::{Dial, Down, Target, TcpDial};

/// So many attempts to open a session in a row must fail before the link
/// says that it keeps failing.
const FAILING_AFTER: u32 = 3;

/// What a server said of itself when the session opened.
#[derive(Debug, Clone, PartialEq)]
pub struct Hello {
    /// The server's name, as its operator set it.
    pub server: String,
    /// The server's build.
    pub version: String,
    pub models: Vec<OfferedModel>,
    pub limits: Limits,
    /// What it post-processes with; empty for a server that does none, and
    /// for one of a build before the post-processing.
    pub post_process: PostProcessOffer,
}

/// Where the link to the server stands.
#[derive(Debug, Clone, PartialEq)]
pub enum LinkState {
    /// No server is set.
    Off,
    /// The first connection to the server set is being made.
    Connecting,
    /// A session is open.
    Connected(Hello),
    /// No session is open, and the link tries again.
    Down(Down),
}

impl LinkState {
    /// Why no session is open, as the core's rules ask it
    /// (`danywhere_core::speech_server::ServerLink::down`): `None` while one
    /// is, while the first connection is being made, and while no server is
    /// set.
    pub fn server_down(&self) -> Option<ServerDown> {
        use danywhere_core::server_protocol::Refused;
        let LinkState::Down(down) = self else {
            return None;
        };
        Some(match down {
            Down::Unreachable | Down::Invalid | Down::NotAServer => ServerDown::Unreachable,
            Down::Busy => ServerDown::Busy,
            Down::Refused(Refused::Unauthorized) => ServerDown::Unauthorized,
            Down::Refused(Refused::NoCommonVersion | Refused::TooManySessions) => {
                ServerDown::Refused
            }
        })
    }
}

/// Where the link to the DanyWhere server stands, for the settings to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ServerStatus {
    /// No server is set.
    Off,
    /// The first connection to the server set is being made.
    Connecting,
    /// A session is open.
    Connected,
    /// Nothing answers at the address; the link tries again.
    Unreachable,
    /// The server doesn't know the access key.
    UnknownKey,
    /// The access key has as many sessions open as it may have.
    TooManySessions,
    /// The server speaks no version of the protocol this app speaks.
    OtherVersion,
    /// The address is none, or the key can't be sent as one.
    InvalidAddress,
    /// Something answers at the address that is no DanyWhere server.
    NotAServer,
    /// The server is there and busy; the link asks again.
    Busy,
}

/// What the settings say of the DanyWhere server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ServerState {
    pub status: ServerStatus,
    /// The server's name, as its operator set it; `None` without a session.
    pub server: Option<String>,
    /// The server's build; `None` without a session.
    pub version: Option<String>,
    /// The models the server shows a recording's words with, by their ids in
    /// the catalog.
    pub live_models: Vec<String>,
    /// The models the server writes text with, by their ids in the catalog.
    pub text_models: Vec<String>,
    /// The server's own models that post-process, by their ids in its
    /// offer; empty without a session.
    pub post_process_models: Vec<String>,
    /// The providers the server hands a post-processing on to, by their
    /// ids; empty without a session.
    pub post_process_forwards: Vec<String>,
    /// Which of the server's models writes and shows which language, as far
    /// as it lists them: a Sharplight server's file beside its API, or the
    /// app's own map; `None` for a DanyWhere server and without a link.
    pub speech_models: Option<danywhere_core::speech_model_map::SpeechModelMap>,
    /// Why no dictation goes to the server now, as a dictation's notice and
    /// the tray's line name it (`server_dictation::why`), which the app
    /// fills in with what it asks the server with; `None` while the link
    /// is connecting or off, and while it is connected (why the server
    /// refused a dictation's piece is that dictation's alone,
    /// `ServerLink::refused_piece`).
    pub reason: Option<danywhere_core::server_dictation::ServerNeeded>,
}

impl ServerState {
    /// What the settings say while the link stands at `state`.
    pub fn of(state: &LinkState) -> Self {
        let status = match state {
            LinkState::Off => ServerStatus::Off,
            LinkState::Connecting => ServerStatus::Connecting,
            LinkState::Connected(_) => ServerStatus::Connected,
            LinkState::Down(Down::Unreachable) => ServerStatus::Unreachable,
            LinkState::Down(Down::Refused(Refused::Unauthorized)) => ServerStatus::UnknownKey,
            LinkState::Down(Down::Refused(Refused::TooManySessions)) => {
                ServerStatus::TooManySessions
            }
            LinkState::Down(Down::Refused(Refused::NoCommonVersion)) => ServerStatus::OtherVersion,
            LinkState::Down(Down::Invalid) => ServerStatus::InvalidAddress,
            LinkState::Down(Down::NotAServer) => ServerStatus::NotAServer,
            LinkState::Down(Down::Busy) => ServerStatus::Busy,
        };
        let hello = match state {
            LinkState::Connected(hello) => Some(hello),
            _ => None,
        };
        let models = |offered: fn(&OfferedModel) -> bool| -> Vec<String> {
            hello
                .into_iter()
                .flat_map(|hello| hello.models.iter())
                .filter(|model| offered(model))
                .map(|model| model.id.clone())
                .collect()
        };
        Self {
            status,
            server: hello.map(|hello| hello.server.clone()),
            version: hello.map(|hello| hello.version.clone()),
            live_models: models(|model| model.live),
            text_models: models(|model| model.whole),
            post_process_models: hello
                .into_iter()
                .flat_map(|hello| hello.post_process.models.iter())
                .map(|model| model.id.clone())
                .collect(),
            post_process_forwards: hello
                .map(|hello| hello.post_process.forwards.clone())
                .unwrap_or_default(),
            speech_models: None,
            reason: None,
        }
    }
}

/// The link's state and how its attempts went.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Status {
    pub state: LinkState,
    /// The attempts to open a session that failed in a row.
    pub failures: u32,
    /// The sessions opened so far: the number of the one that is open.
    pub sessions: u64,
}

struct Shared {
    commands: UnboundedSender<Command>,
    status: watch::Receiver<Status>,
    /// The number of the next operation; a number is used once.
    next_id: AtomicU32,
    /// Where the tasks run that wait for the link on behalf of a thread
    /// (`runs`): the client's own runtime, where it has one.
    tasks: Handle,
}

/// The app's link to a DanyWhere server. Cheap to clone; every clone is the
/// same link.
#[derive(Clone)]
pub struct ServerClient(Arc<Shared>);

impl ServerClient {
    /// The client and its link's task, which runs until every clone of the
    /// client is dropped, for whoever runs the task themselves (the tests,
    /// on their own clock). It reaches servers over `dial`; what waits for
    /// the link on a thread's behalf runs on the app's runtime.
    pub fn new(dial: Arc<dyn Dial>) -> (Self, impl Future<Output = ()> + Send + 'static) {
        Self::with_tasks(dial, danywhere_core::runtime::handle())
    }

    /// [`new`](Self::new), with the tasks that wait for the link on `tasks`.
    fn with_tasks(
        dial: Arc<dyn Dial>,
        tasks: Handle,
    ) -> (Self, impl Future<Output = ()> + Send + 'static) {
        let (commands, taken) = unbounded_channel();
        let (told, status) = watch::channel(Status {
            state: LinkState::Off,
            failures: 0,
            sessions: 0,
        });
        let client = Self(Arc::new(Shared {
            commands,
            status,
            next_id: AtomicU32::new(1),
            tasks,
        }));
        (client, link::run(dial, taken, told))
    }

    /// The client as the app runs it: its link, and the tasks that wait for
    /// the link, on a thread and a runtime of the client's own (see the
    /// module's head for why), for as long as a clone of the client lives.
    /// Where the system gives no thread or runtime, they run on the app's
    /// runtime, as well as that goes.
    pub fn start(dial: Arc<dyn Dial>) -> Self {
        let own = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        let runtime = match own {
            Ok(runtime) => runtime,
            Err(error) => {
                error!("The DanyWhere server's link gets no runtime of its own ({error})");
                let (client, link) = Self::new(dial);
                danywhere_core::runtime::spawn(link);
                return client;
            }
        };
        let (client, link) = Self::with_tasks(dial, runtime.handle().clone());
        // The thread ends with the link, once every clone of the client is
        // dropped; the runtime and what still waits on it go with it.
        let thread = std::thread::Builder::new()
            .name("danywhere-server-link".to_string())
            .spawn(move || runtime.block_on(link));
        if let Err(error) = thread {
            // Nothing runs the link: no session will open, and the app goes
            // on as without a server.
            error!("The DanyWhere server's link gets no thread of its own ({error})");
        }
        client
    }

    /// Names the server to hold a session with, or with `None` that there is
    /// none: a session that is open ends.
    pub fn set_target(&self, target: Option<Target>) {
        let _ = self.0.commands.send(Command::Target(target));
    }

    /// What the settings say of the server now.
    pub fn settings_state(&self) -> ServerState {
        ServerState::of(&self.state())
    }

    /// Where the link stands now.
    pub fn state(&self) -> LinkState {
        self.0.status.borrow().state.clone()
    }

    /// Calls `told` each time a session opens from now on, on the app's
    /// runtime, for as long as the link runs.
    pub fn when_session_opens(&self, told: impl Fn() + Send + 'static) {
        danywhere_core::runtime::spawn(each_session(self.0.status.clone(), told));
    }

    /// Calls `told` each time the link's state changes from now on (a server
    /// is set or taken away, a session opens or is lost, the reason there is
    /// none changes), on the app's runtime, for as long as the link runs:
    /// for what shows the state without asking again and again, as the
    /// tray's menu does.
    pub fn when_state_changes(&self, told: impl Fn() + Send + 'static) {
        danywhere_core::runtime::spawn(each_state(self.0.status.clone(), told));
    }

    /// Whether the link keeps failing to open a session.
    pub fn failing(&self) -> bool {
        self.0.status.borrow().failures >= FAILING_AFTER
    }

    /// The server's streams with its model `model` (its id in the catalog),
    /// as the core's `SpeechEngine`.
    pub fn streams(&self, model: &str) -> ServerStreams {
        ServerStreams {
            client: self.clone(),
            model: model.to_string(),
        }
    }

    fn next_id(&self) -> OpId {
        self.0.next_id.fetch_add(1, Ordering::Relaxed)
    }
}

/// Calls `told` each time `status` says that the link's state is another
/// one, until the link's task ends. An attempt that fails as the one before
/// it did changes no state, and tells nothing.
async fn each_state(mut status: watch::Receiver<Status>, told: impl Fn()) {
    let mut seen = status.borrow_and_update().state.clone();
    while status.changed().await.is_ok() {
        let now = status.borrow_and_update().state.clone();
        if now != seen {
            seen = now;
            told();
        }
    }
}

/// Calls `told` each time `status` says that a session opened, until the
/// link's task ends.
async fn each_session(mut status: watch::Receiver<Status>, told: impl Fn()) {
    let mut seen = status.borrow_and_update().sessions;
    while status.changed().await.is_ok() {
        let now = status.borrow_and_update().sessions;
        if now != seen {
            seen = now;
            told();
        }
    }
}

impl ServerLink for ServerClient {
    fn wanted(&self) -> bool {
        self.state() != LinkState::Off
    }

    fn offer(&self) -> Option<Vec<OfferedModel>> {
        match &self.0.status.borrow().state {
            LinkState::Connected(hello) => Some(hello.models.clone()),
            _ => None,
        }
    }

    fn name(&self) -> Option<String> {
        match &self.0.status.borrow().state {
            LinkState::Connected(hello) => Some(hello.server.clone()),
            _ => None,
        }
    }

    fn down(&self) -> Option<ServerDown> {
        self.0.status.borrow().state.server_down()
    }
}

/// A server's streams with one of its models: a recording's words while it
/// runs.
pub struct ServerStreams {
    client: ServerClient,
    /// The model's id in the catalog, as the server offers it.
    model: String,
}

impl SpeechEngine for ServerStreams {
    /// The server holds its models itself: there is nothing to load, only a
    /// server to be set.
    fn load(&self, _model: &Path) -> bool {
        self.client.state() != LinkState::Off
    }

    fn begin_stream(
        &self,
        request: &StreamRequest,
        updates: StreamSink,
    ) -> Option<Box<dyn SpeechStream>> {
        if !offers_live(&self.client, &self.model) {
            return None;
        }
        let id = self.client.next_id();
        let commands = self.client.0.commands.clone();
        commands
            .send(Command::Begin {
                id,
                model: self.model.clone(),
                language: request.language.clone(),
                updates,
            })
            .ok()?;
        Some(Box::new(ServerStream { id, commands }))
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

/// One stream on the server. Dropping it drops the stream there.
struct ServerStream {
    id: OpId,
    commands: UnboundedSender<Command>,
}

impl SpeechStream for ServerStream {
    fn feed(&mut self, pcm: &[f32]) {
        let head = AudioHead {
            kind: AudioKind::Stream,
            id: self.id,
        };
        // Into the link's queue: never waits for the connection.
        let _ = self.commands.send(Command::Audio {
            id: self.id,
            message: audio_message(head, pcm),
        });
    }
}

impl Drop for ServerStream {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::End { id: self.id });
    }
}

#[cfg(test)]
mod tests {
    use super::fake::{client, connected, offer, target, until, Said, PREVIEW, TEXT};
    use super::*;
    use std::sync::Mutex;
    use std::time::Duration;

    use danywhere_core::server_protocol::{
        ClientMessage, OfferedLlm, Refused, ServerMessage, UpdateKind,
    };
    use danywhere_core::speech_engine::StreamUpdate;
    use tokio::time::Instant;

    /// DanyWhere: what the link says of why no session is open, for the
    /// rules of a dictation without the model's files
    /// (`danywhere_core::server_dictation`).
    #[test]
    fn the_link_says_why_it_is_down_as_the_core_asks_it() {
        assert_eq!(LinkState::Off.server_down(), None);
        assert_eq!(LinkState::Connecting.server_down(), None);
        let down = |down: Down| LinkState::Down(down).server_down();
        assert_eq!(down(Down::Unreachable), Some(ServerDown::Unreachable));
        assert_eq!(down(Down::Invalid), Some(ServerDown::Unreachable));
        assert_eq!(down(Down::NotAServer), Some(ServerDown::Unreachable));
        assert_eq!(down(Down::Busy), Some(ServerDown::Busy));
        assert_eq!(
            down(Down::Refused(Refused::Unauthorized)),
            Some(ServerDown::Unauthorized)
        );
        assert_eq!(
            down(Down::Refused(Refused::TooManySessions)),
            Some(ServerDown::Refused)
        );
        assert_eq!(
            down(Down::Refused(Refused::NoCommonVersion)),
            Some(ServerDown::Refused)
        );
    }

    /// A sink that keeps the updates it gets.
    fn kept() -> (StreamSink, Arc<Mutex<Vec<StreamUpdate>>>) {
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink = {
            let got = Arc::clone(&got);
            Box::new(move |update: StreamUpdate| got.lock().unwrap().push(update))
        };
        (sink, got)
    }

    fn german() -> StreamRequest {
        StreamRequest {
            language: Some("de".to_string()),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn without_a_server_set_nothing_is_dialled_and_nothing_is_offered() {
        let (client, dial, _arrivals) = client();
        tokio::time::sleep(Duration::from_secs(120)).await;
        assert_eq!(dial.dials(), 0);
        assert_eq!(client.state(), LinkState::Off);
        assert_eq!(client.offer(), None);
        assert!(!client.failing());
        let streams = client.streams(PREVIEW);
        assert!(!streams.load(Path::new("/models/preview.gguf")));
        let (sink, _) = kept();
        assert!(streams.begin_stream(&german(), sink).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_set_gets_a_session_with_the_key_and_the_version_and_tells_its_offer() {
        let (client, dial, mut arrivals) = client();
        client.set_target(target("ws://server.test:8443"));
        let guest = arrivals.accept(offer()).await;
        until("the session", || {
            matches!(client.state(), LinkState::Connected(_))
        })
        .await;
        assert_eq!(dial.asked(), vec![("server.test".to_string(), 8443)]);
        assert_eq!(guest.key.as_deref(), Some("Bearer annas-key"));
        assert_eq!(guest.versions.as_deref(), Some("danywhere.v1"));
        assert_eq!(client.offer(), Some(offer()));
        let LinkState::Connected(hello) = client.state() else {
            panic!("a session is open");
        };
        assert_eq!(hello.server, "testserver");
        assert_eq!(hello.version, "0.0.0");
        assert!(!client.failing());
        assert!(client
            .streams(PREVIEW)
            .load(Path::new("/models/preview.gguf")));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stream_names_the_previews_model_sends_the_audio_once_and_gets_its_words() {
        let (client, _dial, _arrivals, mut guest) = connected().await;
        let streams = client.streams(PREVIEW);
        let (sink, got) = kept();
        let mut stream = streams.begin_stream(&german(), sink).expect("a stream");
        stream.feed(&[0.25; 512]);
        stream.feed(&[0.25; 256]);

        let Said::Text(ClientMessage::StreamBegin {
            id,
            preview_model,
            text_model,
            language,
        }) = guest.next().await
        else {
            panic!("the stream begins first");
        };
        assert_eq!(preview_model.as_deref(), Some(PREVIEW));
        assert_eq!(text_model, None, "the app writes the text with runs");
        assert_eq!(language.as_deref(), Some("de"));
        let head = AudioHead {
            kind: AudioKind::Stream,
            id,
        };
        assert_eq!(guest.next().await, Said::Audio(head, 512));
        assert_eq!(guest.next().await, Said::Audio(head, 256));

        guest.say(ServerMessage::StreamBegun { id, preview: true });
        for (kind, text) in [
            (UpdateKind::Partial, "Heu"),
            (UpdateKind::Final, "Heute"),
            (UpdateKind::Partial, " ist"),
        ] {
            guest.say(ServerMessage::StreamUpdate {
                id,
                kind,
                text: text.to_string(),
                received_s: 0.05,
            });
        }
        until("the words", || got.lock().unwrap().len() == 3).await;
        assert_eq!(
            *got.lock().unwrap(),
            vec![
                StreamUpdate::Partial("Heu".to_string()),
                StreamUpdate::Final("Heute".to_string()),
                StreamUpdate::Partial(" ist".to_string()),
            ]
        );

        // The recording's end drops the stream on the server, and what the
        // server still says of it reaches nobody.
        drop(stream);
        assert_eq!(guest.next().await, Said::Text(ClientMessage::Cancel { id }));
        guest.say(ServerMessage::StreamUpdate {
            id,
            kind: UpdateKind::Final,
            text: " zu spät".to_string(),
            received_s: 0.1,
        });
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(got.lock().unwrap().len(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn each_stream_has_a_number_of_its_own() {
        let (client, _dial, _arrivals, mut guest) = connected().await;
        let streams = client.streams(PREVIEW);
        let (first, _) = kept();
        let (second, _) = kept();
        let one = streams.begin_stream(&german(), first).expect("a stream");
        let two = streams
            .begin_stream(&StreamRequest::default(), second)
            .expect("a stream");
        let Said::Text(ClientMessage::StreamBegin { id: one_id, .. }) = guest.next().await else {
            panic!("a stream begins");
        };
        let Said::Text(ClientMessage::StreamBegin {
            id: two_id,
            language,
            ..
        }) = guest.next().await
        else {
            panic!("a stream begins");
        };
        assert_ne!(one_id, two_id);
        assert_eq!(language, None, "left to the model");
        drop((one, two));
    }

    #[tokio::test(start_paused = true)]
    async fn no_stream_begins_with_a_model_the_server_does_not_show_words_with() {
        let (client, _dial, _arrivals, mut guest) = connected().await;
        let (sink, _) = kept();
        assert!(client.streams(TEXT).begin_stream(&german(), sink).is_none());
        let (sink, _) = kept();
        assert!(client
            .streams("another-model")
            .begin_stream(&german(), sink)
            .is_none());
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(guest.so_far(), Vec::new());
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_request_says_why_and_is_asked_again_later() {
        let (client, dial, mut arrivals) = client();
        client.set_target(target("ws://server.test:8443"));
        arrivals.refuse(Refused::Unauthorized).await;
        until("the refusal", || {
            client.state() == LinkState::Down(Down::Refused(Refused::Unauthorized))
        })
        .await;
        assert_eq!(client.offer(), None);
        // It asks again by itself: the key may be the server's by then.
        arrivals.refuse(Refused::TooManySessions).await;
        until("the second refusal", || {
            client.state() == LinkState::Down(Down::Refused(Refused::TooManySessions))
        })
        .await;
        let _guest = arrivals.accept(offer()).await;
        until("the session", || {
            matches!(client.state(), LinkState::Connected(_))
        })
        .await;
        assert_eq!(dial.dials(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn the_link_keeps_failing_after_three_attempts_in_a_row_until_a_session_opens() {
        let (client, dial, mut arrivals) = client();
        dial.line().unreachable(true);
        client.set_target(target("ws://server.test:8443"));
        until("three attempts", || dial.dials() >= 3).await;
        until("the link fails", || client.failing()).await;
        assert_eq!(client.state(), LinkState::Down(Down::Unreachable));
        assert!(client.streams(PREVIEW).failing());
        // The attempts go on, further and further apart, and never stop.
        let before = dial.dials();
        tokio::time::sleep(Duration::from_secs(60)).await;
        let later = dial.dials();
        assert!(later > before, "it still tries");
        assert!(
            later - before <= 12,
            "{} attempts in a minute",
            later - before
        );
        // The server back, the link has its session and fails no more.
        dial.new_line();
        let _guest = arrivals.accept(offer()).await;
        until("the session", || {
            matches!(client.state(), LinkState::Connected(_))
        })
        .await;
        assert!(!client.failing());
    }

    #[tokio::test(start_paused = true)]
    async fn an_address_that_is_none_is_said_so_and_never_dialled() {
        let (client, dial, _arrivals) = client();
        client.set_target(target("http://server.test"));
        until("the answer", || {
            client.state() == LinkState::Down(Down::Invalid)
        })
        .await;
        tokio::time::sleep(Duration::from_secs(120)).await;
        assert_eq!(dial.dials(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn something_that_answers_no_request_is_given_up_after_three_seconds() {
        let (client, _dial, mut arrivals) = client();
        client.set_target(target("ws://server.test:8443"));
        let begun = Instant::now();
        // The connection is made, and nothing comes over it.
        let _held = arrivals.raw().await;
        until("the link gives up", || {
            client.state() == LinkState::Down(Down::Unreachable)
        })
        .await;
        let took = begun.elapsed();
        assert!(
            took >= Duration::from_secs(3) && took < Duration::from_secs(4),
            "{took:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn something_that_says_no_hello_is_no_danywhere_server() {
        let (client, _dial, mut arrivals) = client();
        client.set_target(target("ws://server.test:8443"));
        let mut guest = arrivals.accept_silent().await;
        guest.say(ServerMessage::Pong { id: 1 });
        until("the answer", || {
            client.state() == LinkState::Down(Down::NotAServer)
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn signs_of_life_go_every_five_seconds_and_twice_a_second_while_a_stream_runs() {
        let (client, dial, _arrivals, guest) = connected().await;
        let before = guest.pings();
        tokio::time::sleep(Duration::from_secs(60)).await;
        let idle = guest.pings() - before;
        assert!((11..=13).contains(&idle), "{idle} in a minute");

        let (sink, _) = kept();
        let stream = client
            .streams(PREVIEW)
            .begin_stream(&german(), sink)
            .expect("a stream");
        let before = guest.pings();
        tokio::time::sleep(Duration::from_secs(10)).await;
        let streaming = guest.pings() - before;
        assert!((18..=22).contains(&streaming), "{streaming} in ten seconds");
        drop(stream);
        // All that time the session was the same one.
        assert!(matches!(client.state(), LinkState::Connected(_)));
        assert_eq!(dial.dials(), 1);
    }

    /// Found in DanyWhere Dev on 2026-12-07: a server on the same computer
    /// answers a sign of life within the millisecond it was sent in, and the
    /// link took the answer for older than the sign: two seconds later the
    /// session counted as dead, with the server there all the time.
    #[tokio::test(start_paused = true)]
    async fn an_answer_within_the_millisecond_of_its_sign_of_life_counts() {
        let (client, dial, mut arrivals) = client();
        client.set_target(target("ws://server.test:8443"));
        until("the connection", || dial.dials() == 1).await;
        // On a real line the session opens some fraction of a millisecond
        // after the connection was made, and no sign of life falls on a
        // whole millisecond of the connection's own clock. The test's clock
        // moves in whole milliseconds unless it is told.
        tokio::time::advance(Duration::from_micros(300)).await;
        let guest = arrivals.accept(offer()).await;
        until("the session", || {
            matches!(client.state(), LinkState::Connected(_))
        })
        .await;

        // A minute without a dictation: the server answers every sign of
        // life at once.
        let before = guest.pings();
        tokio::time::sleep(Duration::from_secs(60)).await;
        let idle = guest.pings() - before;
        assert!((11..=13).contains(&idle), "{idle} in a minute");
        assert!(matches!(client.state(), LinkState::Connected(_)));
        assert_eq!(dial.dials(), 1, "the session is still the first one");
    }

    #[tokio::test(start_paused = true)]
    async fn a_connection_that_says_nothing_for_two_seconds_is_dead_though_it_never_closed() {
        let (client, dial, mut arrivals, _guest) = connected().await;
        let (sink, got) = kept();
        let mut stream = client
            .streams(PREVIEW)
            .begin_stream(&german(), sink)
            .expect("a stream");
        tokio::time::sleep(Duration::from_secs(1)).await;
        // The network drops: nothing passes, nothing closes.
        dial.line().stall();
        let dropped = Instant::now();
        until("the link notices", || {
            !matches!(client.state(), LinkState::Connected(_))
        })
        .await;
        let took = dropped.elapsed();
        assert!(
            took >= Duration::from_secs(2) && took <= Duration::from_secs(3),
            "{took:?}"
        );
        assert_eq!(client.offer(), None);
        // Feeding the stream of the dead connection never waits, and no
        // stream begins while there is no session.
        stream.feed(&[0.25; 512]);
        let (sink, _) = kept();
        assert!(client
            .streams(PREVIEW)
            .begin_stream(&german(), sink)
            .is_none());

        // The network back, the link has a new session by itself; the old
        // stream is not carried over to it.
        dial.new_line();
        let mut again = arrivals.accept(offer()).await;
        until("the new session", || {
            matches!(client.state(), LinkState::Connected(_))
        })
        .await;
        stream.feed(&[0.25; 512]);
        drop(stream);
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(again.so_far(), Vec::new());
        assert!(got.lock().unwrap().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_that_hangs_is_dead_after_two_seconds_too() {
        let (client, _dial, _arrivals, mut guest) = connected().await;
        // It takes what comes and answers nothing.
        guest.mute();
        let hung = Instant::now();
        until("the link notices", || {
            !matches!(client.state(), LinkState::Connected(_))
        })
        .await;
        // Idle, the next sign of life goes within five seconds; two seconds
        // without its answer are the end.
        let took = hung.elapsed();
        assert!(took <= Duration::from_secs(8), "{took:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_connection_the_server_closes_is_dialled_again_at_once() {
        let (client, dial, mut arrivals, mut guest) = connected().await;
        guest.close();
        let closed = Instant::now();
        let _again = arrivals.accept(offer()).await;
        until("the new session", || {
            matches!(client.state(), LinkState::Connected(_)) && dial.dials() == 2
        })
        .await;
        assert!(closed.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_line_that_carries_a_large_message_is_not_a_dead_one() {
        let (client, dial, _arrivals, mut guest) = connected().await;
        // 20 kB a second: the message below takes more than six seconds,
        // and the signs of life wait behind it with their answers.
        dial.line().slow(2000, Duration::from_millis(100));
        let (sink, _) = kept();
        let mut stream = client
            .streams(PREVIEW)
            .begin_stream(&german(), sink)
            .expect("a stream");
        stream.feed(&vec![0.25; 64_000]);
        let begun = Instant::now();
        let Said::Text(ClientMessage::StreamBegin { id, .. }) = guest.next().await else {
            panic!("the stream begins first");
        };
        let head = AudioHead {
            kind: AudioKind::Stream,
            id,
        };
        assert_eq!(guest.next().await, Said::Audio(head, 64_000));
        assert!(
            begun.elapsed() > Duration::from_secs(6),
            "{:?}",
            begun.elapsed()
        );
        assert!(matches!(client.state(), LinkState::Connected(_)));
        assert_eq!(dial.dials(), 1, "the session was never given up");
        drop(stream);
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_line_that_stops_carrying_is_dead_two_seconds_later() {
        let (client, dial, _arrivals, _guest) = connected().await;
        dial.line().slow(2000, Duration::from_millis(100));
        let (sink, _) = kept();
        let mut stream = client
            .streams(PREVIEW)
            .begin_stream(&german(), sink)
            .expect("a stream");
        stream.feed(&vec![0.25; 64_000]);
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert!(matches!(client.state(), LinkState::Connected(_)));
        dial.line().stall();
        let dropped = Instant::now();
        until("the link notices", || {
            !matches!(client.state(), LinkState::Connected(_))
        })
        .await;
        // Two seconds after the last sign of life that the line still
        // answered by carrying something, which was a moment before it
        // stopped.
        let took = dropped.elapsed();
        assert!(
            took >= Duration::from_millis(1800) && took <= Duration::from_secs(3),
            "{took:?}"
        );
    }

    #[test]
    fn the_settings_are_told_where_the_link_stands_and_what_the_server_offers() {
        let nothing = |status| ServerState {
            status,
            server: None,
            version: None,
            live_models: Vec::new(),
            text_models: Vec::new(),
            post_process_models: Vec::new(),
            post_process_forwards: Vec::new(),
            speech_models: None,
            reason: None,
        };
        assert_eq!(ServerState::of(&LinkState::Off), nothing(ServerStatus::Off));
        assert_eq!(
            ServerState::of(&LinkState::Connecting),
            nothing(ServerStatus::Connecting)
        );
        for (down, status) in [
            (Down::Unreachable, ServerStatus::Unreachable),
            (
                Down::Refused(Refused::Unauthorized),
                ServerStatus::UnknownKey,
            ),
            (
                Down::Refused(Refused::TooManySessions),
                ServerStatus::TooManySessions,
            ),
            (
                Down::Refused(Refused::NoCommonVersion),
                ServerStatus::OtherVersion,
            ),
            (Down::Invalid, ServerStatus::InvalidAddress),
            (Down::NotAServer, ServerStatus::NotAServer),
            (Down::Busy, ServerStatus::Busy),
        ] {
            assert_eq!(
                ServerState::of(&LinkState::Down(down)),
                nothing(status),
                "{down:?}"
            );
        }

        let mut models = offer();
        // One that does both, and one that does neither.
        models.push(OfferedModel {
            id: "both".to_string(),
            live: true,
            whole: true,
        });
        models.push(OfferedModel {
            id: "neither".to_string(),
            live: false,
            whole: false,
        });
        let hello = Hello {
            server: "wohnzimmer".to_string(),
            version: "0.9.5".to_string(),
            models,
            limits: Limits::default(),
            post_process: PostProcessOffer::default(),
        };
        let speech_only = ServerState {
            status: ServerStatus::Connected,
            server: Some("wohnzimmer".to_string()),
            version: Some("0.9.5".to_string()),
            live_models: vec![PREVIEW.to_string(), "both".to_string()],
            text_models: vec![TEXT.to_string(), "both".to_string()],
            post_process_models: Vec::new(),
            post_process_forwards: Vec::new(),
            speech_models: None,
            reason: None,
        };
        assert_eq!(
            ServerState::of(&LinkState::Connected(hello.clone())),
            speech_only
        );

        // A server that post-processes too: its own models and the
        // providers it hands a job on to, in the order of its offer.
        let post_process = PostProcessOffer {
            models: vec![
                OfferedLlm {
                    id: "gemma-4-12b".to_string(),
                },
                OfferedLlm {
                    id: "ministral-3-3b".to_string(),
                },
            ],
            forwards: vec!["openai".to_string(), "anthropic".to_string()],
            queue: 8,
            request_bytes: 262_144,
            knows: PostProcessOffer::known_requirements(),
        };
        let connected = LinkState::Connected(Hello {
            post_process,
            ..hello
        });
        assert_eq!(
            ServerState::of(&connected),
            ServerState {
                post_process_models: vec!["gemma-4-12b".to_string(), "ministral-3-3b".to_string()],
                post_process_forwards: vec!["openai".to_string(), "anthropic".to_string()],
                speech_models: None,
                reason: None,
                ..speech_only
            }
        );
    }

    #[test]
    fn the_frontend_reads_the_servers_state_in_snake_case() {
        let state = ServerState {
            status: ServerStatus::TooManySessions,
            server: None,
            version: None,
            live_models: Vec::new(),
            text_models: vec![TEXT.to_string()],
            post_process_models: vec!["gemma-4-12b".to_string()],
            post_process_forwards: Vec::new(),
            speech_models: None,
            reason: None,
        };
        assert_eq!(
            serde_json::to_value(state).unwrap(),
            serde_json::json!({
                "status": "too_many_sessions",
                "server": null,
                "version": null,
                "live_models": [],
                "text_models": [TEXT],
                "post_process_models": ["gemma-4-12b"],
                "post_process_forwards": [],
                "speech_models": null,
                "reason": null,
            })
        );
        let named = |status: ServerStatus| serde_json::to_value(status).unwrap();
        assert_eq!(named(ServerStatus::Off), "off");
        assert_eq!(named(ServerStatus::UnknownKey), "unknown_key");
        assert_eq!(named(ServerStatus::OtherVersion), "other_version");
        assert_eq!(named(ServerStatus::InvalidAddress), "invalid_address");
        assert_eq!(named(ServerStatus::NotAServer), "not_a_server");
    }

    #[tokio::test(start_paused = true)]
    async fn the_client_tells_the_settings_the_state_of_its_link() {
        let (client, _dial, _arrivals, _guest) = connected().await;
        let state = client.settings_state();
        assert_eq!(state.status, ServerStatus::Connected);
        assert_eq!(state.server.as_deref(), Some("testserver"));
        assert_eq!(state.live_models, vec![PREVIEW.to_string()]);
        assert_eq!(state.text_models, vec![TEXT.to_string()]);
        // This server post-processes nothing.
        assert_eq!(state.post_process_models, Vec::<String>::new());
        assert_eq!(state.post_process_forwards, Vec::<String>::new());
    }

    #[tokio::test(start_paused = true)]
    async fn whoever_asked_is_told_each_time_a_session_opens() {
        let (client, _dial, mut arrivals) = client();
        let opened = Arc::new(Mutex::new(0));
        let told = {
            let opened = Arc::clone(&opened);
            move || *opened.lock().unwrap() += 1
        };
        tokio::spawn(each_session(client.0.status.clone(), told));
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(*opened.lock().unwrap(), 0, "no server is set");

        client.set_target(target("ws://server.test:8443"));
        let mut guest = arrivals.accept(offer()).await;
        until("the first session", || *opened.lock().unwrap() == 1).await;
        // Signs of life and a lost session are no session that opens.
        tokio::time::sleep(Duration::from_secs(30)).await;
        guest.close();
        until("the loss", || {
            !matches!(client.state(), LinkState::Connected(_))
        })
        .await;
        assert_eq!(*opened.lock().unwrap(), 1);
        let _again = arrivals.accept(offer()).await;
        until("the second session", || *opened.lock().unwrap() == 2).await;
    }

    #[tokio::test(start_paused = true)]
    async fn whoever_asked_is_told_each_time_the_links_state_changes() {
        let (client, _dial, mut arrivals) = client();
        let changes = Arc::new(Mutex::new(0));
        let told = {
            let changes = Arc::clone(&changes);
            move || *changes.lock().unwrap() += 1
        };
        let count = || *changes.lock().unwrap();
        tokio::spawn(each_state(client.0.status.clone(), told));
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(count(), 0, "no server is set, and nothing changed");

        // A server is set, and a session opens.
        client.set_target(target("ws://server.test:8443"));
        let mut guest = arrivals.accept(offer()).await;
        until("the session", || {
            matches!(client.state(), LinkState::Connected(_))
        })
        .await;
        until("told of the session", || count() >= 1).await;
        // Signs of life change no state.
        tokio::time::sleep(Duration::from_secs(30)).await;
        let open = count();
        tokio::time::sleep(Duration::from_secs(30)).await;
        assert_eq!(count(), open, "a session that stays open tells nothing");

        // The session is lost.
        guest.close();
        until("the loss", || {
            !matches!(client.state(), LinkState::Connected(_))
        })
        .await;
        until("told of the loss", || count() > open).await;

        // It opens again.
        let lost = count();
        let _again = arrivals.accept(offer()).await;
        until("the second session", || {
            matches!(client.state(), LinkState::Connected(_))
        })
        .await;
        until("told of the second session", || count() > lost).await;

        // No server any more.
        let again = count();
        client.set_target(None);
        until("the link is off", || client.state() == LinkState::Off).await;
        until("told that it is off", || count() > again).await;
        // Off stays off, and tells nothing more.
        let off = count();
        tokio::time::sleep(Duration::from_secs(60)).await;
        assert_eq!(count(), off);
    }

    #[tokio::test(start_paused = true)]
    async fn another_server_set_ends_the_session_and_opens_one_there() {
        let (client, dial, mut arrivals, mut guest) = connected().await;
        client.set_target(target("ws://other.test:9000"));
        assert_eq!(guest.next().await, Said::Closed);
        let other = arrivals.accept(vec![]).await;
        until("the other session", || client.offer() == Some(Vec::new())).await;
        assert_eq!(
            dial.asked(),
            vec![
                ("server.test".to_string(), 8443),
                ("other.test".to_string(), 9000)
            ]
        );
        assert_eq!(other.key.as_deref(), Some("Bearer annas-key"));
        // The same server set again changes nothing.
        client.set_target(target("ws://other.test:9000"));
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(dial.dials(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn no_server_set_any_more_ends_the_session_and_dials_nothing() {
        let (client, dial, _arrivals, mut guest) = connected().await;
        client.set_target(None);
        assert_eq!(guest.next().await, Said::Closed);
        until("the link is off", || client.state() == LinkState::Off).await;
        tokio::time::sleep(Duration::from_secs(120)).await;
        assert_eq!(dial.dials(), 1);
        assert_eq!(client.offer(), None);
    }

    // DanyWhere: History keeps the server's name with what it computed.
    #[tokio::test(start_paused = true)]
    async fn the_link_names_its_server_while_a_session_is_open_and_not_otherwise() {
        let (client, _dial, mut arrivals) = client();
        assert_eq!(client.name(), None);
        client.set_target(target("ws://server.test:8443"));
        assert_eq!(client.name(), None);
        let _guest = arrivals.accept(offer()).await;
        until("the session", || {
            matches!(client.state(), LinkState::Connected(_))
        })
        .await;
        assert_eq!(client.name().as_deref(), Some("testserver"));
        client.set_target(None);
        until("the link is off", || client.state() == LinkState::Off).await;
        assert_eq!(client.name(), None);
    }
}

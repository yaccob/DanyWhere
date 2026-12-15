//! DanyWhere: the app's link to a Sharplight server
//! (`danywhere_core::sharplight_server`), the second kind of server beside a
//! DanyWhere server (`server_client`).
//!
//! Sharplight has no session: the link asks the model list
//! (`GET /models`) when a server is set and then in its [`Rhythm`]: every
//! [`POLL_EVERY`] while the server answers, after a failure again soon and
//! then less and less often ([`RETRY_FIRST`] doubled up to [`RETRY_MAX`]),
//! at once for whoever looks ([`SharplightClient::ask_now`], every
//! [`ASK_GAP`] at most) and before a dictation when its last ask is older
//! than [`FRESH_FOR_USE`] ([`SharplightClient::before_use`]). What it offers
//! is that list read through the app's table. The link's
//! state is the one a DanyWhere server's link has ([`LinkState`]), with the
//! server's host for its name, so the page Server, the tray and History say
//! the same of either kind.
//!
//! A piece of a recording goes out on its own (`POST /audio/transcriptions`,
//! a WAV of 16 kHz mono pcm16, [`SharplightRuns`]), within the run's time
//! limit:
//!
//! - a model that is busy (`429`) is waited for as the server says, briefly
//!   ([`danywhere_core::sharplight_server::wait_after_busy`]), and asked once
//!   more; busy again, the run fails and this computer runs the piece;
//! - a connection that couldn't be made is tried once more; a server that
//!   isn't reached, or doesn't answer within the limit, wasn't reached
//!   ([`RunError::Unreachable`]), with whether the audio went out;
//! - a cancel drops the request, which tells the server to stop;
//! - a failure names the server's status and its error code, never its
//!   message, which may hold words of the recording.
//!
//! The piece being spoken may go out before it ends, as one request whose
//! body grows with the recording (`spoken.rs`).
//!
//! A recording's live words come over a WebSocket of their own per
//! recording ([`SharplightStreams`], `live.rs`).
//!
//! Everything runs on a thread and a runtime of the client's own, as the
//! DanyWhere server's link does, so no thread of the app's runtime that
//! waits for a text keeps the client from fetching it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use danywhere_core::post_process_place::ServerOffer;
use danywhere_core::recognition::{
    LoadError, LoadRequest, Loaded, RunAhead, RunEngine, RunError, RunRequest, RunText,
};
use danywhere_core::server_protocol::{Limits, OfferedModel, Refused};
use danywhere_core::sharplight_server::{
    post_process_offer_of, vocabulary_prompt, wait_after_busy, Endpoint, ListedModel,
};
use danywhere_core::speech_model_map::{MapModel, SpeechModelMap};
use danywhere_core::speech_server::{ServerDown, ServerLink};
use log::{error, info};
use serde::Deserialize;
use tokio::runtime::Handle;
use tokio::sync::watch;

use crate::server_client::{Down, Hello, LinkState, ServerState};

mod live;
mod spoken;
#[cfg(test)]
mod stub;
#[cfg(test)]
mod tests;

pub use live::{SharplightStreams, OPEN_LIMIT};

/// How often the link asks a server it reaches for its model list when
/// nothing else made it ask. DanyWhere (sidecar qa/2026-12-15_0118): every
/// 15 s before, 240 requests an hour from every app left running, day and
/// night. A model that comes or goes shows within this time, at once for
/// whoever looks ([`ASK_GAP`]), and a dictation that starts asks first when
/// the last ask is older than [`FRESH_FOR_USE`]; one in between asks the
/// server whatever the list said last.
pub const POLL_EVERY: Duration = Duration::from_secs(5 * 60);

/// How long the link keeps a connection to the server open that has
/// nothing to do: longer than [`FRESH_FOR_USE`], so a dictation that found
/// the last ask fresh finds that ask's connection still open when its
/// pieces and its post-processing ([`ChatAccess::connections`]) go out,
/// instead of paying a new TCP and TLS handshake (0.1 to 0.2 s, measured
/// 2026-12-11). reqwest's own default, named here because the link relies
/// on it.
pub const KEEP_OPEN: Duration = Duration::from_secs(90);

/// How long the link waits after an ask that failed; each failure in a row
/// doubles the wait, up to [`RETRY_MAX`]: a server that comes back is used
/// again soon after a short failure, and one that stays away is asked
/// every few minutes.
pub const RETRY_FIRST: Duration = Duration::from_secs(5);

/// The longest wait between two asks while the link reaches no server.
pub const RETRY_MAX: Duration = Duration::from_secs(5 * 60);

/// The least time between two asks that somebody asked for: the page Server
/// or the onboarding while the window shows them
/// ([`SharplightClient::ask_now`]).
pub const ASK_GAP: Duration = Duration::from_secs(10);

/// How old the last ask may be for a dictation that starts
/// ([`SharplightClient::before_use`]); older, and the link asks at once,
/// so the dictation finds what the server offers now and a connection open
/// for up to [`KEEP_OPEN`] minus this of speaking.
pub const FRESH_FOR_USE: Duration = Duration::from_secs(30);

/// So many polls must fail in a row before the link says that it keeps
/// failing.
const FAILING_AFTER: u32 = 3;

/// How long a load waits for the first answer of a server set a moment ago.
const FIRST_ANSWER: Duration = Duration::from_secs(3);

/// How long one model list may take.
const MODELS_LIMIT: Duration = Duration::from_secs(5);

/// How often the link reads the map of which model writes which language
/// again while the server answers (`speech-models.json` beside its API). It
/// reads it at once whenever it reaches a server it didn't reach the poll
/// before: at the start, with another server, after a sign-in.
pub const MAP_EVERY: Duration = Duration::from_secs(5 * 60);

/// How long reading that map may take.
const MAP_LIMIT: Duration = Duration::from_secs(5);

/// When the link asks the server for its model list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rhythm {
    /// How often it asks a server it reaches, when nothing else made it ask.
    pub every: Duration,
    /// How long it waits after an ask that failed; each failure in a row
    /// doubles the wait, up to [`retry_max`](Self::retry_max).
    pub retry_first: Duration,
    /// The longest wait between two asks while it reaches no server.
    pub retry_max: Duration,
    /// The least time between two asks that somebody asked for
    /// ([`SharplightClient::ask_now`], the same server set again).
    pub gap: Duration,
    /// How old the last ask may be for a dictation that is about to use the
    /// server ([`SharplightClient::before_use`]): older, and the link asks
    /// at once, which opens a connection the dictation then finds open.
    pub fresh_for_use: Duration,
    /// How often it reads the map again while the server answers
    /// ([`MAP_EVERY`]).
    pub map_every: Duration,
}

impl Rhythm {
    /// The app's rhythm.
    pub const APP: Self = Self {
        every: POLL_EVERY,
        retry_first: RETRY_FIRST,
        retry_max: RETRY_MAX,
        gap: ASK_GAP,
        fresh_for_use: FRESH_FOR_USE,
        map_every: MAP_EVERY,
    };

    /// How long to wait after `failures` asks in a row that failed (at
    /// least one): the first wait, doubled for each failure after the first,
    /// and never longer than the longest.
    fn retry_after(&self, failures: u32) -> Duration {
        let doublings = failures.saturating_sub(1).min(16);
        self.retry_first
            .saturating_mul(1 << doublings)
            .min(self.retry_max.max(self.retry_first))
    }

    /// Every wait `every`, for the tests.
    #[cfg(test)]
    fn every(every: Duration) -> Self {
        Self {
            every,
            retry_first: every,
            retry_max: every,
            gap: Duration::ZERO,
            fresh_for_use: every,
            map_every: MAP_EVERY,
        }
    }

    /// This rhythm `factor` times faster, for the tests: the app's five
    /// minutes are 300 ms at a factor of 1000.
    #[cfg(test)]
    fn faster(self, factor: u32) -> Self {
        Self {
            every: self.every / factor,
            retry_first: self.retry_first / factor,
            retry_max: self.retry_max / factor,
            gap: self.gap / factor,
            fresh_for_use: self.fresh_for_use / factor,
            map_every: self.map_every / factor,
        }
    }
}

/// Why a sign-in from the app gives no token for a request now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BearerFault {
    /// The server doesn't know the person, or hasn't unlocked them yet.
    NotUnlocked,
    /// The sign-in has ended; the person signs in again.
    Expired,
    /// The sign-in's or the server's address doesn't answer.
    Unreachable,
    /// The server is busy and asks to come back later.
    Busy,
    /// The server's sign-in is set up in a way that can't work.
    Misconfigured,
}

/// What [`BearerSource::bearer`] gives: a token, or why there is none.
pub type BearerFuture<'a> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, BearerFault>> + Send + 'a>>;

/// A sign-in from the app as the link uses it: a token for
/// `Authorization: Bearer` that holds for a while yet, asked for before each
/// request, since it lasts minutes only.
pub trait BearerSource: Send + Sync {
    /// A name of the sign-in that stays the same while it is the same
    /// sign-in (provider and person, say): the same sign-in set again is no
    /// new server to ask. Never a token.
    fn identity(&self) -> String;
    /// A token for the next request, renewed first where it is due.
    fn bearer(&self) -> BearerFuture<'_>;
}

/// What a request carries as `Authorization: Bearer`.
#[derive(Clone)]
enum Credential {
    /// The key the user pasted; empty for none.
    Key(String),
    /// A sign-in from the app, known by its identity.
    SignedIn {
        identity: String,
        source: Arc<dyn BearerSource>,
    },
}

impl PartialEq for Credential {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Key(one), Self::Key(other)) => one == other,
            (
                Self::SignedIn { identity: one, .. },
                Self::SignedIn {
                    identity: other, ..
                },
            ) => one == other,
            _ => false,
        }
    }
}

impl Eq for Credential {}

/// A Sharplight server to ask: its checked base address and what the app
/// asks with, the key the user pasted or a sign-in from the app.
#[derive(Clone, PartialEq, Eq)]
pub struct SharplightTarget {
    endpoint: Endpoint,
    credential: Credential,
}

impl std::fmt::Debug for SharplightTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let credential = match &self.credential {
            Credential::Key(_) => "key [REDACTED]".to_string(),
            Credential::SignedIn { identity, .. } => format!("sign-in {identity}"),
        };
        f.debug_struct("SharplightTarget")
            .field("endpoint", &self.endpoint)
            .field("credential", &credential)
            .finish()
    }
}

impl SharplightTarget {
    /// The target the settings name (`sharplight_in_use`) with the key the
    /// user pasted: `None` for an address that is none.
    pub fn from_settings(address: &str, key: &str) -> Option<Self> {
        Self::at(address, Credential::Key(key.trim().to_string()))
    }

    /// The target the settings name with a sign-in from the app, which
    /// gives a token before each request: `None` for an address that is
    /// none.
    pub fn signed_in(address: &str, source: Arc<dyn BearerSource>) -> Option<Self> {
        let identity = source.identity();
        Self::at(address, Credential::SignedIn { identity, source })
    }

    fn at(address: &str, credential: Credential) -> Option<Self> {
        match Endpoint::parse(address) {
            Ok(endpoint) => Some(Self {
                endpoint,
                credential,
            }),
            Err(reason) => {
                info!("The Sharplight server's address is none ({reason:?})");
                None
            }
        }
    }

    /// What the next request carries as `Authorization: Bearer`: `None`
    /// without a key or a sign-in.
    async fn bearer(&self) -> Result<Option<String>, BearerFault> {
        match &self.credential {
            Credential::Key(key) if key.is_empty() => Ok(None),
            Credential::Key(key) => Ok(Some(key.clone())),
            Credential::SignedIn { source, .. } => source.bearer().await.map(Some),
        }
    }
}

/// Where a chat request to the server goes, what it asks with, and over
/// which connections.
#[derive(Clone)]
pub struct ChatAccess {
    /// The server's base address, under which the providers' client finds
    /// `/chat/completions`.
    pub base: String,
    /// What the request carries as `Authorization: Bearer`; `None` without
    /// a key or a sign-in.
    pub bearer: Option<String>,
    /// The link's own connections, which its model list keeps open
    /// ([`KEEP_OPEN`]): a chat request sent over them finds one open. Run
    /// such a request on the link's runtime ([`SharplightClient::on_link`]),
    /// so that a connection it opens is the link's too.
    pub connections: reqwest::Client,
}

impl std::fmt::Debug for ChatAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatAccess")
            .field("base", &self.base)
            .field("bearer", &self.bearer.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

/// Why no chat request can go to the server now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatAccessFault {
    /// No server is set.
    NoServer,
    /// The sign-in gives no token now.
    SignIn(BearerFault),
}

/// Where the link stands, and how its polls went.
#[derive(Debug, Clone)]
struct Status {
    state: LinkState,
    /// The polls that failed in a row.
    failures: u32,
    /// The names the server's model list gave last.
    listed: Vec<String>,
    /// Which model writes and shows which language, as far as the server
    /// lists its models: from the server's file, or the app's own map.
    map: Arc<SpeechModelMap>,
}

/// The map while no server's model list is known.
fn no_map() -> Arc<SpeechModelMap> {
    Arc::new(SpeechModelMap::built_in().offered(&[]))
}

struct Shared {
    http: reqwest::Client,
    target: watch::Sender<Option<SharplightTarget>>,
    status: watch::Sender<Status>,
    tasks: Handle,
    /// How long a run waits before it tries once more to connect
    /// ([`CONNECT_AGAIN_AFTER`]).
    connect_again_after: Duration,
    /// When the link asks.
    rhythm: Rhythm,
    /// What somebody wished since the link last looked: that it ask now if
    /// its last ask is older than this; `None` while nobody wished anything.
    wish: watch::Sender<Option<Duration>>,
}

/// The app's link to a Sharplight server. Cheap to clone; every clone is
/// the same link.
#[derive(Clone)]
pub struct SharplightClient(Arc<Shared>);

impl SharplightClient {
    /// The client as the app runs it, on a thread and a runtime of its own.
    pub fn start() -> Self {
        Self::start_polling(Rhythm::APP, CONNECT_AGAIN_AFTER)
    }

    /// [`start`](Self::start) in `rhythm`, for the tests.
    #[cfg(test)]
    fn start_with(rhythm: Rhythm) -> Self {
        Self::start_polling(rhythm, CONNECT_AGAIN_AFTER)
    }

    /// [`start`](Self::start), asking every `every` whether or not a server
    /// answers, for the tests.
    #[cfg(test)]
    fn start_polling_every(every: Duration) -> Self {
        Self::start_polling(Rhythm::every(every), CONNECT_AGAIN_AFTER)
    }

    /// [`start_polling_every`](Self::start_polling_every), reading the map
    /// again after `map_every`, for the tests.
    #[cfg(test)]
    fn start_reading_the_map_every(every: Duration, map_every: Duration) -> Self {
        Self::start_polling(
            Rhythm {
                map_every,
                ..Rhythm::every(every)
            },
            CONNECT_AGAIN_AFTER,
        )
    }

    /// [`start_polling_every`](Self::start_polling_every), with a run that
    /// waits `again` before it tries once more to connect, for the tests.
    #[cfg(test)]
    fn start_connecting_again_after(every: Duration, again: Duration) -> Self {
        Self::start_polling(Rhythm::every(every), again)
    }

    fn start_polling(rhythm: Rhythm, connect_again_after: Duration) -> Self {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => Some(runtime),
            Err(error) => {
                error!("The Sharplight server's link gets no runtime of its own ({error})");
                None
            }
        };
        let tasks = runtime
            .as_ref()
            .map(|runtime| runtime.handle().clone())
            .unwrap_or_else(danywhere_core::runtime::handle);
        let (target, _) = watch::channel(None);
        let (status, _) = watch::channel(Status {
            state: LinkState::Off,
            failures: 0,
            listed: Vec::new(),
            map: no_map(),
        });
        let http = reqwest::Client::builder()
            .pool_idle_timeout(KEEP_OPEN)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        let (wish, _) = watch::channel(None);
        let client = Self(Arc::new(Shared {
            http,
            target,
            status,
            tasks,
            connect_again_after,
            rhythm,
            wish,
        }));
        let polls = poll(
            Arc::downgrade(&client.0),
            client.0.target.subscribe(),
            rhythm,
        );
        match runtime {
            Some(runtime) => {
                let thread = std::thread::Builder::new()
                    .name("danywhere-sharplight-link".to_string())
                    .spawn(move || runtime.block_on(polls));
                if let Err(error) = thread {
                    error!("The Sharplight server's link gets no thread of its own ({error})");
                }
            }
            None => {
                danywhere_core::runtime::spawn(polls);
            }
        }
        client
    }

    /// Names the server to ask, or with `None` that there is none.
    pub fn set_target(&self, target: Option<SharplightTarget>) {
        self.0.target.send_replace(target);
    }

    /// Somebody looks at what the server offers: the link asks at once,
    /// unless it asked less than the rhythm's `gap` ([`ASK_GAP`]) ago.
    /// Nothing while no server is set.
    pub fn ask_now(&self) {
        self.wish(self.0.rhythm.gap);
    }

    /// A dictation is about to use the server: the link asks at once when
    /// its last ask is older than the rhythm's `fresh_for_use`
    /// ([`FRESH_FOR_USE`]), so the dictation finds what the server offers now
    /// and a connection open. Nothing while no server is set.
    pub fn before_use(&self) {
        self.wish(self.0.rhythm.fresh_for_use);
    }

    /// Has the link ask now if its last ask is older than `at_most`; of two
    /// wishes before the link looks, the stricter one holds.
    fn wish(&self, at_most: Duration) {
        self.0.wish.send_modify(|wish| {
            *wish = Some(wish.map_or(at_most, |before| before.min(at_most)));
        });
    }

    /// Where the link stands now.
    pub fn state(&self) -> LinkState {
        self.0.status.borrow().state.clone()
    }

    /// Calls `told` each time the link's state changes from now on (a server
    /// is set or taken away, it answers or stops answering, the reason it
    /// isn't one to use changes), on the app's runtime, for as long as the
    /// link runs: for what shows the state without asking again and again,
    /// as the tray's menu does. A poll that answers as the one before it
    /// changes no state, and tells nothing.
    pub fn when_state_changes(&self, told: impl Fn() + Send + 'static) {
        danywhere_core::runtime::spawn(each_state(self.0.status.subscribe(), told));
    }

    /// What the settings say of the server now.
    pub fn settings_state(&self) -> ServerState {
        let status = self.0.status.borrow();
        let mut state = ServerState::of(&status.state);
        if matches!(status.state, LinkState::Connected(_)) {
            state.speech_models = Some(status.map.as_ref().clone());
        }
        state
    }

    /// Which model writes and shows which language, as far as the server
    /// lists its models now.
    fn map(&self) -> Arc<SpeechModelMap> {
        Arc::clone(&self.0.status.borrow().map)
    }

    /// Whether the link keeps failing to reach the server.
    pub fn failing(&self) -> bool {
        self.0.target.borrow().is_some() && self.0.status.borrow().failures >= FAILING_AFTER
    }

    /// The server's runs of whole pieces, as the core's `RunEngine`.
    pub fn runs(&self) -> SharplightRuns {
        let (cancels, _) = watch::channel(0);
        SharplightRuns(Arc::new(Runs {
            client: self.clone(),
            held: Mutex::new(None),
            cancels,
        }))
    }

    /// The server's live words with the catalog's model `model`, as the
    /// core's `SpeechEngine`.
    pub fn streams(&self, model: &str) -> SharplightStreams {
        SharplightStreams::new(self.clone(), model, OPEN_LIMIT)
    }

    /// [`streams`](Self::streams), giving up a WebSocket that isn't open
    /// within `limit`, for the tests.
    #[cfg(test)]
    fn streams_within(&self, model: &str, limit: Duration) -> SharplightStreams {
        SharplightStreams::new(self.clone(), model, limit)
    }

    /// What the server post-processes with now, by its host: its chat
    /// models, as its model list named them last
    /// (`sharplight_server::post_process_offer_of`); `None` while the link
    /// reaches no server.
    pub fn post_process_offer(&self) -> Option<ServerOffer> {
        offer_in(&self.0.status.borrow().state)
    }

    /// [`post_process_offer`](Self::post_process_offer), once the link
    /// reaches the server: a dictation that is to be post-processed there
    /// waits for its answer, `wait` at most, as a DanyWhere server's session
    /// is waited for. `None` at once where no server is set.
    pub fn post_process_offer_within(
        &self,
        wait: Duration,
    ) -> impl std::future::Future<Output = Option<ServerOffer>> + Send + 'static {
        let wanted = self.0.target.borrow().is_some();
        let mut status = self.0.status.subscribe();
        async move {
            if !wanted {
                return None;
            }
            let answered = async {
                loop {
                    if let Some(offer) = offer_in(&status.borrow_and_update().state) {
                        return Some(offer);
                    }
                    if status.changed().await.is_err() {
                        return None;
                    }
                }
            };
            tokio::time::timeout(wait, answered).await.ok().flatten()
        }
    }

    /// Where a chat request goes now, and what it carries as
    /// `Authorization: Bearer`: the key the user pasted, or a token the
    /// sign-in gives for this request.
    pub fn chat_access(
        &self,
    ) -> impl std::future::Future<Output = Result<ChatAccess, ChatAccessFault>> + Send + 'static
    {
        let target = self.target();
        let connections = self.0.http.clone();
        async move {
            let target = target.ok_or(ChatAccessFault::NoServer)?;
            let bearer = target.bearer().await.map_err(ChatAccessFault::SignIn)?;
            Ok(ChatAccess {
                base: target.endpoint.base().to_string(),
                bearer,
                connections,
            })
        }
    }

    /// Runs `task` on the link's runtime, where its polls and its runs
    /// keep their connections, and gives what it gives; `None` when it
    /// ended without (the link's runtime went). A connection the task opens
    /// is then driven by the link's thread, which no thread of the app's
    /// runtime that waits for a text holds up. Whoever stops waiting ends
    /// the task, and with it any request it has running.
    pub fn on_link<T: Send + 'static>(
        &self,
        task: impl std::future::Future<Output = T> + Send + 'static,
    ) -> OnLink<T> {
        OnLink(self.0.tasks.spawn(task))
    }

    fn target(&self) -> Option<SharplightTarget> {
        self.0.target.borrow().clone()
    }

    /// Runs `task` on the client's runtime and waits for what it gives, from
    /// a thread outside any runtime.
    fn wait_for<T: Send + 'static>(
        &self,
        task: impl std::future::Future<Output = T> + Send + 'static,
    ) -> Option<T> {
        let (done, answer) = std::sync::mpsc::channel();
        self.0.tasks.spawn(async move {
            let _ = done.send(task.await);
        });
        answer.recv().ok()
    }
}

/// A task on the link's runtime ([`SharplightClient::on_link`]), and what
/// it gives once it has ended.
pub struct OnLink<T>(tokio::task::JoinHandle<T>);

impl<T> std::future::Future for OnLink<T> {
    type Output = Option<T>;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<T>> {
        std::pin::Pin::new(&mut self.0).poll(cx).map(Result::ok)
    }
}

impl<T> Drop for OnLink<T> {
    /// Whoever waited goes: the task ends too (nothing, once it has ended).
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl ServerLink for SharplightClient {
    fn wanted(&self) -> bool {
        self.0.target.borrow().is_some()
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

    /// A sign-in the server doesn't take reads as a key it refuses
    /// (`down_of`); which of them, the app's sign-in says.
    fn down(&self) -> Option<ServerDown> {
        self.0.status.borrow().state.server_down()
    }
}

/// What a server the link is in `state` with post-processes with, by its
/// host; `None` while it reaches none.
fn offer_in(state: &LinkState) -> Option<ServerOffer> {
    match state {
        LinkState::Connected(hello) => Some(ServerOffer {
            server: hello.server.clone(),
            post_process: hello.post_process.clone(),
        }),
        _ => None,
    }
}

/// The link's task: asks the server that is set for its model list, at once
/// when it is set and then in its rhythm, until every clone of the client
/// is dropped.
async fn poll(
    shared: std::sync::Weak<Shared>,
    mut targets: watch::Receiver<Option<SharplightTarget>>,
    rhythm: Rhythm,
) {
    let (every, map_every) = (rhythm.every, rhythm.map_every);
    let Some(mut wishes) = shared.upgrade().map(|shared| shared.wish.subscribe()) else {
        return;
    };
    let mut asked: Option<SharplightTarget> = None;
    // The last map the server's file gave, by the file's address, and when
    // the file was last asked for.
    let mut map: Option<(String, Arc<SpeechModelMap>)> = None;
    let mut map_asked: Option<std::time::Instant> = None;
    loop {
        let target = targets.borrow_and_update().clone();
        let Some(client) = shared.upgrade().map(SharplightClient) else {
            return;
        };
        // This ask meets whatever was wished before it.
        client.0.wish.send_replace(None);
        wishes.borrow_and_update();
        let wait = match target {
            None => {
                asked = None;
                client.0.status.send_replace(Status {
                    state: LinkState::Off,
                    failures: 0,
                    listed: Vec::new(),
                    map: no_map(),
                });
                None
            }
            Some(target) => {
                // A server set anew isn't known until it answers.
                if asked.as_ref() != Some(&target) {
                    client.0.status.send_modify(|status| {
                        status.state = LinkState::Connecting;
                        status.failures = 0;
                        status.listed.clear();
                    });
                    // Another server's file is no map of this one.
                    if map.as_ref().map(|(at, _)| at.as_str())
                        != Some(target.endpoint.speech_models().as_str())
                    {
                        map = None;
                        map_asked = None;
                    }
                    asked = Some(target.clone());
                }
                let answer = ask_models(&client.0.http, &target).await;
                // A target changed meanwhile: what came back is the old one's.
                if targets.has_changed().unwrap_or(false) {
                    continue;
                }
                let reached = answer.is_ok();
                let before = client.0.status.borrow().state.clone();
                // The map: read at once from a server not reached the poll
                // before, then every `map_every`; one that can't be read
                // leaves the last one read in place (the app's own while
                // there was none).
                let reached_anew = !matches!(before, LinkState::Connected(_));
                if reached
                    && (reached_anew || map_asked.is_none_or(|asked| asked.elapsed() >= map_every))
                {
                    let address = target.endpoint.speech_models();
                    match ask_map(&client.0.http, &address).await {
                        Ok(read) => {
                            if map.as_ref().map(|(_, known)| known.as_ref()) != Some(&read) {
                                info!(
                                    "The Sharplight server's map of speech models: {} models from {address}",
                                    read.models.len()
                                );
                            }
                            map = Some((address, Arc::new(read)));
                        }
                        Err(why) => info!(
                            "The Sharplight server's map of speech models at {address} isn't read ({why}); {} applies",
                            if map.is_some() { "the last one read" } else { "the app's own" }
                        ),
                    }
                    map_asked = Some(std::time::Instant::now());
                    if targets.has_changed().unwrap_or(false) {
                        continue;
                    }
                }
                // The map knows the server's models by the names its list
                // gives; the kinds are the post-processing's.
                let offered = answer.as_ref().ok().map(|listed| {
                    let names: Vec<String> =
                        listed.iter().map(|model| model.name.clone()).collect();
                    let whole = match &map {
                        Some((_, read)) => read.offered(&names),
                        None => SpeechModelMap::built_in().offered(&names),
                    };
                    (names, Arc::new(whole))
                });
                client.0.status.send_modify(|status| match answer {
                    Ok(listed) => {
                        let (names, offered) = offered.unwrap_or_else(|| (Vec::new(), no_map()));
                        status.state = LinkState::Connected(Hello {
                            server: target.endpoint.host().to_string(),
                            version: String::new(),
                            models: offered.offer(),
                            limits: Limits::default(),
                            // DanyWhere (user, 2026-12-11, 225 b): its chat
                            // models post-process as a DanyWhere server's
                            // own models do.
                            post_process: post_process_offer_of(&listed),
                        });
                        status.failures = 0;
                        status.listed = names;
                        status.map = offered;
                    }
                    Err(down) => {
                        status.state = LinkState::Down(down);
                        status.failures = status.failures.saturating_add(1);
                        status.listed.clear();
                        status.map = no_map();
                    }
                });
                let after = client.0.status.borrow().state.clone();
                if let Some((level, line)) = state_line(&before, &after, &target) {
                    log::log!(level, "{line}");
                }
                let failures = client.0.status.borrow().failures;
                let wait = if reached {
                    every
                } else {
                    rhythm.retry_after(failures)
                };
                // How long to wait, and when this ask ended.
                Some((wait, tokio::time::Instant::now()))
            }
        };
        drop(client);
        match wait {
            None => {
                if targets.changed().await.is_err() {
                    return;
                }
            }
            Some((wait, ended)) => {
                let due = ended + wait;
                // Whether the last ask is older than `at_most`.
                let older = |at_most: Duration| ended.elapsed() >= at_most;
                loop {
                    tokio::select! {
                        changed = targets.changed() => {
                            if changed.is_err() {
                                return;
                            }
                            // Another server is asked at once; the same one
                            // set again counts as somebody looking.
                            if targets.borrow().as_ref() != asked.as_ref() || older(rhythm.gap) {
                                break;
                            }
                        }
                        changed = wishes.changed() => {
                            if changed.is_err() {
                                return;
                            }
                            let wish = *wishes.borrow_and_update();
                            if wish.is_some_and(older) {
                                break;
                            }
                            // A wish the last ask met is forgotten, so it
                            // makes no later one stricter; one that came
                            // meanwhile stays.
                            if wish.is_some() {
                                if let Some(shared) = shared.upgrade() {
                                    shared.wish.send_if_modified(|now| {
                                        let met = *now == wish;
                                        if met {
                                            *now = None;
                                        }
                                        met
                                    });
                                }
                            }
                        }
                        _ = tokio::time::sleep_until(due) => break,
                    }
                }
            }
        }
    }
}

/// The line the log gets when the link's state is another one than
/// `before`: where the server stands, by its host, what it offers or why it
/// isn't used; never the key. `None` while the state stays as it was, so a
/// server that keeps refusing doesn't add a line at every ask.
fn state_line(
    before: &LinkState,
    after: &LinkState,
    target: &SharplightTarget,
) -> Option<(log::Level, String)> {
    if before == after {
        return None;
    }
    let host = target.endpoint.host();
    let down = |why: &str| {
        Some((
            log::Level::Warn,
            format!("The Sharplight server at {host} {why}; asking again"),
        ))
    };
    match after {
        LinkState::Off | LinkState::Connecting => None,
        LinkState::Connected(hello) => {
            let offered: Vec<&str> = hello.models.iter().map(|model| model.id.as_str()).collect();
            let offer = if offered.is_empty() {
                "none of the app's models".to_string()
            } else {
                offered.join(", ")
            };
            Some((
                log::Level::Info,
                format!("The Sharplight server at {host} answers; on offer: {offer}"),
            ))
        }
        LinkState::Down(Down::Refused(Refused::Unauthorized)) => {
            down("refuses the app's key (401 or 403)")
        }
        LinkState::Down(Down::Refused(other)) => down(&format!("refuses the app ({other:?})")),
        LinkState::Down(Down::Busy) => down("is busy (429)"),
        LinkState::Down(Down::Unreachable) => down("doesn't answer"),
        LinkState::Down(Down::NotAServer) => down("answers, but is not a Sharplight server"),
        LinkState::Down(Down::Invalid) => down("has an address the app can't ask"),
    }
}

/// Calls `told` each time `status` says that the link's state is another
/// one, until the link's task ends.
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

/// The models the server's model list gives, with the kind Sharplight
/// gives each; else why the server isn't one to use. A server that is busy says so (429, a full server or its
/// front's limit), and a front whose server is gone or restarts (502, 503,
/// 504) is a server that doesn't answer: the link asks both again in its
/// rhythm, and neither is "no Sharplight server".
async fn ask_models(
    http: &reqwest::Client,
    target: &SharplightTarget,
) -> Result<Vec<ListedModel>, Down> {
    let bearer = target.bearer().await.map_err(down_of)?;
    let response = authorized(http.get(target.endpoint.models()), bearer.as_deref())
        .timeout(MODELS_LIMIT)
        .send()
        .await
        .map_err(|error| {
            if error.is_builder() {
                Down::Invalid
            } else {
                Down::Unreachable
            }
        })?;
    match response.status().as_u16() {
        401 | 403 => return Err(Down::Refused(Refused::Unauthorized)),
        429 => return Err(Down::Busy),
        502..=504 => return Err(Down::Unreachable),
        200..=299 => {}
        _ => return Err(Down::NotAServer),
    }
    let list: ModelList = response.json().await.map_err(|_| Down::NotAServer)?;
    Ok(list
        .data
        .into_iter()
        .map(|model| ListedModel {
            name: model.id,
            kind: model.sharplight.and_then(|about| about.kind),
        })
        .collect())
}

/// The map at `address`, without the app's key: it is no part of the API.
async fn ask_map(http: &reqwest::Client, address: &str) -> Result<SpeechModelMap, String> {
    let response = http
        .get(address)
        .timeout(MAP_LIMIT)
        .send()
        .await
        .map_err(|error| format!("no answer: {}", kind_of(&error)))?;
    let status = response.status().as_u16();
    if !(200..=299).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    if response
        .content_length()
        .is_some_and(|length| length > danywhere_core::speech_model_map::MAP_MAX_BYTES as u64)
    {
        return Err(danywhere_core::speech_model_map::MapError::TooLarge.to_string());
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|error| format!("cut short: {}", kind_of(&error)))?;
    SpeechModelMap::parse(&bytes).map_err(|error| error.to_string())
}

/// OpenAI's model list, as far as the app reads it.
#[derive(Deserialize)]
struct ModelList {
    data: Vec<ModelEntry>,
}

#[derive(Deserialize)]
struct ModelEntry {
    id: String,
    /// What Sharplight adds of its own: the model's kind.
    #[serde(default)]
    sharplight: Option<SharplightAbout>,
}

#[derive(Deserialize)]
struct SharplightAbout {
    #[serde(default)]
    kind: Option<String>,
}

/// Why the link reaches no server, when a sign-in gives no token: a person
/// not unlocked, a sign-in that ended or one the server can't take is a
/// server that refuses the app, as a key it doesn't know is.
fn down_of(fault: BearerFault) -> Down {
    match fault {
        BearerFault::NotUnlocked | BearerFault::Expired | BearerFault::Misconfigured => {
            Down::Refused(Refused::Unauthorized)
        }
        BearerFault::Unreachable => Down::Unreachable,
        BearerFault::Busy => Down::Busy,
    }
}

/// `request` with `bearer`, where there is one.
fn authorized(request: reqwest::RequestBuilder, bearer: Option<&str>) -> reqwest::RequestBuilder {
    match bearer {
        Some(bearer) => request.bearer_auth(bearer),
        None => request,
    }
}

/// A Sharplight server's runs of whole pieces, as the core's `RunEngine`.
/// Cheap to clone; every clone is the same engine.
#[derive(Clone)]
pub struct SharplightRuns(Arc<Runs>);

struct Runs {
    client: SharplightClient,
    /// The model the last load found on offer.
    held: Mutex<Option<MapModel>>,
    /// Counts the cancels; a run stops at the first one after its start.
    cancels: watch::Sender<u64>,
}

impl SharplightRuns {
    fn held(&self) -> Option<MapModel> {
        self.0
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl RunEngine for SharplightRuns {
    /// Asks whether the server offers the model of the file `request` names
    /// for pieces; nothing is loaded anywhere. A server set a moment ago is
    /// given [`FIRST_ANSWER`] to answer its first model list.
    fn load(&self, request: &LoadRequest, _limit: Duration) -> Result<Loaded, LoadError> {
        let file = request
            .model
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let Some(catalog_id) = danywhere_core::catalog::catalog_id_of_file(file) else {
            return Err(format!("no model of the catalog has the file '{file}'").into());
        };
        let client = &self.0.client;
        if matches!(client.state(), LinkState::Connecting) {
            let mut status = client.0.status.subscribe();
            let _ = client.wait_for(async move {
                let _ = tokio::time::timeout(
                    FIRST_ANSWER,
                    status.wait_for(|status| !matches!(status.state, LinkState::Connecting)),
                )
                .await;
            });
        }
        let LinkState::Connected(hello) = client.state() else {
            return Err("no Sharplight server answers".to_string().into());
        };
        // The map holds only what the server lists, as the offer does.
        let map = client.map();
        let Some(model) = map
            .model_of(catalog_id)
            .filter(|model| model.whole)
            .cloned()
        else {
            return Err(format!(
                "the server '{}' lists no model that writes the text of {catalog_id}",
                hello.server
            )
            .into());
        };
        *self.0.held.lock().unwrap_or_else(PoisonError::into_inner) = Some(model.clone());
        Ok(Loaded {
            provider: "server".to_string(),
            device: hello.server,
            takes_vocabulary: model.takes_prompt,
            translates: model.translates,
            needs_language: model.needs_language,
        })
    }

    fn run(&self, pcm: &[f32], request: &RunRequest, limit: Duration) -> Result<RunText, RunError> {
        let Some(model) = self.held() else {
            return Err(RunError::Failed(
                "the server holds no model for this engine".to_string(),
            ));
        };
        let Some(target) = self.0.client.target() else {
            return Err(RunError::Unreachable {
                reason: "no Sharplight server is set".to_string(),
                sent: false,
            });
        };
        // Before the task starts: a cancel from here on is this run's.
        let mut cancels = self.0.cancels.subscribe();
        cancels.borrow_and_update();
        let piece = Piece::of(&model, request, pcm);
        let http = self.0.client.0.http.clone();
        let again = self.0.client.0.connect_again_after;
        self.0
            .client
            .wait_for(async move {
                let unsent = AtomicBool::new(false);
                tokio::select! {
                    outcome = tokio::time::timeout(limit, piece.send(&http, &target, again, &unsent)) => {
                        // The limit ended: the audio went out unless no
                        // connection was tried yet or the server refused the
                        // last one that was.
                        outcome.unwrap_or_else(|_| Err(RunError::Unreachable {
                            reason: format!("the server didn't answer within {} ms", limit.as_millis()),
                            sent: !unsent.load(Ordering::SeqCst),
                        }))
                    }
                    _ = cancels.changed() => Err(RunError::Cancelled),
                }
            })
            .unwrap_or_else(|| {
                Err(RunError::Failed(
                    "the run's task ended without an answer".to_string(),
                ))
            })
    }

    fn cancel(&self) {
        self.0.cancels.send_modify(|count| *count += 1);
    }

    fn unload(&self) {
        *self.0.held.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn failing(&self) -> bool {
        self.0.client.failing()
    }

    fn begin_run(&self, longest: usize) -> Option<Box<dyn RunAhead>> {
        let model = self.held()?;
        let target = self.0.client.target()?;
        Some(Box::new(spoken::SpokenPiece::begin(
            &self.0.client,
            model,
            target,
            longest,
            self.0.cancels.clone(),
        )))
    }
}

/// How long a run waits before it tries once more to connect.
const CONNECT_AGAIN_AFTER: Duration = Duration::from_millis(300);

/// One piece as it goes out: where to, and the form with its WAV.
struct Piece {
    translate: bool,
    boundary: String,
    body: Vec<u8>,
}

impl Piece {
    fn of(model: &MapModel, request: &RunRequest, pcm: &[f32]) -> Self {
        let boundary = boundary_for(pcm.len());
        Self {
            translate: request.translate && model.translates,
            body: multipart(&boundary, &fields_of(model, request), &wav_of(pcm)),
            boundary,
        }
    }

    /// Sends the piece to `target` and reads its text: once more, `again`
    /// later, after a connection that couldn't be made, and once more after a
    /// busy model. `unsent` says, for a caller whose limit ends first,
    /// that the audio didn't reach the server: no connection was tried yet,
    /// since the sign-in was still giving its token, or the server refused
    /// the last connection that was tried. A try that is still connecting
    /// then counts as refused too: the server refused a moment ago. A first
    /// try that hangs without being refused can't be told from one whose
    /// audio went out.
    async fn send(
        &self,
        http: &reqwest::Client,
        target: &SharplightTarget,
        again: Duration,
        unsent: &AtomicBool,
    ) -> Result<RunText, RunError> {
        let url = if self.translate {
            target.endpoint.translations()
        } else {
            target.endpoint.transcriptions()
        };
        // Once per piece: a token holds for minutes at least. Until it is
        // there, nothing has gone out.
        unsent.store(true, Ordering::SeqCst);
        let bearer = token_of(target).await?;
        unsent.store(false, Ordering::SeqCst);
        let mut connected_again = false;
        let mut asked_again = false;
        loop {
            let sent = authorized(http.post(&url), bearer.as_deref())
                .header(
                    reqwest::header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={}", self.boundary),
                )
                .body(self.body.clone())
                .send()
                .await;
            let response = match sent {
                Err(error) if error.is_connect() && !connected_again => {
                    unsent.store(true, Ordering::SeqCst);
                    connected_again = true;
                    tokio::time::sleep(again).await;
                    continue;
                }
                Err(error) => {
                    return Err(RunError::Unreachable {
                        reason: format!(
                            "the Sharplight server wasn't reached ({})",
                            kind_of(&error)
                        ),
                        sent: !error.is_connect(),
                    });
                }
                Ok(response) => {
                    unsent.store(false, Ordering::SeqCst);
                    response
                }
            };
            if response.status().as_u16() == 429 && !asked_again {
                asked_again = true;
                let seconds = response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.trim().parse().ok());
                tokio::time::sleep(wait_after_busy(seconds)).await;
                continue;
            }
            return text_of(response).await;
        }
    }
}

/// The form's text fields for a piece `model` runs as `request` says.
fn fields_of(model: &MapModel, request: &RunRequest) -> Vec<(&'static str, String)> {
    let mut fields = vec![
        ("model", model.name.clone()),
        ("response_format", "verbose_json".to_string()),
    ];
    if let Some(language) = request
        .language
        .as_deref()
        .filter(|language| !language.is_empty())
    {
        fields.push(("language", language.to_string()));
    }
    if model.takes_prompt {
        if let Some(prompt) = vocabulary_prompt(&request.vocabulary) {
            fields.push(("prompt", prompt));
        }
    }
    fields
}

/// A boundary of its own for the form of a piece of `samples`.
fn boundary_for(samples: usize) -> String {
    format!(
        "danywhere-piece-{:x}-{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|time| time.as_nanos())
            .unwrap_or_default(),
        samples
    )
}

/// The token a piece goes to `target` with.
async fn token_of(target: &SharplightTarget) -> Result<Option<String>, RunError> {
    target.bearer().await.map_err(|fault| match fault {
        BearerFault::Unreachable => RunError::Unreachable {
            reason: "the sign-in gives no token (unreachable)".to_string(),
            sent: false,
        },
        other => RunError::Failed(format!("the sign-in gives no token ({other:?})")),
    })
}

/// The text of a piece from the server's answer, or the answer's status and
/// error code.
async fn text_of(response: reqwest::Response) -> Result<RunText, RunError> {
    let status = response.status();
    if !status.is_success() {
        let code = response
            .json::<ErrorBody>()
            .await
            .ok()
            .and_then(|body| body.error.code)
            .filter(|code| is_code(code));
        return Err(RunError::Failed(match code {
            Some(code) => format!(
                "the Sharplight server answered {} ({code})",
                status.as_u16()
            ),
            None => format!("the Sharplight server answered {}", status.as_u16()),
        }));
    }
    let text: Transcript = response.json().await.map_err(|_| {
        RunError::Failed("the Sharplight server's answer holds no text".to_string())
    })?;
    Ok(RunText {
        text: text.text,
        language: text.language.filter(|language| !language.is_empty()),
    })
}

/// What failed on the way, without anything of the request.
fn kind_of(error: &reqwest::Error) -> &'static str {
    if error.is_connect() {
        "no connection"
    } else if error.is_timeout() {
        "no answer in time"
    } else if error.is_body() || error.is_decode() {
        "the answer broke off"
    } else {
        "the connection failed"
    }
}

/// Whether `code` is an error code, as the server names one, and not a
/// text that might hold words of the recording.
fn is_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 40
        && code
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.')
}

/// The text of a piece (`verbose_json` or `json`).
#[derive(Deserialize)]
struct Transcript {
    text: String,
    #[serde(default)]
    language: Option<String>,
}

/// OpenAI's error body, as far as the app reads it: its code.
#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Deserialize)]
struct ErrorDetail {
    #[serde(default)]
    code: Option<String>,
}

/// `pcm` (16 kHz mono) as a WAV file of 16-bit samples.
fn wav_of(pcm: &[f32]) -> Vec<u8> {
    let mut wav = wav_head(pcm.len());
    wav.extend_from_slice(&samples_of(pcm));
    wav
}

/// `pcm` as the 16-bit samples of a WAV file.
fn samples_of(pcm: &[f32]) -> Vec<u8> {
    pcm.iter()
        .flat_map(|sample| {
            let scaled = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
            scaled.to_le_bytes()
        })
        .collect()
}

/// The head of a WAV file of `samples` 16-bit samples (16 kHz mono).
fn wav_head(samples: usize) -> Vec<u8> {
    const RATE: u32 = 16_000;
    let data = (samples * 2) as u32;
    let mut wav = Vec::with_capacity(44);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    wav
}

/// A `multipart/form-data` body with `fields` and the WAV `file`.
fn multipart(boundary: &str, fields: &[(&str, String)], file: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(file.len() + 512);
    for (name, value) in fields {
        body.extend_from_slice(form_field(boundary, name, value).as_bytes());
    }
    body.extend_from_slice(&file_head(boundary));
    body.extend_from_slice(file);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(end_of_form(boundary).as_bytes());
    body
}

/// A text field of a form.
fn form_field(boundary: &str, name: &str, value: &str) -> String {
    format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
}

/// What stands before the WAV's bytes in a form; a line's end follows them.
fn file_head(boundary: &str) -> Vec<u8> {
    format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"piece.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
    )
    .into_bytes()
}

/// A form's last line.
fn end_of_form(boundary: &str) -> String {
    format!("--{boundary}--\r\n")
}

//! DanyWhere: the app's link to a Sharplight server
//! (`danywhere_core::sharplight_server`), the second kind of server beside a
//! DanyWhere server (`server_client`).
//!
//! Sharplight has no session: the link asks the model list
//! (`GET /models`), and the server keeps a line of each request, so the
//! link asks only when there is a reason: a dictation starts or
//! something else the person started uses the server
//! ([`SharplightClient::before_use`], when the last ask is older than
//! [`FRESH_FOR_USE`]), somebody opens the page Server, the page Models or
//! the onboarding or comes back to its window ([`SharplightClient::look`], every [`ASK_GAP`]
//! at most), or the server's address, the key or the sign-in changed
//! ([`SharplightClient::set_target`]). Neither the app's start nor time
//! passing is a reason; the same holds for the map and for the token.
//!
//! What the server offered last is kept for the target it came from, in
//! memory and in a file (`known.rs`), so a link that starts finds it there
//! and is connected at once. Without a known offer the link asks by itself,
//! at once and then less and less often after failures ([`RETRY_FIRST`]
//! doubled up to [`RETRY_MAX`]), until the server answers: a first start, a
//! new sign-in, a network not up yet, and a person the server hasn't let in
//! yet (`BearerFault::NotUnlocked`, which drops a known offer), who is to
//! hear from the system once it does. After an ended sign-in or a refused
//! key it waits for a reason. A dictation's start whose ask didn't reach
//! the server or found it busy has the link ask the same way until the
//! server answers, for [`RETRY_AFTER_USE`] from that start at most, so the
//! tray's line turns good again once the server is back. After that nothing
//! asks, and the failure is forgotten: the known offer counts again, as it
//! does after a start, until the next dictation finds out. A sign-in whose
//! dates say it has run its time ([`BearerSource::ended`]) is ended without
//! a request, at once and every [`SIGN_IN_CHECK`].
//!
//! What it offers is that list read through the app's table. The link's
//! state is the one a DanyWhere server's link has ([`LinkState`]), with the
//! server's host for its name, so the page Server, the tray and History say
//! the same of either kind. A failure older than [`FRESH_FOR_USE`] is set
//! aside when a dictation starts until the link asked again
//! ([`ServerLink::down`] says nothing meanwhile, a load waits for the
//! answer), while the tray keeps showing it ([`ServerLink::last_down`]).
//!
//! A piece of a recording goes out on its own (`POST /audio/transcriptions`,
//! a WAV of 16 kHz mono pcm16, [`SharplightRuns`]), within the run's time
//! limit:
//!
//! - who answered follows one rule, the same for the model list and the
//!   sign-in's exchange and renewal ([`answered_by`]): a page of something
//!   in between ([`in_between`]: a hotel's or a company's sign-in page,
//!   whatever its status) is a server that wasn't reached; else `429` and
//!   `503` are a busy server;
//! - a sign-in's token the server refuses with 401, although the app took
//!   it for valid, is renewed once and the request asked again, the same
//!   on every way with a token (the model list, a piece, a recording's
//!   live words, a chat request; `renewal.rs`); two refusals at once renew
//!   once; refused again, the refusal stands as any 401 does and the
//!   sign-in stays; a page of something in between renews nothing, and a
//!   key the person typed is never asked again;
//! - a model that is busy is waited for as the server says, briefly
//!   ([`danywhere_core::sharplight_server::wait_after_busy`]), and asked
//!   once more; busy again, the run fails and this computer runs the piece,
//!   and the model goes back to the server once the link reaches it;
//! - a piece the server or the sign-in refuses (an ended sign-in, an
//!   account not let in, a server busy again) has the link ask for the
//!   dictation, so what the person reads names why; a piece nothing else
//!   runs waits for that answer, which Escape ends; the reason is that
//!   dictation's alone ([`ServerLink::refused_piece`]): the next
//!   dictation's start and the tray's line follow the server;
//! - a connection that couldn't be made is tried once more; a server that
//!   isn't reached, or doesn't answer within the limit, wasn't reached
//!   ([`RunError::Unreachable`]), with whether the audio went out;
//! - an ask of the link that finds the server unreachable ends the wait
//!   ([`LOST_GRACE`] later), and so does one that finds it busy after a
//!   piece of the dictation got no answer within its wait
//!   ([`SharplightClient::piece_unanswered`]): a server that takes the connection and never
//!   answers costs a dictation no more than its start's ask may take
//!   ([`MODELS_LIMIT`], a sign-in's token included); where that ask was a
//!   dictation's and found the server unreachable or busy, the link tells
//!   the transcription ([`ServerLink::when_away`]), which takes a model the server
//!   holds back to this computer while the person still speaks (a look's ask
//!   and the retries after a dictation change nothing about the model), and
//!   once an ask reaches the server again it tells that too
//!   ([`ServerLink::when_reached_again`]), and the model goes back to the
//!   server at its next use; a piece that didn't reach the server while the
//!   link had it answering has the link ask for the dictation;
//! - a piece of a model that runs nowhere else ([`RunRequest::only_there`])
//!   has a server known to be away asked once more before it gives up;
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

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use clock::LinkClock;
use danywhere_core::post_process_place::ServerOffer;
use danywhere_core::server_protocol::{OfferedModel, Refused};
#[cfg(test)]
use danywhere_core::sharplight_server::ListedModel;
use danywhere_core::sharplight_server::{Endpoint, ServerKind};
use danywhere_core::speech_model_map::SpeechModelMap;
use danywhere_core::speech_server::{ServerDown, ServerLink};
use log::{error, info};
use serde::Deserialize;
use tokio::runtime::Handle;
use tokio::sync::watch;

use crate::server_client::{Down, LinkState, ServerState};
use form::{boundary_for, end_of_form, file_head, form_field, samples_of, wav_head};
use piece::{fields_of, text_of, token_of};
pub(crate) use renewal::Unauthorized;

#[cfg(test)]
mod answer_tests;
mod answered;
mod clock;
mod form;
mod known;
mod live;
mod model_list;
mod piece;
#[cfg(test)]
mod reason_tests;
mod renewal;
#[cfg(test)]
mod renewal_tests;
mod rhythm;
mod runs;
#[cfg(test)]
mod short_hold_tests;
mod spoken;
#[cfg(test)]
mod start_sound_tests;
#[cfg(any(test, feature = "test-support"))]
pub mod stub;
mod task;
#[cfg(test)]
mod tests;

pub(crate) use answered::in_between_by;
pub use answered::{answered_as, answered_by, in_between, Answered};
pub use live::{SharplightStreams, OPEN_LIMIT};
pub use rhythm::{Rhythm, LOOK_SPAN, SIGN_IN_CHECK, UNLOCK_LOOK_EVERY};
use runs::Runs;
pub use runs::SharplightRuns;
#[cfg(test)]
use task::state_line;
use task::{each_state, offer_in, poll};

/// How long the link keeps a connection to the server open that has
/// nothing to do: longer than [`FRESH_FOR_USE`], so a dictation that found
/// the last ask fresh finds that ask's connection still open when its
/// pieces and its post-processing ([`ChatAccess::connections`]) go out,
/// instead of paying a new TCP and TLS handshake (0.1 to 0.2 s, measured
/// 2026-12-11). reqwest's own default, named here because the link relies
/// on it.
pub const KEEP_OPEN: Duration = Duration::from_secs(90);

/// How long the link waits after an ask that failed, while it knows no
/// offer or somebody looks; each failure in a row doubles the wait, up to
/// [`RETRY_MAX`]: a server that comes back is used again soon after a short
/// failure, and one that stays away is asked every few minutes.
pub const RETRY_FIRST: Duration = Duration::from_secs(5);

/// The longest wait between two asks while the link reaches no server and
/// knows no offer.
pub const RETRY_MAX: Duration = Duration::from_secs(5 * 60);

/// The least time between two asks that somebody's look asked for: the
/// page Server or the onboarding when it opens or its window gets the focus
/// again ([`SharplightClient::look`]), and the same server set again.
pub const ASK_GAP: Duration = Duration::from_secs(10);

/// How old the last ask may be for a dictation that starts
/// ([`SharplightClient::before_use`]); older, and the link asks at once,
/// so the dictation finds what the server offers now and a connection open
/// for up to [`KEEP_OPEN`] minus this of speaking.
pub const FRESH_FOR_USE: Duration = Duration::from_secs(30);

/// So many asks must fail in a row before the link says that it keeps
/// failing.
const FAILING_AFTER: u32 = 3;

/// How long a load waits for the first answer of a server set a moment ago,
/// or for the fresh answer after a failure a dictation's start set aside.
const FIRST_ANSWER: Duration = Duration::from_secs(3);

/// How long one ask for the model list may take, the sign-in's token
/// included: also the longest a dictation that ended before its start's
/// ask answered waits to learn that the server isn't reached.
pub const MODELS_LIMIT: Duration = Duration::from_secs(5);

/// How long after a dictation's start ([`SharplightClient::before_use`])
/// the link goes on asking by itself, in the retry rhythm, a server that
/// ask found unreachable or busy: the tray's and the footer's line turn
/// good again soon after the server is back, without another dictation. The
/// server learns nothing new from it: the dictation already showed that the
/// computer runs.
pub const RETRY_AFTER_USE: Duration = Duration::from_secs(10 * 60);

/// How old the map of which model writes which language
/// (`speech-models.json` beside the API) may be for an ask to leave it
/// unread. An ask reads it at once whenever it reaches a server it didn't
/// reach the ask before: with another server, after a sign-in. A map kept
/// from before counts as read at the start.
pub const MAP_EVERY: Duration = Duration::from_secs(5 * 60);

/// How long reading that map may take.
const MAP_LIMIT: Duration = Duration::from_secs(5);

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
    /// The server refused `token` (401), a token this source gave and still
    /// took for valid (its clock or the server's, a token the server took
    /// back): a new one, renewed now. Where another request's refusal of
    /// the same token renewed it meanwhile, that one: two refusals at once
    /// renew once. `token` itself, unchanged, where the sign-in it came
    /// from is no longer the one in use (signed out, another server or
    /// person): nothing is renewed, and the refusal stands.
    fn renew_refused(&self, token: &str) -> BearerFuture<'_>;
    /// Whether the sign-in has run its time or is gone, as the app knows it
    /// without any request (from the sign-in's dates).
    fn ended(&self) -> bool {
        false
    }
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

    /// The target as the kept offer names it: a hash of the server's
    /// address with the key or the sign-in's identity, which says neither.
    fn fingerprint(&self) -> String {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(b"danywhere sharplight offer\n");
        hash.update(self.endpoint.base().as_bytes());
        match &self.credential {
            Credential::Key(key) => {
                hash.update(b"\nkey\n");
                hash.update(key.as_bytes());
            }
            Credential::SignedIn { identity, .. } => {
                hash.update(b"\nsign-in\n");
                hash.update(identity.as_bytes());
            }
        }
        hash.finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    /// Whether the target's sign-in has run its time, as its dates say
    /// without a request; never for a key.
    fn ended(&self) -> bool {
        match &self.credential {
            Credential::Key(_) => false,
            Credential::SignedIn { source, .. } => source.ended(),
        }
    }

    /// What the next request carries as `Authorization: Bearer`: `None`
    /// without a key or a sign-in. A sign-in gives its token on a task of
    /// its own: whoever stops waiting for it doesn't end a renewal under
    /// way, since a provider that hands out a new refresh token with each
    /// renewal (Dex) may have taken the old one back already.
    async fn bearer(&self) -> Result<Option<String>, BearerFault> {
        match &self.credential {
            Credential::Key(key) if key.is_empty() => Ok(None),
            Credential::Key(key) => Ok(Some(key.clone())),
            Credential::SignedIn { source, .. } => {
                let source = Arc::clone(source);
                tokio::spawn(async move { source.bearer().await })
                    .await
                    .unwrap_or(Err(BearerFault::Unreachable))
                    .map(Some)
            }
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
    /// The server and the sign-in or key `bearer` was given for: a token
    /// renewed for a refusal goes to this server only
    /// ([`SharplightClient::chat_refused`]). `None` renews nothing.
    made_for: Option<SharplightTarget>,
}

impl ChatAccess {
    /// Access to the server at `base` with `bearer` over `connections`,
    /// made for no target of the link's: a refusal of it renews nothing.
    pub fn new(base: String, bearer: Option<String>, connections: reqwest::Client) -> Self {
        Self {
            base,
            bearer,
            connections,
            made_for: None,
        }
    }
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

/// Where the link stands, and how its asks went.
#[derive(Debug, Clone)]
struct Status {
    state: LinkState,
    /// The asks that failed in a row.
    failures: u32,
    /// Why the sign-in gave no token at the last ask, if it didn't.
    fault: Option<BearerFault>,
    /// When the last ask ended; `None` before the first, also while the
    /// state comes from a kept offer.
    asked_at: Option<std::time::Instant>,
    /// A dictation's start set the failure aside as too old to decide
    /// anything, until the link asked again.
    set_aside: bool,
    /// An ask is under way.
    asking: bool,
    /// A dictation, or something else the person started, waits for what
    /// the ask under way or the next one finds
    /// ([`SharplightClient::before_use`]).
    use_waits: bool,
    /// The last ask answered such a wait: what it found is the
    /// dictation's, which a server found unreachable hands its model back
    /// for ([`ServerLink::when_away`]); a look's ask and the retries
    /// after a dictation aren't.
    for_use: bool,
    /// The last ask reached the server where the link didn't before (it
    /// was down, or knew nothing yet), or the link forgot a failure
    /// nothing asks about any more: [`ServerLink::when_reached_again`].
    reached_anew: bool,
    /// Why the server refused a dictation's last piece while its model
    /// list answered or got no answer (busy, a page in between, a token
    /// refused), and when:
    /// what the end of that dictation says ([`ServerLink::refused_piece`]),
    /// until a piece goes through (also one sent while it was spoken), the
    /// next dictation begins ([`SharplightClient::before_use`]), an ask
    /// reaches the server where the link
    /// had it down, the link's target changes or [`PIECE_FAULT_HOLDS`]
    /// passed ([`SharplightClient::piece_refused`]). Never what shows where
    /// the next dictation goes.
    piece_fault: Option<(ServerDown, std::time::Instant)>,
    /// A piece of a dictation got no answer within the wait for it alone
    /// ([`SharplightClient::piece_unanswered`]): a server the link finds
    /// busy then counts as away for the runs that wait for it, as one it
    /// doesn't reach does ([`Status::given_up`]), since a busy server that
    /// left the piece unanswered so far will hardly answer it soon. Until
    /// a piece goes through or the next dictation begins
    /// ([`SharplightClient::piece_taken`]).
    piece_unanswered: bool,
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

impl Status {
    /// No server is set.
    fn off() -> Self {
        Self {
            state: LinkState::Off,
            failures: 0,
            fault: None,
            asked_at: None,
            set_aside: false,
            asking: false,
            use_waits: false,
            for_use: false,
            reached_anew: false,
            piece_fault: None,
            piece_unanswered: false,
            listed: Vec::new(),
            map: no_map(),
        }
    }

    /// Why no server is used now, as the start of a dictation may see it.
    fn down(&self) -> Option<ServerDown> {
        if self.set_aside {
            None
        } else {
            self.state.server_down()
        }
    }

    /// Why no dictation goes to the server as the link last found it: its
    /// state's reason, a failure a dictation's start set aside included.
    fn last_down(&self) -> Option<ServerDown> {
        self.state.server_down()
    }

    /// While the server answers, or isn't reached any more, why it refused
    /// the last piece. Where it answers the link with a refusal of its own
    /// (busy, the key), that is the newer word.
    fn refused_piece(&self) -> Option<ServerDown> {
        let says_nothing_newer = match self.last_down() {
            None => matches!(self.state, LinkState::Connected(_)),
            Some(down) => down == ServerDown::Unreachable,
        };
        says_nothing_newer
            .then_some(self.piece_fault)
            .flatten()
            .map(|(fault, _)| fault)
    }

    /// What a follower of the link's state shows: the state, and why.
    fn shown(&self) -> (LinkState, Option<ServerDown>) {
        (self.state.clone(), self.last_down())
    }

    /// Whether the link knows that the server isn't reached, from an ask
    /// whose failure no dictation's start set aside: a run that waits for
    /// the server ends then, and a model it holds comes back here.
    fn unreachable(&self) -> bool {
        !self.set_aside && matches!(self.state, LinkState::Down(Down::Unreachable))
    }

    /// Why a run that waits for the server stops waiting now: the link
    /// knows that the server isn't reached ([`unreachable`](Self::unreachable)),
    /// or, after a piece of the dictation got no answer within its wait
    /// (`piece_unanswered`), that it is busy, from an ask no dictation's
    /// start set aside. `None` while the run waits on.
    fn given_up(&self) -> Option<ServerDown> {
        if self.unreachable() {
            Some(ServerDown::Unreachable)
        } else if self.piece_unanswered
            && !self.set_aside
            && matches!(self.state, LinkState::Down(Down::Busy))
        {
            Some(ServerDown::Busy)
        } else {
            None
        }
    }

    /// Whether a run of a model whose files are here hands the server of
    /// `target` its audio now, by the core's one rule
    /// (`danywhere_core::server_sign::run_hands_audio`), which the
    /// overlay's sign asks too: not while the link found the server away
    /// for any reason (not reached, busy, the key or the token refused, a
    /// person not let in), a failure a dictation's start set aside
    /// included ([`ServerLink::last_down`]), nor once the sign-in has ended.
    fn hands_audio(&self, target: &SharplightTarget) -> bool {
        danywhere_core::server_sign::run_hands_audio(
            ServerKind::Sharplight,
            self.last_down(),
            target.ended() || self.fault == Some(BearerFault::Expired),
        )
    }

    /// Whether the link knows, from an ask no dictation's start set aside,
    /// that the server isn't reached or is busy: either way a model whose
    /// files are here comes back to this computer while the person still
    /// speaks ([`ServerLink::when_away`]).
    fn away_now(&self) -> bool {
        !self.set_aside && matches!(self.state, LinkState::Down(Down::Unreachable | Down::Busy))
    }

    /// Whether the server wasn't reached or was busy, the failures the link
    /// retries for a while after a dictation's start: not a refused key, an
    /// ended sign-in or a person not let in.
    fn away(&self) -> bool {
        matches!(self.state, LinkState::Down(Down::Unreachable | Down::Busy))
            && matches!(
                self.fault,
                None | Some(BearerFault::Unreachable | BearerFault::Busy)
            )
    }

    /// Whether the link asks again by itself after this failure when it
    /// knows no offer: not after a refused key or an ended sign-in.
    fn retries(&self) -> bool {
        match (&self.state, self.fault) {
            (LinkState::Down(_), Some(fault)) => matches!(
                fault,
                BearerFault::NotUnlocked | BearerFault::Unreachable | BearerFault::Busy
            ),
            (LinkState::Down(down), None) => !matches!(down, Down::Refused(_)),
            _ => false,
        }
    }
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
    /// The clock the rhythm runs on.
    clock: LinkClock,
    /// What somebody wished since the link last looked: that it ask now if
    /// its last ask is older than this; `None` while nobody wished anything.
    wish: watch::Sender<Option<Duration>>,
    /// What the server offered last, for the target it came from.
    known: known::KnownOffers,
    /// When somebody looked last, in front ([`SharplightClient::look`]).
    looked: Mutex<Option<std::time::Instant>>,
    /// When a dictation, or something else the person started, last said
    /// that it is about to use the server ([`SharplightClient::before_use`]).
    used: Mutex<Option<std::time::Instant>>,
}

/// The app's link to a Sharplight server. Cheap to clone; every clone is
/// the same link.
#[derive(Clone)]
pub struct SharplightClient(Arc<Shared>);

impl SharplightClient {
    /// The client as the app runs it, on a thread and a runtime of its own,
    /// keeping what the server offers in memory only.
    pub fn start() -> Self {
        Self::start_keeping(None)
    }

    /// [`start`](Self::start), keeping what the server offered last in
    /// `offer_file` too (`None`: in memory only), where the next start finds
    /// it.
    pub fn start_keeping(offer_file: Option<std::path::PathBuf>) -> Self {
        Self::start_polling(Rhythm::APP, CONNECT_AGAIN_AFTER, offer_file)
    }

    /// [`start`](Self::start) in `rhythm`, for the tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn start_with(rhythm: Rhythm) -> Self {
        Self::start_polling(rhythm, CONNECT_AGAIN_AFTER, None)
    }

    /// [`start_keeping`](Self::start_keeping) in `rhythm`, for the tests.
    #[cfg(test)]
    pub(crate) fn start_keeping_with(rhythm: Rhythm, offer_file: &std::path::Path) -> Self {
        Self::start_polling(rhythm, CONNECT_AGAIN_AFTER, Some(offer_file.to_path_buf()))
    }

    /// [`start`](Self::start), asking every `every` whether or not a server
    /// answers, for the tests.
    #[cfg(test)]
    fn start_polling_every(every: Duration) -> Self {
        Self::start_polling(Rhythm::every(every), CONNECT_AGAIN_AFTER, None)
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
            None,
        )
    }

    /// [`start_polling_every`](Self::start_polling_every), with a run that
    /// waits `again` before it tries once more to connect, for the tests.
    #[cfg(test)]
    fn start_connecting_again_after(every: Duration, again: Duration) -> Self {
        Self::start_polling(Rhythm::every(every), again, None)
    }

    /// [`start_keeping_with`](Self::start_keeping_with) on a clock the test
    /// moves, which it gives back; `None`: in memory only.
    #[cfg(test)]
    pub(crate) fn start_moved(
        rhythm: Rhythm,
        offer_file: Option<&std::path::Path>,
    ) -> (Self, LinkClock) {
        let clock = LinkClock::moved();
        let client = Self::start_polling_on(
            rhythm,
            CONNECT_AGAIN_AFTER,
            offer_file.map(std::path::Path::to_path_buf),
            clock.clone(),
        );
        (client, clock)
    }

    fn start_polling(
        rhythm: Rhythm,
        connect_again_after: Duration,
        offer_file: Option<std::path::PathBuf>,
    ) -> Self {
        Self::start_polling_on(
            rhythm,
            connect_again_after,
            offer_file,
            LinkClock::default(),
        )
    }

    fn start_polling_on(
        rhythm: Rhythm,
        connect_again_after: Duration,
        offer_file: Option<std::path::PathBuf>,
        clock: LinkClock,
    ) -> Self {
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
        let (status, _) = watch::channel(Status::off());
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
            clock,
            wish,
            known: known::KnownOffers::open(offer_file),
            looked: Mutex::new(None),
            used: Mutex::new(None),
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

    /// Names the server to ask, or with `None` that there is none. Another
    /// address, key or sign-in is asked at once, unless its offer is known;
    /// the offer of any other target is forgotten, in the file too (signing
    /// out removes it).
    pub fn set_target(&self, target: Option<SharplightTarget>) {
        let fingerprint = target.as_ref().map(SharplightTarget::fingerprint);
        self.0.known.forget_unless(fingerprint.as_deref());
        self.0.target.send_replace(target);
        self.0.clock.poked();
    }

    /// Somebody looks at what the server offers: the page Server, the page
    /// Models or the onboarding asks the link's state every few seconds
    /// while it is open; `in_front`: its window is shown and has the
    /// focus. A look begins when the page opens or its window gets the focus again (no
    /// look in front for the rhythm's `look_span`, [`LOOK_SPAN`]) and has
    /// the link ask, unless it asked less than the rhythm's `gap`
    /// ([`ASK_GAP`]) ago. While the look goes on the link asks again only
    /// while the server isn't reached, in the retry rhythm, so the page
    /// turns good by itself once the server is back; while the server
    /// doesn't let the person in yet, at least every [`UNLOCK_LOOK_EVERY`],
    /// so "You're in" comes soon to whoever waits for it. A window behind others
    /// looks at nothing. Nothing while no server is set.
    pub fn look(&self, in_front: bool) {
        if !in_front || self.0.target.borrow().is_none() {
            return;
        }
        let rhythm = self.0.rhythm;
        let begins = {
            let mut looked = self.0.looked.lock().unwrap_or_else(PoisonError::into_inner);
            let begins = looked.is_none_or(|at| self.0.clock.since(at) > rhythm.look_span);
            *looked = Some(self.0.clock.now());
            begins
        };
        if begins {
            self.wish(rhythm.gap);
            return;
        }
        let again = {
            let status = self.0.status.borrow();
            status.retries().then(|| {
                let retry = rhythm.retry_after(status.failures);
                // Whoever waits in front of the page to be let in hears of
                // it within a minute.
                let retry = if status.fault == Some(BearerFault::NotUnlocked) {
                    retry.min(rhythm.unlock_look)
                } else {
                    retry
                };
                retry.max(rhythm.gap)
            })
        };
        if let Some(again) = again {
            self.wish(again);
        }
    }

    /// A dictation is about to use the server, or something else the person
    /// started ("Transcribe Again", post-processing again in History): the
    /// link asks at once when its last ask is older than the rhythm's
    /// `fresh_for_use` ([`FRESH_FOR_USE`]), so the dictation finds what the
    /// server offers now and a connection open. A failure that old counts as
    /// not known yet until that ask answered: [`ServerLink::down`] and
    /// [`failing`](Self::failing) leave it out, and a load waits for the
    /// answer ([`FIRST_ANSWER`]); a sign-in that ended stays ended. Call it
    /// before anything reads the link for the dictation. Nothing while no
    /// server is set.
    ///
    /// Where that ask doesn't reach the server or finds it busy, the link
    /// goes on asking by itself in the retry rhythm until the server
    /// answers, for the rhythm's `after_use` ([`RETRY_AFTER_USE`]) from
    /// here at most, so the tray's line turns good again once the server is
    /// back.
    ///
    /// What the ask under way or this one finds is the dictation's: where
    /// it finds the server unreachable, the link tells
    /// ([`ServerLink::when_away`]), and a model the server holds
    /// comes back here. A look's ask that is under way when the dictation
    /// starts answers for it as well.
    pub fn before_use(&self) {
        // Why the server refused the last dictation's piece is that
        // dictation's: it says nothing of this one.
        self.piece_taken();
        self.about_to_use(self.0.rhythm.fresh_for_use);
    }

    /// [`before_use`](Self::before_use), asking when the last ask is older
    /// than `ask_if_older`.
    fn about_to_use(&self, ask_if_older: Duration) {
        let fresh_for_use = self.0.rhythm.fresh_for_use;
        let clock = &self.0.clock;
        let wanted = self.0.target.borrow().is_some();
        *self.0.used.lock().unwrap_or_else(PoisonError::into_inner) = Some(self.0.clock.now());
        let mut asking = false;
        self.0.status.send_if_modified(|status| {
            let older =
                |at_most: Duration| status.asked_at.is_none_or(|at| clock.since(at) >= at_most);
            asking = status.asking;
            if wanted && (status.asking || older(ask_if_older)) {
                status.use_waits = true;
            }
            let aside = older(fresh_for_use)
                && !status.set_aside
                && matches!(status.state, LinkState::Down(_))
                && status.fault != Some(BearerFault::Expired);
            if aside {
                status.set_aside = true;
            }
            aside
        });
        // The ask under way answers: a wish now would ask once more after it.
        if !asking || !ask_if_older.is_zero() {
            self.wish(ask_if_older);
        }
    }

    /// A piece of a dictation didn't reach the server although the link
    /// had it answering: the link asks at once, for the dictation, so it
    /// learns whether the server is away (and retries it then, as after a
    /// dictation's start), and tells once it reaches it again
    /// ([`ServerLink::when_reached_again`]), which lets the model the piece
    /// handed back here go back to the server.
    fn piece_lost(&self) {
        if self.0.status.borrow().given_up().is_none() {
            self.about_to_use(Duration::ZERO);
        }
    }

    /// A piece of a dictation got no answer within the wait for it alone,
    /// and goes on: the link asks as after a lost piece
    /// ([`piece_lost`](Self::piece_lost)), and where it finds the server
    /// busy, the runs that wait for it end as where it isn't reached
    /// ([`until_given_up`](Self::until_given_up)). A server busy only for a
    /// moment is no more away for it than for any dictation: until the
    /// link's next ask that reaches it, and a model it handed back stays
    /// here for a minute first (`BACK_AFTER_REFUSAL` of the transcription),
    /// as after any busy server.
    fn piece_unanswered(&self) {
        self.0
            .status
            .send_if_modified(|status| !std::mem::replace(&mut status.piece_unanswered, true));
        self.piece_lost();
    }

    /// The server, the sign-in or something in between refused a piece of
    /// a dictation as `fault` says: the link keeps why for
    /// [`PIECE_FAULT_HOLDS`] (a server whose model list answers names it
    /// then, [`ServerLink::last_down`]) and, where `ask`, asks at once, for
    /// the dictation, so the tray's and the footer's line say why where
    /// the list doesn't answer either, as the notice does.
    fn piece_refused(&self, fault: ServerDown, ask: bool) {
        let clock = self.0.clock.clone();
        let at = clock.now();
        self.0.status.send_modify(|status| {
            status.piece_fault = Some((fault, at));
        });
        let status = self.0.status.clone();
        self.0.tasks.spawn(async move {
            clock.sleep_until(at + PIECE_FAULT_HOLDS).await;
            status.send_if_modified(|status| {
                let ended = status.piece_fault.is_some_and(|(_, since)| since == at);
                if ended {
                    status.piece_fault = None;
                }
                ended
            });
        });
        if ask {
            self.about_to_use(Duration::ZERO);
        }
    }

    /// The server wrote a piece, or another dictation begins: a refusal
    /// before it no longer says why.
    fn piece_taken(&self) {
        self.0.status.send_if_modified(|status| {
            let unanswered = std::mem::take(&mut status.piece_unanswered);
            status.piece_fault.take().is_some() || unanswered
        });
    }

    /// Asks the server once more, for a run nothing else could take, and
    /// gives whether it is reached: a server away when the dictation
    /// started may be back when its recording ended, before the link asked
    /// again by itself. An ask under way answers for it.
    fn reached_after_all(&self) -> impl std::future::Future<Output = bool> + Send + 'static {
        let mut status = self.0.status.subscribe();
        let before = status.borrow_and_update().asked_at;
        // The list, and the map a server reached anew is asked for.
        let limit = self.0.rhythm.models_limit + MAP_LIMIT;
        self.about_to_use(Duration::ZERO);
        async move {
            let answered = status.wait_for(|status| status.asked_at != before);
            tokio::time::timeout(limit, answered)
                .await
                .is_ok_and(|status| {
                    status.is_ok_and(|now| matches!(now.state, LinkState::Connected(_)))
                })
        }
    }

    /// Has the link ask now if its last ask is older than `at_most`; of two
    /// wishes before the link looks, the stricter one holds.
    fn wish(&self, at_most: Duration) {
        self.0.wish.send_modify(|wish| {
            *wish = Some(wish.map_or(at_most, |before| before.min(at_most)));
        });
        self.0.clock.poked();
    }

    /// Whether somebody looks in front now ([`look`](Self::look)).
    fn looked_at(&self) -> bool {
        let looked = self.0.looked.lock().unwrap_or_else(PoisonError::into_inner);
        looked.is_some_and(|at| self.0.clock.since(at) <= self.0.rhythm.look_span)
    }

    /// Waits until the link knows that the server isn't reached, or that
    /// it is busy after a piece went unanswered ([`Status::given_up`]),
    /// from an ask whose failure no dictation's start set aside (at once
    /// where it knows already), and [`LOST_GRACE`] after that: what waits
    /// for the server stops waiting then. Gives which of the two it was.
    fn until_given_up(&self) -> impl std::future::Future<Output = ServerDown> + Send + 'static {
        let mut status = self.0.status.subscribe();
        async move {
            let away = status
                .wait_for(|now| now.given_up().is_some())
                .await
                .map(|now| now.given_up().unwrap_or(ServerDown::Unreachable));
            let Ok(away) = away else {
                // The link went: nothing will answer.
                return std::future::pending().await;
            };
            tokio::time::sleep(LOST_GRACE).await;
            away
        }
    }

    /// Calls `told` after each ask, and each failure forgotten, that leaves
    /// the link in a status `tells` holds for, on the link's runtime, for as
    /// long as it runs.
    fn after_each_ask(
        &self,
        told: Arc<dyn Fn() + Send + Sync>,
        tells: impl Fn(&Status) -> bool + Send + 'static,
    ) {
        let mut status = self.0.status.subscribe();
        let mut seen = status.borrow_and_update().asked_at;
        self.0.tasks.spawn(async move {
            while status.changed().await.is_ok() {
                let (asked_at, tell) = {
                    let now = status.borrow_and_update();
                    (now.asked_at, tells(&now))
                };
                if asked_at != seen {
                    seen = asked_at;
                    if tell {
                        told();
                    }
                }
            }
        });
    }

    /// Whether the link knows now that the server isn't reached
    /// ([`until_given_up`](Self::until_given_up) waits for it, among
    /// others).
    fn unreachable(&self) -> bool {
        self.0.status.borrow().unreachable()
    }

    /// For tests: no ask is under way, none is wished for and nothing waits
    /// for one. Unlike [`ServerLink::once_settled`], a wish the link let go
    /// without an ask (its last ask was recent enough) counts as nothing
    /// coming. Not a promise that no request is on its way: the link takes
    /// a wish a moment before it marks its ask as under way, and in that
    /// moment an ask nobody waits for (`use_waits` unset) reads as quiet. A
    /// test that has a dictation's start ask, which sets `use_waits`, or
    /// whose link asked before and will not ask again for a while, as the
    /// first dictation's do with the app's 30 s, doesn't meet that moment.
    #[cfg(any(test, feature = "test-support"))]
    pub fn quiet(&self) -> bool {
        let status = self.0.status.borrow();
        !status.asking && !status.use_waits && self.0.wish.borrow().is_none()
    }

    /// For tests on a clock they move ([`start_moved`](Self::start_moved)):
    /// what the link said when it began to wait, while it waits for nothing
    /// but that clock, its target and wishes, having taken in all that was
    /// handed to it (the target set last among it) and asking nothing.
    #[cfg(test)]
    pub(crate) fn resting(&self) -> Option<clock::Rest> {
        let rest = self.0.clock.rest()?;
        let target = self
            .0
            .target
            .borrow()
            .as_ref()
            .map(SharplightTarget::fingerprint);
        let taken_in = rest.pokes == self.0.clock.pokes() && rest.target == target;
        (taken_in && !self.0.status.borrow().asking).then_some(rest)
    }

    /// For tests: the clock the link's rhythm runs on.
    #[cfg(test)]
    pub(crate) fn clock(&self) -> LinkClock {
        self.0.clock.clone()
    }

    /// For tests: waits on the link's runtime until the tasks there that
    /// were woken before, such as those that tell what an ask found
    /// ([`after_each_ask`](Self::after_each_ask)), had their turn.
    #[cfg(test)]
    pub(crate) fn others_had_their_turn(&self) {
        self.wait_for(async {
            for _ in 0..2 {
                tokio::task::yield_now().await;
            }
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
    /// as the tray's menu does. An ask that answers as the one before it
    /// changes no state, and tells nothing. A state the link takes after
    /// this call is told even when it comes before `told`'s first run, as a
    /// link connected from a kept offer does: subscribe before the target is
    /// set.
    pub fn when_state_changes(&self, told: impl Fn() + Send + 'static) {
        danywhere_core::runtime::spawn(self.follow_states(told));
    }

    /// What [`when_state_changes`](Self::when_state_changes) runs: calls
    /// `told` each time the link's state changes from the one it has now,
    /// at the call, not at the future's first run. A link connected from a
    /// kept offer gets there within microseconds of its target; a follower
    /// that subscribed before is told of it however soon after that it runs.
    fn follow_states(&self, told: impl Fn()) -> impl std::future::Future<Output = ()> {
        let mut status = self.0.status.subscribe();
        let seen = status.borrow_and_update().shown();
        each_state(status, seen, told)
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

    /// Whether the link keeps failing to reach the server; not while a
    /// dictation's start set its failure aside.
    pub fn failing(&self) -> bool {
        let status = self.0.status.borrow();
        self.0.target.borrow().is_some() && !status.set_aside && status.failures >= FAILING_AFTER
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
                made_for: Some(target),
            })
        }
    }

    /// What follows the server's 401 to a chat request made with `access`,
    /// where `renewed` says that its token was renewed for a refusal
    /// already ([`SharplightTarget::after_unauthorized`]): the access to ask
    /// once more with, a sign-in's token renewed; `None` where the refusal
    /// stands (a key the person typed, a second refusal, or a server or
    /// sign-in the settings changed meanwhile: a token renewed goes only to
    /// the server it was exchanged for, and only while the link still asks
    /// that one); else why the sign-in gives no token. A sign-in that has
    /// ended has the link ask once more, so that it says so, without
    /// anything going to the server.
    pub fn chat_refused(
        &self,
        access: &ChatAccess,
        renewed: bool,
    ) -> impl std::future::Future<Output = Result<Option<ChatAccess>, ChatAccessFault>> + Send + 'static
    {
        let link = self.clone();
        let access = access.clone();
        async move {
            let Some(made_for) = access.made_for.clone() else {
                return Ok(None);
            };
            let still_asked = |link: &SharplightClient| {
                link.target().as_ref() == Some(&made_for) && made_for.endpoint.base() == access.base
            };
            if !still_asked(&link) {
                info!("The Sharplight server or its sign-in changed since the chat request went");
                return Ok(None);
            }
            match made_for
                .after_unauthorized(access.bearer.as_deref(), renewed)
                .await
            {
                Unauthorized::AskAgain(_) if !still_asked(&link) => {
                    info!(
                        "The Sharplight server or its sign-in changed during the renewal; \
                         the renewed token goes nowhere"
                    );
                    Ok(None)
                }
                Unauthorized::AskAgain(token) => Ok(Some(ChatAccess {
                    bearer: Some(token),
                    ..access
                })),
                Unauthorized::Stands => Ok(None),
                Unauthorized::NoToken(fault) => {
                    if fault == BearerFault::Expired {
                        link.wish(Duration::ZERO);
                    }
                    Err(ChatAccessFault::SignIn(fault))
                }
            }
        }
    }

    /// Runs `task` on the link's runtime, where its asks and its runs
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

/// Keeps `listed` (the names of a model list, with their kinds) in `file`
/// as what `target` offered, for a link that starts with it, for the tests.
#[cfg(test)]
pub(crate) fn keep_offer_in(
    file: &std::path::Path,
    target: &SharplightTarget,
    listed: &[(&str, Option<&str>)],
) {
    known::KnownOffers::open(Some(file.to_path_buf())).keep(known::KnownOffer {
        target: target.fingerprint(),
        listed: listed
            .iter()
            .map(|(name, kind)| ListedModel {
                name: name.to_string(),
                kind: kind.map(str::to_string),
            })
            .collect(),
        map: None,
    });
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

    /// The map while the link is connected, read with one borrow: a second
    /// one while a change waits for the first would wait for that change,
    /// which waits for the first.
    fn speech_map(&self) -> Option<Arc<SpeechModelMap>> {
        let status = self.0.status.borrow();
        matches!(status.state, LinkState::Connected(_)).then(|| Arc::clone(&status.map))
    }

    /// A sign-in the server doesn't take reads as a key it refuses
    /// (`down_of`); which of them, the app's sign-in says. Nothing for a
    /// failure a dictation's start set aside until the link asked again.
    fn down(&self) -> Option<ServerDown> {
        self.0.status.borrow().down()
    }

    /// Also a failure a dictation's start set aside: the tray's line stays.
    fn last_down(&self) -> Option<ServerDown> {
        self.0.status.borrow().last_down()
    }

    /// While the server answers or isn't reached any more, why it refused
    /// the last piece ([`SharplightClient::piece_refused`]).
    fn refused_piece(&self) -> Option<ServerDown> {
        self.0.status.borrow().refused_piece()
    }

    /// Each ask a dictation waited for ([`SharplightClient::before_use`])
    /// that finds the server unreachable or busy tells, once it is done;
    /// not a look's ask, nor the asks after a dictation. On the link's
    /// runtime, for as long as the link runs.
    fn when_away(&self, told: Arc<dyn Fn() + Send + Sync>) {
        self.after_each_ask(told, |status| status.for_use && status.away_now());
    }

    /// Waits on the link's runtime for the ask under way or wished for (a
    /// failed piece's, [`SharplightClient::piece_refused`]), the list's and
    /// the map's limits at most; at once where none is.
    fn once_settled(&self, told: Box<dyn FnOnce() + Send>) {
        let mut status = self.0.status.subscribe();
        // `use_waits` too: the link takes a wish before it marks its ask
        // as under way, and a failed piece's wish set it before either.
        let (asking, before) = {
            let now = status.borrow_and_update();
            (now.asking || now.use_waits, now.asked_at)
        };
        if !asking && self.0.wish.borrow().is_none() {
            told();
            return;
        }
        let limit = self.0.rhythm.models_limit + MAP_LIMIT;
        self.0.tasks.spawn(async move {
            let answered = status.wait_for(|now| now.asked_at != before && !now.asking);
            let _ = tokio::time::timeout(limit, answered).await;
            told();
        });
    }

    /// Each ask that reaches the server where the link knew it down or knew
    /// nothing yet, and each ask a dictation waited for that finds it
    /// answering, tells once it is done: a piece that didn't reach the
    /// server may have handed a model back while the link still had it
    /// answering. A failure forgotten because nothing asks about it any
    /// more tells too: the next dictation is to try the server first, as
    /// the first one after a start does. On the link's runtime, for as long
    /// as the link runs.
    fn when_reached_again(&self, told: Arc<dyn Fn() + Send + Sync>) {
        self.after_each_ask(told, |status| {
            matches!(status.state, LinkState::Connected(_))
                && (status.reached_anew || status.for_use)
        });
    }
}

/// The map at `address`, without the app's key: it is no part of the API.
async fn ask_map(
    http: &reqwest::Client,
    address: &str,
) -> Result<(SpeechModelMap, String), String> {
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
    let map = SpeechModelMap::parse(&bytes).map_err(|error| error.to_string())?;
    Ok((map, String::from_utf8_lossy(&bytes).into_owned()))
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

/// Why a run that waited for the server stopped waiting
/// ([`SharplightClient::until_given_up`]).
fn found_away(away: ServerDown) -> String {
    match away {
        ServerDown::Busy => {
            "the link to the Sharplight server found it busy while the piece went unanswered"
                .to_string()
        }
        _ => "the link to the Sharplight server found it unreachable".to_string(),
    }
}

/// How long a run that waits for the server goes on once the link found
/// the server unreachable: the run's own try may fail at the same moment (a
/// refused connection), and says then that its audio didn't go out.
const LOST_GRACE: Duration = Duration::from_millis(100);

/// How long the link names why the server refused a dictation's piece
/// while its model list answers, unless a piece goes through before: as
/// long as somebody may still look at the tray after the dictation.
pub const PIECE_FAULT_HOLDS: Duration = Duration::from_secs(60);

/// How long a run waits before it tries once more to connect.
const CONNECT_AGAIN_AFTER: Duration = Duration::from_millis(300);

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

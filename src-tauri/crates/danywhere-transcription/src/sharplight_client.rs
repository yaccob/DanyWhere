//! DanyWhere: the app's link to a Sharplight server
//! (`danywhere_core::sharplight_server`), the second kind of server beside a
//! DanyWhere server (`server_client`).
//!
//! Sharplight has no session: the link asks the model list
//! (`GET /models`), and the server keeps a line of each request, so the
//! link asks only when there is a reason: a dictation starts or
//! something else the person started uses the server
//! ([`SharplightClient::before_use`], when the last ask is older than
//! [`FRESH_FOR_USE`]), somebody opens the page Server or the onboarding or
//! comes back to its window ([`SharplightClient::look`], every [`ASK_GAP`]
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
//!   ([`LOST_GRACE`] later): a server that takes the connection and never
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

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use danywhere_core::post_process_place::ServerOffer;
use danywhere_core::recognition::{
    LoadError, LoadRequest, Loaded, RunAhead, RunEngine, RunError, RunRequest, RunText,
};
use danywhere_core::server_protocol::{Limits, OfferedModel, Refused};
use danywhere_core::sharplight_server::{post_process_offer_of, Endpoint, ListedModel, ServerKind};
use danywhere_core::speech_model_map::{MapModel, SpeechModelMap};
use danywhere_core::speech_server::{ServerDown, ServerLink};
use log::{error, info};
use serde::Deserialize;
use tokio::runtime::Handle;
use tokio::sync::watch;

use crate::server_client::{Down, Hello, LinkState, ServerState};
use form::{boundary_for, end_of_form, file_head, form_field, samples_of, wav_head};
use model_list::ask_models;
use piece::{fields_of, text_of, token_of, Piece};
pub(crate) use renewal::Unauthorized;

#[cfg(test)]
mod answer_tests;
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
#[cfg(test)]
mod short_hold_tests;
mod spoken;
#[cfg(test)]
mod start_sound_tests;
#[cfg(any(test, feature = "test-support"))]
pub mod stub;
#[cfg(test)]
mod tests;

pub use live::{SharplightStreams, OPEN_LIMIT};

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

/// When the link asks the server for its model list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rhythm {
    /// How often it asks by itself a server that answered, refused the key
    /// or ended the sign-in, or whose offer it knows; `None`, the app's:
    /// never, only with a reason.
    pub every: Option<Duration>,
    /// How long it waits after an ask that failed; each failure in a row
    /// doubles the wait, up to [`retry_max`](Self::retry_max).
    pub retry_first: Duration,
    /// The longest wait between two asks while it reaches no server.
    pub retry_max: Duration,
    /// The least time between two asks that a look asked for
    /// ([`SharplightClient::look`], the same server set again).
    pub gap: Duration,
    /// How old the last ask may be for a dictation that is about to use the
    /// server ([`SharplightClient::before_use`]): older, and the link asks
    /// at once, which opens a connection the dictation then finds open.
    pub fresh_for_use: Duration,
    /// How often it reads the map again while the server answers
    /// ([`MAP_EVERY`]).
    pub map_every: Duration,
    /// How long after one look a next one still belongs to it
    /// ([`LOOK_SPAN`]).
    pub look_span: Duration,
    /// How often the link looks at the sign-in's dates
    /// ([`SIGN_IN_CHECK`]).
    pub sign_in_check: Duration,
    /// The longest wait between two asks while somebody looks in front and
    /// the server doesn't let the person in yet ([`UNLOCK_LOOK_EVERY`]).
    pub unlock_look: Duration,
    /// How long one ask for the model list may take ([`MODELS_LIMIT`]).
    pub models_limit: Duration,
    /// How long after a dictation's start the link retries by itself a
    /// server that wasn't reached or was busy ([`RETRY_AFTER_USE`]).
    pub after_use: Duration,
}

/// The longest wait between two asks while somebody looks at the page
/// Server or the onboarding in front and the server doesn't let the person
/// in yet (`BearerFault::NotUnlocked`): the sign-in asks the identity
/// provider again after its own pause of a minute (`REFUSED_PAUSE` in the
/// app), so the person who waits in front of the page hears "You're in"
/// within about a minute, not after the retry rhythm's five.
pub const UNLOCK_LOOK_EVERY: Duration = Duration::from_secs(60);

/// How long after one look ([`SharplightClient::look`]) a next one still
/// belongs to it: the page Server and the onboarding ask every two or three
/// seconds while they are shown.
pub const LOOK_SPAN: Duration = Duration::from_secs(15);

/// How often the link looks whether a sign-in has run its time, from its
/// dates alone ([`BearerSource::ended`]).
pub const SIGN_IN_CHECK: Duration = Duration::from_secs(60 * 60);

impl Rhythm {
    /// The app's rhythm.
    pub const APP: Self = Self {
        every: None,
        retry_first: RETRY_FIRST,
        retry_max: RETRY_MAX,
        gap: ASK_GAP,
        fresh_for_use: FRESH_FOR_USE,
        map_every: MAP_EVERY,
        look_span: LOOK_SPAN,
        sign_in_check: SIGN_IN_CHECK,
        unlock_look: UNLOCK_LOOK_EVERY,
        models_limit: MODELS_LIMIT,
        after_use: RETRY_AFTER_USE,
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
            every: Some(every),
            retry_first: every,
            retry_max: every,
            gap: Duration::ZERO,
            fresh_for_use: every,
            map_every: MAP_EVERY,
            look_span: LOOK_SPAN,
            sign_in_check: every,
            unlock_look: every,
            models_limit: MODELS_LIMIT,
            after_use: RETRY_AFTER_USE,
        }
    }

    /// This rhythm `factor` times faster, for the tests: the app's five
    /// minutes are 300 ms at a factor of 1000. The model list's limit stays
    /// as it is.
    #[cfg(any(test, feature = "test-support"))]
    pub fn faster(self, factor: u32) -> Self {
        Self {
            every: self.every.map(|every| every / factor),
            retry_first: self.retry_first / factor,
            retry_max: self.retry_max / factor,
            gap: self.gap / factor,
            fresh_for_use: self.fresh_for_use / factor,
            map_every: self.map_every / factor,
            look_span: self.look_span / factor,
            sign_in_check: self.sign_in_check / factor,
            unlock_look: self.unlock_look / factor,
            // A model list on this computer's own stub takes a few
            // milliseconds already: a test that wants it shorter says so.
            models_limit: self.models_limit,
            after_use: self.after_use / factor,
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
    /// list answered (busy, a page in between, a token refused), and when:
    /// what the end of that dictation says ([`ServerLink::refused_piece`]),
    /// until a piece goes through (also one sent while it was spoken), the
    /// next dictation begins ([`SharplightClient::before_use`]), an ask
    /// reaches the server where the link
    /// had it down, the link's target changes or [`PIECE_FAULT_HOLDS`]
    /// passed ([`SharplightClient::piece_refused`]). Never what shows where
    /// the next dictation goes.
    piece_fault: Option<(ServerDown, std::time::Instant)>,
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

    /// While the server answers, why it refused the last piece.
    fn refused_piece(&self) -> Option<ServerDown> {
        matches!(self.state, LinkState::Connected(_))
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

    fn start_polling(
        rhythm: Rhythm,
        connect_again_after: Duration,
        offer_file: Option<std::path::PathBuf>,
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
    }

    /// Somebody looks at what the server offers: the page Server or the
    /// onboarding asks the link's state every few seconds while it is
    /// open; `in_front`: its window is shown and has the focus. A look
    /// begins when the page opens or its window gets the focus again (no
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
            let begins = looked.is_none_or(|at| at.elapsed() > rhythm.look_span);
            *looked = Some(std::time::Instant::now());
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
        let wanted = self.0.target.borrow().is_some();
        *self.0.used.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(std::time::Instant::now());
        let mut asking = false;
        self.0.status.send_if_modified(|status| {
            let older =
                |at_most: Duration| status.asked_at.is_none_or(|at| at.elapsed() >= at_most);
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
        if !self.unreachable() {
            self.about_to_use(Duration::ZERO);
        }
    }

    /// The server, the sign-in or something in between refused a piece of
    /// a dictation as `fault` says: the link keeps why for
    /// [`PIECE_FAULT_HOLDS`] (a server whose model list answers names it
    /// then, [`ServerLink::last_down`]) and, where `ask`, asks at once, for
    /// the dictation, so the tray's and the footer's line say why where
    /// the list doesn't answer either, as the notice does.
    fn piece_refused(&self, fault: ServerDown, ask: bool) {
        let at = std::time::Instant::now();
        self.0.status.send_modify(|status| {
            status.piece_fault = Some((fault, at));
        });
        let status = self.0.status.clone();
        self.0.tasks.spawn(async move {
            tokio::time::sleep(PIECE_FAULT_HOLDS).await;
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
        self.0
            .status
            .send_if_modified(|status| status.piece_fault.take().is_some());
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
    }

    /// Whether somebody looks in front now ([`look`](Self::look)).
    fn looked_at(&self) -> bool {
        let looked = self.0.looked.lock().unwrap_or_else(PoisonError::into_inner);
        looked.is_some_and(|at| at.elapsed() <= self.0.rhythm.look_span)
    }

    /// Waits until the link knows that the server isn't reached, from an
    /// ask whose failure no dictation's start set aside (at once where it
    /// knows already), and [`LOST_GRACE`] after that: what waits for the
    /// server stops waiting then.
    fn until_unreachable(&self) -> impl std::future::Future<Output = ()> + Send + 'static {
        let mut status = self.0.status.subscribe();
        async move {
            if status.wait_for(Status::unreachable).await.is_err() {
                // The link went: nothing will answer.
                std::future::pending::<()>().await;
            }
            tokio::time::sleep(LOST_GRACE).await;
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
    /// ([`until_unreachable`](Self::until_unreachable)).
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

    /// While the server answers, why it refused the last piece
    /// ([`SharplightClient::piece_refused`]).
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

/// The map a server's file gave: where the file is, the map, and the file
/// as read, which the kept offer holds.
struct ReadMap {
    at: String,
    map: Arc<SpeechModelMap>,
    raw: String,
}

/// The state of a link connected to `target`, whose list named `listed`,
/// read through `map` (the server's, else the app's own): the hello, the
/// names, and the map as far as the server lists its models.
fn connected_with(
    target: &SharplightTarget,
    listed: &[ListedModel],
    map: Option<&ReadMap>,
) -> (LinkState, Vec<String>, Arc<SpeechModelMap>) {
    // The map knows the server's models by the names its list gives; the
    // kinds are the post-processing's.
    let names: Vec<String> = listed.iter().map(|model| model.name.clone()).collect();
    let offered = Arc::new(match map {
        Some(read) => read.map.offered(&names),
        None => SpeechModelMap::built_in().offered(&names),
    });
    let hello = Hello {
        server: target.endpoint.host().to_string(),
        version: String::new(),
        models: offered.offer(),
        limits: Limits::default(),
        // DanyWhere (user, 2026-12-11, 225 b): its chat models post-process
        // as a DanyWhere server's own models do.
        post_process: post_process_offer_of(listed),
    };
    (LinkState::Connected(hello), names, offered)
}

/// The state of a link whose sign-in has ended: refused, as a server that
/// doesn't take it says, with the sign-in's fault.
fn end_sign_in(status: &mut Status) {
    status.state = LinkState::Down(down_of(BearerFault::Expired));
    status.fault = Some(BearerFault::Expired);
    status.set_aside = false;
    status.listed.clear();
    status.map = no_map();
}

/// How long the link waits after an ask that left it in `status`, before it
/// asks again by itself (`None`: only with a reason), with or without a
/// `known` offer of its target, and `used` when a dictation's start last
/// said it is about to use the server: a server that start didn't reach or
/// found busy is retried until the rhythm's `after_use` from it is over.
fn wait_after(
    rhythm: &Rhythm,
    status: &Status,
    known: bool,
    used: Option<std::time::Instant>,
) -> Option<Duration> {
    if !known && status.retries() {
        return Some(rhythm.retry_after(status.failures));
    }
    if let (true, Some(used), Some(asked)) = (status.away(), used, status.asked_at) {
        let retry = rhythm.retry_after(status.failures);
        if asked + retry <= used + rhythm.after_use {
            return Some(retry);
        }
    }
    rhythm.every
}

/// When the link, left in `status` by its last ask, forgets that the server
/// wasn't reached or was busy, where the server's offer is `known` (`None`:
/// nothing to forget): the rhythm's `after_use` after the dictation's start
/// that ask was made for (`used`), when the retries end, else as long after
/// the ask. Nothing asks from then on, so the failure says nothing of the
/// server any more, and a line that went on warning would keep a person from
/// dictating long after the server is back. A refused key and an ended
/// sign-in stay.
fn forgotten_at(
    rhythm: &Rhythm,
    status: &Status,
    known: bool,
    used: Option<std::time::Instant>,
) -> Option<std::time::Instant> {
    let asked = status.asked_at.filter(|_| known && status.away())?;
    let retries_end = used
        .map(|used| used + rhythm.after_use)
        .filter(|ends| asked <= *ends);
    Some(retries_end.unwrap_or(asked + rhythm.after_use))
}

/// Puts the link where it was before the failure that `forgotten_at` is
/// about, as a start with the kept offer does: connected with what `target`
/// offered last, and not asked yet.
fn forget_failure(client: &SharplightClient, target: &SharplightTarget, map: Option<&ReadMap>) {
    let Some(known) = client.0.known.of(&target.fingerprint()) else {
        return;
    };
    let (state, names, offered) = connected_with(target, &known.listed, map);
    client.0.status.send_modify(|status| {
        *status = Status {
            state,
            listed: names,
            map: offered,
            reached_anew: true,
            // A dictation that starts at this moment still waits.
            use_waits: status.use_waits,
            ..Status::off()
        };
    });
    info!(
        "Nothing asks the Sharplight server at {} any more; its last offer counts again \
         until a dictation starts or someone looks",
        target.endpoint.host()
    );
}

/// The link's task: asks the server that is set for its model list when
/// there is a reason (see the module's doc), until every clone of the
/// client is dropped.
async fn poll(
    shared: std::sync::Weak<Shared>,
    mut targets: watch::Receiver<Option<SharplightTarget>>,
    rhythm: Rhythm,
) {
    let Some(mut wishes) = shared.upgrade().map(|shared| shared.wish.subscribe()) else {
        return;
    };
    // The target the link's state is of.
    let mut asked: Option<SharplightTarget> = None;
    // The last map the server's file gave, and when the file was last
    // asked for.
    let mut map: Option<ReadMap> = None;
    let mut map_asked: Option<std::time::Instant> = None;
    // Whether the link asks now, or only takes in what changed.
    let mut ask = true;
    // When the link looks at the sign-in's dates next.
    let mut sign_in_due = tokio::time::Instant::now() + rhythm.sign_in_check;
    loop {
        let target = targets.borrow_and_update().clone();
        let Some(client) = shared.upgrade().map(SharplightClient) else {
            return;
        };
        let mut forget = None;
        let wait = match target {
            None => {
                asked = None;
                client.0.status.send_replace(Status::off());
                None
            }
            Some(target) => {
                if asked.as_ref() != Some(&target) {
                    // Another server's file is no map of this one.
                    if map.as_ref().map(|read| read.at.as_str())
                        != Some(target.endpoint.speech_models().as_str())
                    {
                        map = None;
                        map_asked = None;
                    }
                    asked = Some(target.clone());
                    ask = !take_known(&client, &target, &mut map, &mut map_asked);
                }
                if ask {
                    // This ask meets whatever was wished before it.
                    client.0.wish.send_replace(None);
                    wishes.borrow_and_update();
                    client.0.status.send_if_modified(|status| {
                        status.asking = true;
                        false
                    });
                    let changed =
                        ask_once(&client, &target, &targets, &mut map, &mut map_asked).await;
                    // A target changed meanwhile: what came back is the
                    // old one's, and a wait for it waits for the next ask.
                    if changed {
                        client.0.status.send_if_modified(|status| {
                            status.asking = false;
                            false
                        });
                        continue;
                    }
                }
                let known = client.0.known.of(&target.fingerprint()).is_some();
                let used = *client.0.used.lock().unwrap_or_else(PoisonError::into_inner);
                let status = client.0.status.borrow();
                forget =
                    forgotten_at(&rhythm, &status, known, used).map(tokio::time::Instant::from_std);
                Some(wait_after(&rhythm, &status, known, used))
            }
        };
        drop(client);
        ask = false;
        let Some(wait) = wait else {
            if targets.changed().await.is_err() {
                return;
            }
            ask = true;
            continue;
        };
        let last = shared
            .upgrade()
            .and_then(|shared| shared.status.borrow().asked_at);
        // Whether the last ask is older than `at_most`; never asked counts
        // as old.
        let older = |at_most: Duration| last.is_none_or(|at| at.elapsed() >= at_most);
        let due = wait.map(|wait| {
            let since = last.map_or(Duration::ZERO, |at| at.elapsed());
            tokio::time::Instant::now() + wait.saturating_sub(since)
        });
        loop {
            tokio::select! {
                changed = targets.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    // Another target: it is asked at once unless its offer
                    // is known; the same one set again counts as a look.
                    if targets.borrow().as_ref() != asked.as_ref() {
                        break;
                    }
                    // The same person signed in again after the sign-in
                    // ended: nothing else would ask for a while.
                    let ended = shared.upgrade().is_some_and(|shared| {
                        shared.status.borrow().fault == Some(BearerFault::Expired)
                    });
                    if ended || older(rhythm.gap) {
                        ask = true;
                        break;
                    }
                }
                changed = wishes.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let wish = *wishes.borrow_and_update();
                    if wish.is_some_and(older) {
                        ask = true;
                        break;
                    }
                    // A wish the last ask met is forgotten, so it makes no
                    // later one stricter; one that came meanwhile stays.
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
                _ = sleep_until(due) => {
                    ask = true;
                    break;
                }
                _ = sleep_until(forget) => {
                    let Some(client) = shared.upgrade().map(SharplightClient) else {
                        return;
                    };
                    // Whoever looks in front wants to know it: ask.
                    if client.looked_at() {
                        ask = true;
                    } else if let Some(target) = &asked {
                        forget_failure(&client, target, map.as_ref());
                    }
                    break;
                }
                _ = tokio::time::sleep_until(sign_in_due) => {
                    sign_in_due = tokio::time::Instant::now() + rhythm.sign_in_check;
                    // A sign-in whose dates say it has run its time ends
                    // without a request.
                    let Some(shared) = shared.upgrade() else {
                        return;
                    };
                    if asked.as_ref().is_some_and(SharplightTarget::ended) {
                        let told = shared.status.send_if_modified(|status| {
                            if status.fault == Some(BearerFault::Expired) {
                                return false;
                            }
                            end_sign_in(status);
                            true
                        });
                        if told {
                            info!("The sign-in to the Sharplight server has run its time; the person signs in again");
                        }
                    }
                }
            }
        }
    }
}

/// Sleeps until `due`; for ever without one.
async fn sleep_until(due: Option<tokio::time::Instant>) {
    match due {
        Some(due) => tokio::time::sleep_until(due).await,
        None => std::future::pending().await,
    }
}

/// Takes the offer kept for `target`, which the link was just set to: the
/// link is connected with it at once, or ended where the sign-in's dates
/// say so; whether there was one. Without one the link is connecting.
fn take_known(
    client: &SharplightClient,
    target: &SharplightTarget,
    map: &mut Option<ReadMap>,
    map_asked: &mut Option<std::time::Instant>,
) -> bool {
    let Some(known) = client.0.known.of(&target.fingerprint()) else {
        client.0.status.send_modify(|status| {
            *status = Status {
                state: LinkState::Connecting,
                ..Status::off()
            };
        });
        return false;
    };
    // The kept map counts as read now.
    let at = target.endpoint.speech_models();
    if let Some(raw) = known.map {
        match SpeechModelMap::parse(raw.as_bytes()) {
            Ok(read) => {
                *map = Some(ReadMap {
                    at,
                    map: Arc::new(read),
                    raw,
                })
            }
            Err(why) => info!("The kept map of speech models isn't read ({why})"),
        }
    }
    *map_asked = Some(std::time::Instant::now());
    let before = client.0.status.borrow().state.clone();
    if target.ended() {
        client.0.status.send_modify(|status| {
            *status = Status::off();
            end_sign_in(status);
        });
        info!("The sign-in to the Sharplight server has run its time; the person signs in again");
        return true;
    }
    let (state, names, offered) = connected_with(target, &known.listed, map.as_ref());
    client.0.status.send_modify(|status| {
        *status = Status {
            state,
            listed: names,
            map: offered,
            ..Status::off()
        };
    });
    let after = client.0.status.borrow().state.clone();
    if let Some((level, line)) = state_line(&before, &after, target) {
        log::log!(
            level,
            "{line} (kept from before; asked again when a dictation starts or someone looks)"
        );
    }
    true
}

/// Asks `target` for its model list, and its map where that is due, and
/// takes in what came back; whether the target changed meanwhile, which
/// leaves the state as it was.
async fn ask_once(
    client: &SharplightClient,
    target: &SharplightTarget,
    targets: &watch::Receiver<Option<SharplightTarget>>,
    map: &mut Option<ReadMap>,
    map_asked: &mut Option<std::time::Instant>,
) -> bool {
    let rhythm = client.0.rhythm;
    let answer = ask_models(&client.0.http, target, rhythm.models_limit).await;
    if targets.has_changed().unwrap_or(false) {
        return true;
    }
    let before = client.0.status.borrow().state.clone();
    // The map: read at once from a server not reached the ask before, else
    // when the last reading is older than `map_every`; one that can't be
    // read leaves the last one read in place (the app's own while there was
    // none).
    let reached_anew = !matches!(before, LinkState::Connected(_));
    if answer.is_ok()
        && (reached_anew || map_asked.is_none_or(|asked| asked.elapsed() >= rhythm.map_every))
    {
        let address = target.endpoint.speech_models();
        match ask_map(&client.0.http, &address).await {
            Ok((read, raw)) => {
                if map.as_ref().map(|known| known.map.as_ref()) != Some(&read) {
                    info!(
                        "The Sharplight server's map of speech models: {} models from {address}",
                        read.models.len()
                    );
                }
                *map = Some(ReadMap {
                    at: address,
                    map: Arc::new(read),
                    raw,
                });
            }
            Err(why) => info!(
                "The Sharplight server's map of speech models at {address} isn't read ({why}); {} applies",
                if map.is_some() { "the last one read" } else { "the app's own" }
            ),
        }
        *map_asked = Some(std::time::Instant::now());
        if targets.has_changed().unwrap_or(false) {
            return true;
        }
    }
    let fingerprint = target.fingerprint();
    match &answer {
        Ok(listed) => client.0.known.keep(known::KnownOffer {
            target: fingerprint,
            listed: listed.clone(),
            map: map.as_ref().map(|read| read.raw.clone()),
        }),
        // The server doesn't let the person in (any more): the wait for it
        // begins again, also after a start.
        Err(failed) if failed.fault == Some(BearerFault::NotUnlocked) => {
            client.0.known.forget(&fingerprint)
        }
        Err(_) => {}
    }
    let connected = answer
        .as_ref()
        .ok()
        .map(|listed| connected_with(target, listed, map.as_ref()));
    client.0.status.send_modify(|status| {
        match (connected, &answer) {
            (Some((state, names, offered)), _) => {
                status.state = state;
                status.failures = 0;
                status.fault = None;
                status.listed = names;
                status.map = offered;
            }
            (None, Err(failed)) => {
                status.state = LinkState::Down(failed.down);
                status.failures = status.failures.saturating_add(1);
                status.fault = failed.fault;
                status.listed.clear();
                status.map = no_map();
            }
            (None, Ok(_)) => {}
        }
        status.asked_at = Some(std::time::Instant::now());
        status.set_aside = false;
        status.asking = false;
        status.for_use = std::mem::take(&mut status.use_waits);
        status.reached_anew = reached_anew && matches!(status.state, LinkState::Connected(_));
        // The server answers again where the link had it down: what an
        // earlier piece was refused for is over.
        if status.reached_anew {
            status.piece_fault = None;
        }
    });
    let after = client.0.status.borrow().state.clone();
    if let Some((level, line)) = state_line(&before, &after, target) {
        log::log!(level, "{line}");
    }
    false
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
            format!("The Sharplight server at {host} {why}"),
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
        LinkState::Down(Down::Busy) => down("is busy (429 or 503)"),
        LinkState::Down(Down::Unreachable) => {
            down("doesn't answer, or something in between answers in its place")
        }
        LinkState::Down(Down::NotAServer) => down("answers, but is not a Sharplight server"),
        LinkState::Down(Down::Invalid) => down("has an address the app can't ask"),
    }
}

/// Calls `told` each time `status` says that the link's state is another
/// one than `seen`, the one it was told of last, until the link's task ends.
async fn each_state(
    mut status: watch::Receiver<Status>,
    mut seen: (LinkState, Option<ServerDown>),
    told: impl Fn(),
) {
    if status.borrow_and_update().shown() != seen {
        seen = status.borrow().shown();
        told();
    }
    while status.changed().await.is_ok() {
        let now = status.borrow_and_update().shown();
        if now != seen {
            seen = now;
            told();
        }
    }
}

/// Who answered a request to a Sharplight server or to its sign-in, as far
/// as its status and its kind tell: the one rule the model list, a piece,
/// the sign-in's exchange and its renewal read alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answered {
    /// Something in between, in the server's place ([`in_between`]),
    /// whatever its status says: the server isn't reached.
    InBetween,
    /// The server, which is busy (429 or 503) and asks to come back later.
    Busy,
    /// The server, with any other answer.
    Server,
}

/// [`Answered`] for `status`, where `in_between` says whether the answer
/// is a page of something in between.
pub fn answered_as(status: u16, in_between: bool) -> Answered {
    if in_between || status == 511 {
        Answered::InBetween
    } else if matches!(status, 429 | 503) {
        Answered::Busy
    } else {
        Answered::Server
    }
}

/// [`Answered`] for `response`.
pub fn answered_by(response: &reqwest::Response) -> Answered {
    answered_as(response.status().as_u16(), in_between(response))
}

/// Whether `response` comes from something in between the app and the
/// server rather than from the server: a page in HTML (a hotel's or a
/// company's sign-in page, a proxy's block page, also after a redirect),
/// or `511 Network Authentication Required`. A Sharplight server answers
/// its API in JSON, its refusals too.
pub fn in_between(response: &reqwest::Response) -> bool {
    in_between_by(
        response.status().as_u16(),
        response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
    )
}

/// [`in_between`] by an answer's status and its `Content-Type`, for a
/// client other than reqwest (the live words' WebSocket handshake).
pub(crate) fn in_between_by(status: u16, content_type: Option<&str>) -> bool {
    status == 511
        || content_type.is_some_and(|kind| {
            kind.trim_start()
                .get(..9)
                .is_some_and(|start| start.eq_ignore_ascii_case("text/html"))
        })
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
        let unknown =
            |status: &Status| status.set_aside || matches!(status.state, LinkState::Connecting);
        if unknown(&client.0.status.borrow()) {
            let mut status = client.0.status.subscribe();
            let _ = client.wait_for(async move {
                let _ =
                    tokio::time::timeout(FIRST_ANSWER, status.wait_for(|status| !unknown(status)))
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
        // Before anything waits: a cancel from here on is this run's.
        let mut cancels = self.0.cancels.subscribe();
        cancels.borrow_and_update();
        let mut cancelled_later = cancels.clone();
        // The model's files are here and the core's rule says that a run
        // hands the server nothing now (the link found it away for any
        // reason, the sign-in has ended): nothing goes out, and this
        // computer takes over at once, as the overlay's sign and the tray's
        // line already say (`danywhere_core::server_sign::run_hands_audio`).
        if !request.only_there && !self.0.client.0.status.borrow().hands_audio(&target) {
            return Err(RunError::Unreachable {
                reason: "the link to the Sharplight server found it away".to_string(),
                sent: false,
            });
        }
        // The link knows that the server isn't reached: the audio goes
        // nowhere, and this computer takes over at once. Where it can't,
        // the server is asked once more first.
        if self.0.client.unreachable() {
            let mut cancelled = cancels.clone();
            let reached = request.only_there.then(|| {
                let reached = self.0.client.reached_after_all();
                self.0.client.wait_for(async move {
                    tokio::select! {
                        reached = reached => Ok(reached),
                        _ = cancelled.changed() => Err(RunError::Cancelled),
                    }
                })
            });
            match reached.flatten() {
                Some(Ok(true)) => {}
                Some(Err(cancelled)) => return Err(cancelled),
                Some(Ok(false)) | None => {
                    return Err(RunError::Unreachable {
                        reason: "the link to the Sharplight server found it unreachable"
                            .to_string(),
                        sent: false,
                    })
                }
            }
        }
        let piece = Piece::of(&model, request, pcm);
        let http = self.0.client.0.http.clone();
        let again = self.0.client.0.connect_again_after;
        // An ask that finds the server unreachable meanwhile (the one a
        // dictation's start sent, say) ends the wait: the run needn't find
        // out by itself, which a server that takes the connection and never
        // answers would make it wait for its whole limit.
        let lost = self.0.client.until_unreachable();
        // The server, the sign-in or something in between said why the
        // piece isn't taken.
        let refused = Arc::new(Mutex::new(None));
        let refusal = Arc::clone(&refused);
        let outcome = self
            .0
            .client
            .wait_for(async move {
                // Nothing has gone out before the piece's first try.
                let unsent = AtomicBool::new(true);
                tokio::select! {
                    outcome = tokio::time::timeout(limit, piece.send(&http, &target, again, &unsent, &refusal)) => {
                        // The limit ended: the audio went out unless no
                        // connection was tried yet or the server refused the
                        // last one that was.
                        outcome.unwrap_or_else(|_| Err(RunError::Unreachable {
                            reason: format!("the server didn't answer within {} ms", limit.as_millis()),
                            sent: !unsent.load(Ordering::SeqCst),
                        }))
                    }
                    _ = cancels.changed() => Err(RunError::Cancelled),
                    _ = lost => Err(RunError::Unreachable {
                        reason: "the link to the Sharplight server found it unreachable".to_string(),
                        sent: !unsent.load(Ordering::SeqCst),
                    }),
                }
            })
            .unwrap_or_else(|| {
                Err(RunError::Failed(
                    "the run's task ended without an answer".to_string(),
                ))
            })
            ;
        let fault = *refused.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(error) = &outcome {
            // An ended sign-in sends nothing too (`token_error`), but it is
            // a refusal, not a lost server.
            let lost = matches!(error, RunError::Unreachable { .. })
                && fault.is_none_or(|fault| fault == ServerDown::Unreachable);
            if lost {
                self.0.client.piece_lost();
            }
            // The server, the sign-in or something in between answered at
            // once, and the link may still have the server answering: it
            // asks now, for the dictation, so that what the person reads
            // names why (a sign-in ended, an account not let in, a busy
            // server, a hotel's page) and not "can't take it now". A piece
            // nothing else runs waits for that answer (the dictation's end
            // reads the link at once); one this computer runs anyway doesn't.
            if let Some(fault) = fault {
                self.0
                    .client
                    .piece_refused(fault, !request.only_there && !lost);
                // Escape ends the wait.
                if request.only_there {
                    let answered = self.0.client.reached_after_all();
                    let waited = self.0.client.wait_for(async move {
                        tokio::select! {
                            _ = answered => false,
                            _ = cancelled_later.changed() => true,
                        }
                    });
                    if waited == Some(true) {
                        return Err(RunError::Cancelled);
                    }
                }
            }
        } else {
            self.0.client.piece_taken();
        }
        outcome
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

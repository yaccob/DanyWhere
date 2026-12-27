//! DanyWhere: the sign-in to a Sharplight server as the app runs it: what
//! the page Server shows ([`ServerSignInState`]), one sign-in through the
//! browser at a time (waiting for the provider's callback in a thread of its
//! own for at most [`SIGN_IN_TIMEOUT`], then redeeming the code and
//! exchanging the ID token once, so the person hears at once whether the
//! server lets them in), signing out, and the key the user pasted, which
//! lives in the sign-in file too (212 a).
//!
//! [`ServerSignIns`] holds all of it; what it needs of the app (the browser,
//! the event, the window in front, the link told of a new credential) comes
//! through [`ServerSignInHost`], so a whole sign-in runs in tests against a
//! fake provider and a fake server, with the test playing the browser.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use danywhere_core::server_dictation::ServerCredential;
use danywhere_transcription::sharplight_client::{BearerFault, BearerSource};

use super::offer::{self, Discovery, Offer, OfferedProvider};
use super::provider::{self, ProviderError, ProviderFlow};
use super::session::{Session, SignInStore, SignedIn};
use crate::post_process_signin::loopback::{KeptPorts, PendingSignIn, SignInError, TryEnded};
use crate::post_process_signin::sign_ins::CallbackPage;
use crate::post_process_signin::vault::ServerSignInStored;
use crate::post_process_signin::SignInCode;

/// How long a sign-in waits for the provider's callback, as the sign-ins
/// for post-processing do.
pub const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// How long the provider may take to take a refresh token back.
pub const REVOKE_LIMIT: Duration = Duration::from_secs(4);

/// How long an offer read is kept, and an answer without one.
const OFFER_KEPT: Duration = Duration::from_secs(60);
const NO_OFFER_KEPT: Duration = Duration::from_secs(15);

/// What the page Server shows of the sign-in.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ServerSignInState {
    /// The providers the server offers, in its order; empty when it offers
    /// none or can't be asked.
    pub providers: Vec<ServerSignInProvider>,
    /// The sign-in that holds for the address set.
    pub account: Option<ServerSignInAccount>,
    /// The provider of a sign-in in progress.
    pub in_progress: Option<String>,
    /// A pasted key is kept.
    pub key_stored: bool,
    /// Why the sign-in gives no token now.
    pub problem: Option<ServerSignInFailure>,
    /// The server's console, where a person is unlocked.
    pub console: Option<String>,
}

impl ServerSignInState {
    /// Nothing offered, nobody signed in, no key.
    pub fn none() -> ServerSignInState {
        ServerSignInState {
            providers: Vec::new(),
            account: None,
            in_progress: None,
            key_stored: false,
            problem: None,
            console: None,
        }
    }
}

/// A provider the server offers.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ServerSignInProvider {
    pub id: String,
    pub name: String,
}

/// Who is signed in, and where.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ServerSignInAccount {
    /// The provider's id (`google`, `github`).
    pub provider: String,
    pub email: Option<String>,
}

/// Why a sign-in failed, or why it gives no token now.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum ServerSignInFailure {
    /// The user cancelled it in DanyWhere, or started another.
    Cancelled,
    /// No callback came in time.
    TimedOut,
    /// The provider's page said no (the user declined).
    Denied,
    /// The server doesn't let the person in yet: unknown, locked or
    /// without a role.
    NotUnlocked,
    /// The sign-in has ended; the person signs in again.
    Expired,
    /// The provider or the server isn't reached.
    Unreachable,
    /// The provider or the server is busy.
    Busy,
    /// The server's or the provider's set-up refuses the app.
    Misconfigured,
    /// Anything else.
    Failed,
}

/// How a sign-in ended: `error` says why it failed; `NotUnlocked` keeps
/// the sign-in.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type, tauri_specta::Event)]
pub struct ServerSignInFinished {
    pub provider: String,
    pub error: Option<ServerSignInFailure>,
}

impl From<BearerFault> for ServerSignInFailure {
    fn from(fault: BearerFault) -> Self {
        match fault {
            BearerFault::NotUnlocked => ServerSignInFailure::NotUnlocked,
            BearerFault::Expired => ServerSignInFailure::Expired,
            BearerFault::Unreachable => ServerSignInFailure::Unreachable,
            BearerFault::Busy => ServerSignInFailure::Busy,
            BearerFault::Misconfigured => ServerSignInFailure::Misconfigured,
        }
    }
}

impl From<ProviderError> for ServerSignInFailure {
    fn from(error: ProviderError) -> Self {
        match error {
            ProviderError::Unreachable => ServerSignInFailure::Unreachable,
            ProviderError::Busy => ServerSignInFailure::Busy,
            ProviderError::Misconfigured => ServerSignInFailure::Misconfigured,
            ProviderError::Refused | ProviderError::Unusable => ServerSignInFailure::Failed,
        }
    }
}

/// DanyWhere: what the link asks a Sharplight server with: a sign-in made
/// for it (`signed_in`), with why its last request got no token
/// (`problem`), else a pasted key (`pasted`), else nothing. A sign-in whose
/// dates say it has run its time (`ended`) has ended, without a request; one
/// forgotten after it ended has only its last problem to say so.
fn credential_of(
    signed_in: bool,
    ended: bool,
    problem: Option<BearerFault>,
    pasted: bool,
) -> ServerCredential {
    if signed_in {
        if ended {
            return ServerCredential::Expired;
        }
        return match problem {
            Some(BearerFault::NotUnlocked) => ServerCredential::NotUnlocked,
            Some(BearerFault::Expired) => ServerCredential::Expired,
            Some(BearerFault::Misconfigured) => ServerCredential::Misconfigured,
            _ => ServerCredential::SignedIn,
        };
    }
    if pasted {
        ServerCredential::PastedKey
    } else if matches!(problem, Some(BearerFault::Expired)) {
        ServerCredential::Expired
    } else {
        ServerCredential::Nothing
    }
}

/// What a wait that brought no code means.
fn wait_failure(error: &SignInError) -> ServerSignInFailure {
    match error {
        SignInError::Cancelled => ServerSignInFailure::Cancelled,
        SignInError::TimedOut => ServerSignInFailure::TimedOut,
        SignInError::Denied(_) => ServerSignInFailure::Denied,
        SignInError::StateMismatch | SignInError::Io(_) => ServerSignInFailure::Failed,
    }
}

/// What the sign-in needs of the app.
pub trait ServerSignInHost: Send + Sync + 'static {
    /// Opens `url` in the browser.
    fn open_url(&self, url: &str) -> Result<(), String>;
    /// The person has signed in to `server`, whether it lets them in yet or
    /// not: the switch to its speech model is due (`server_model_choice`).
    fn signed_in(&self, server: &str);
    /// Tells the frontend how a sign-in ended.
    fn finished(&self, event: ServerSignInFinished);
    /// Brings DanyWhere's window to the front after the browser called back.
    fn bring_to_front(&self);
    /// The sign-in or the pasted key changed: the link asks with what holds
    /// now.
    fn credentials_changed(&self);
}

/// The sign-in to a Sharplight server, kept in Tauri's state.
#[derive(Clone)]
pub struct ServerSignIns {
    inner: Arc<Inner>,
}

struct Inner {
    session: Arc<Session>,
    store: Arc<dyn SignInStore>,
    attempt: Mutex<Option<Attempt>>,
    next_id: AtomicU64,
    /// Offers read, by sign-in base, with when they were read.
    offers: Mutex<HashMap<String, (Instant, Option<Offer>)>>,
    /// The ports of tries that are over, still answering their tabs.
    kept: KeptPorts,
}

struct Attempt {
    id: u64,
    provider: String,
    auth_url: String,
    cancel: Arc<AtomicBool>,
}

impl Inner {
    fn attempt(&self) -> MutexGuard<'_, Option<Attempt>> {
        self.attempt.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_current(&self, id: u64) -> bool {
        self.attempt()
            .as_ref()
            .is_some_and(|attempt| attempt.id == id)
    }

    /// Ends attempt `id` if it is still the current one; whether it was.
    fn finish(&self, id: u64) -> bool {
        let mut current = self.attempt();
        if current.as_ref().is_some_and(|attempt| attempt.id == id) {
            *current = None;
            true
        } else {
            false
        }
    }
}

/// What one sign-in needs after the callback.
struct Pending {
    base: String,
    offer: Offer,
    provider: OfferedProvider,
    discovery: Discovery,
}

impl ServerSignIns {
    pub fn new(store: Arc<dyn SignInStore>) -> ServerSignIns {
        ServerSignIns::with_clock(store, super::system_clock())
    }

    /// [`new`](Self::new), telling the time by `clock`: when a sign-in was
    /// made, and when its tokens run out.
    pub fn with_clock(store: Arc<dyn SignInStore>, clock: super::Clock) -> ServerSignIns {
        ServerSignIns::with_clocks(store, clock, super::monotonic_clock())
    }

    /// [`with_clock`](Self::with_clock), telling how long a token was held
    /// by `elapsed` (seconds, never set back) (`Session::with_clocks`).
    pub fn with_clocks(
        store: Arc<dyn SignInStore>,
        clock: super::Clock,
        elapsed: super::Clock,
    ) -> ServerSignIns {
        ServerSignIns {
            inner: Arc::new(Inner {
                session: Arc::new(Session::with_clocks(store.clone(), clock, elapsed)),
                store,
                attempt: Mutex::new(None),
                next_id: AtomicU64::new(0),
                offers: Mutex::new(HashMap::new()),
                kept: KeptPorts::default(),
            }),
        }
    }

    /// Calls `told` whenever the server lets in a person it refused before
    /// (`Session::when_let_in`; 231 b).
    pub fn when_let_in(&self, told: impl Fn() + Send + Sync + 'static) {
        self.inner.session.when_let_in(told);
    }

    /// The sign-in for the server at `address`, as the link's source of
    /// tokens: `None` without one, or with one made for another server.
    pub fn source_for(&self, address: &str) -> Option<Arc<dyn BearerSource>> {
        let base = offer::sign_in_base(address)?;
        let stored = self.inner.session.stored()?;
        (stored.server == base).then(|| {
            Arc::new(SignedIn::new(self.inner.session.clone(), &stored)) as Arc<dyn BearerSource>
        })
    }

    /// DanyWhere: what the link asks the Sharplight server at `address`
    /// with, as the rules of a dictation without the model's files weigh
    /// it (`danywhere_core::server_dictation::ServerCredential`): the
    /// sign-in made for that server and how its last request went, else a
    /// pasted key, else nothing; as `app_managers::sharplight_target`
    /// chooses.
    pub fn credential_for(&self, address: &str) -> ServerCredential {
        let base = offer::sign_in_base(address);
        let stored = self
            .inner
            .session
            .stored()
            .filter(|stored| base.as_deref() == Some(stored.server.as_str()));
        credential_of(
            stored.is_some(),
            stored.is_some_and(|stored| {
                super::session::has_run_its_time(&stored, self.inner.session.now())
            }),
            self.inner.session.problem(),
            self.inner.store.pasted_key().is_some(),
        )
    }

    /// Whether a sign-in to the server at `address` is kept, whatever the
    /// server says of it.
    pub fn is_signed_in_to(&self, address: &str) -> bool {
        let base = offer::sign_in_base(address);
        let stored = self.inner.session.stored();
        stored.is_some_and(|stored| base.as_deref() == Some(stored.server.as_str()))
    }

    /// The key the user pasted, if there is one.
    pub fn pasted_key(&self) -> Option<String> {
        self.inner.store.pasted_key()
    }

    /// Keeps `key` as the pasted key; an empty one forgets it.
    pub fn set_pasted_key(&self, key: &str) -> Result<(), String> {
        let key = key.trim();
        self.inner
            .store
            .set_pasted_key((!key.is_empty()).then_some(key))
    }

    /// What the server behind the sign-in base `base` offers, read again
    /// once the last reading is old.
    pub async fn offer(&self, base: &str) -> Option<Offer> {
        {
            let offers = self
                .inner
                .offers
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some((read_at, offer)) = offers.get(base) {
                let kept = if offer.is_some() {
                    OFFER_KEPT
                } else {
                    NO_OFFER_KEPT
                };
                if read_at.elapsed() < kept {
                    return offer.clone();
                }
            }
        }
        let read = match super::token_client(offer::OFFER_LIMIT) {
            Ok(http) => match offer::fetch_offer(&http, base).await {
                Ok(offer) => Some(offer),
                Err(error) => {
                    log::debug!("The server offers no sign-in from the app ({error:?})");
                    None
                }
            },
            Err(error) => {
                log::error!("{error}");
                None
            }
        };
        self.inner
            .offers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(base.to_string(), (Instant::now(), read.clone()));
        read
    }

    /// What the page shows for the server at `address`.
    pub async fn state(&self, address: &str) -> ServerSignInState {
        let base = offer::sign_in_base(address);
        let offer = match &base {
            Some(base) => self.offer(base).await,
            None => None,
        };
        let account = self
            .inner
            .session
            .stored()
            .filter(|stored| base.as_deref() == Some(stored.server.as_str()))
            // One that has run its time has ended, also before a request
            // found that: the page offers to sign in again.
            .filter(|stored| !super::session::has_run_its_time(stored, self.inner.session.now()))
            .map(|stored| ServerSignInAccount {
                provider: stored.provider,
                email: stored.email,
            });
        // Without an account only an ended sign-in is a problem to name.
        let problem = match &account {
            Some(_) => self.inner.session.problem(),
            None => (self.credential_for(address) == ServerCredential::Expired)
                .then_some(BearerFault::Expired),
        }
        .map(ServerSignInFailure::from);
        ServerSignInState {
            providers: offer
                .as_ref()
                .map(|offer| {
                    offer
                        .providers
                        .iter()
                        .map(|provider| ServerSignInProvider {
                            id: provider.id.clone(),
                            name: provider.name.clone(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            account,
            in_progress: self
                .inner
                .attempt()
                .as_ref()
                .map(|attempt| attempt.provider.clone()),
            key_stored: self.inner.store.pasted_key().is_some(),
            problem,
            console: offer.and_then(|offer| offer.console),
        }
    }

    /// Starts signing in at the server at `address` with its provider
    /// `provider`: opens the provider's page in the browser and waits for
    /// the callback in a thread of its own for at most `timeout`. A sign-in
    /// in progress ends without an event. Returns the page's URL.
    pub async fn start(
        &self,
        address: &str,
        provider: &str,
        page: CallbackPage,
        host: Arc<dyn ServerSignInHost>,
        timeout: Duration,
    ) -> Result<String, String> {
        let base = offer::sign_in_base(address)
            .ok_or_else(|| "The server's address offers no sign-in".to_string())?;
        let offer = self
            .offer(&base)
            .await
            .ok_or_else(|| "The server offers no sign-in".to_string())?;
        let chosen = offer
            .provider(provider)
            .cloned()
            .ok_or_else(|| format!("The server offers no sign-in with '{provider}'"))?;
        let http = super::token_client(offer::OFFER_LIMIT)?;
        let discovery = offer::fetch_discovery(&http, &chosen.issuer)
            .await
            .ok_or_else(|| format!("The sign-in page of '{provider}' can't be found"))?;
        let flow = ProviderFlow::new(&chosen, &discovery);
        let pending =
            PendingSignIn::start(&flow, page.callback())?.in_language(&page.language, page.rtl);
        let old_tabs = page.old_tabs();
        let auth_url = pending.auth_url().to_string();
        host.open_url(&auth_url)
            .map_err(|error| format!("Cannot open the sign-in page in the browser: {error}"))?;

        let cancel = Arc::new(AtomicBool::new(false));
        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
        let replaced = self.inner.attempt().replace(Attempt {
            id,
            provider: provider.to_string(),
            auth_url: auth_url.clone(),
            cancel: cancel.clone(),
        });
        if let Some(old) = replaced {
            log::info!("A new sign-in to the server replaces the one in progress");
            old.cancel.store(true, Ordering::SeqCst);
        }
        log::info!("Waiting for the sign-in to the server with {provider} in the browser");

        let inner = self.inner.clone();
        let after = Pending {
            base,
            offer,
            provider: chosen,
            discovery,
        };
        let provider = provider.to_string();
        let spawned = std::thread::Builder::new()
            .name("server-sign-in".to_string())
            .spawn(move || {
                let (waited, leftover) = pending.wait_keeping(timeout, &cancel);
                // The browser called back: the user just acted there and
                // wants to see the result.
                let came_back = matches!(waited, Ok(_) | Err(SignInError::Denied(_)));
                let completed = match waited {
                    // Replaced by a newer sign-in, which reports for itself.
                    Err(SignInError::Cancelled) if !inner.is_current(id) => Completed::Replaced,
                    Err(error) => {
                        log::info!(
                            "The sign-in to the server ended without a code ({})",
                            error.for_the_log()
                        );
                        Completed::Ended(Some(wait_failure(&error)))
                    }
                    Ok(code) => danywhere_core::runtime::block_on(complete(
                        &inner.session,
                        &after,
                        code,
                        host.as_ref(),
                        &|| inner.is_current(id),
                    )),
                };
                // The port is kept only once the result is handed on.
                let error = match completed {
                    Completed::Replaced => {
                        log::info!("A replaced sign-in to the server ended");
                        inner.kept.keep(leftover, TryEnded::Replaced, &old_tabs);
                        return;
                    }
                    Completed::Ended(error) => error,
                };
                // A person the server doesn't let in yet stays signed in.
                let outcome = match error {
                    None | Some(ServerSignInFailure::NotUnlocked) => TryEnded::SignedIn,
                    Some(_) => TryEnded::Ended,
                };
                let event = ServerSignInFinished { provider, error };
                let current = inner.finish(id);
                if current {
                    if came_back {
                        host.bring_to_front();
                    }
                    host.finished(event);
                } else {
                    log::info!("A replaced sign-in to the server ended: {:?}", event.error);
                }
                let ended = TryEnded::once_finished(current, outcome);
                inner.kept.keep(leftover, ended, &old_tabs);
            });
        if let Err(error) = spawned {
            self.inner.finish(id);
            return Err(format!("Cannot wait for the sign-in: {error}"));
        }
        Ok(auth_url)
    }

    /// Opens the page of the sign-in in progress again; returns its URL.
    pub fn reopen(&self, host: &dyn ServerSignInHost) -> Result<String, String> {
        let auth_url = self
            .inner
            .attempt()
            .as_ref()
            .map(|attempt| attempt.auth_url.clone())
            .ok_or_else(|| "No sign-in is in progress".to_string())?;
        host.open_url(&auth_url)
            .map_err(|error| format!("Cannot open the sign-in page in the browser: {error}"))?;
        Ok(auth_url)
    }

    /// Stops waiting for the sign-in in progress; it ends as `Cancelled`.
    pub fn cancel(&self) {
        if let Some(attempt) = self.inner.attempt().as_ref() {
            log::info!("Cancelling the sign-in to the server");
            attempt.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Signs out: the sign-in leaves the file and memory at once, the link
    /// asks with what holds now, and the provider takes the refresh token
    /// back where it can (best effort, [`REVOKE_LIMIT`]).
    pub async fn sign_out(&self, host: &dyn ServerSignInHost) -> Result<(), String> {
        let ended = self.inner.session.end().await;
        host.credentials_changed();
        let Some(stored) = ended else {
            return Ok(());
        };
        log::info!("Signed out of the server ({})", stored.provider);
        let Some(endpoint) = stored.revocation_endpoint.as_deref() else {
            return Ok(());
        };
        let http = super::token_client(REVOKE_LIMIT)?;
        let client = provider::Client {
            http: &http,
            token_endpoint: &stored.token_endpoint,
            client_id: &stored.client_id,
            client_secret: stored.client_secret.as_deref(),
        };
        if !provider::revoke(&client, endpoint, &stored.refresh_token).await {
            log::info!("The provider didn't confirm taking the sign-in back");
        }
        Ok(())
    }
}

/// What became of a sign-in once the browser called back.
enum Completed {
    /// A newer try replaced it before it kept anything.
    Replaced,
    /// It ended; `None` when the server let the person in.
    Ended(Option<ServerSignInFailure>),
}

/// The rest of a sign-in once the browser called back: the code redeemed,
/// the sign-in kept, and the ID token exchanged once, while `still_current`
/// says the try is still the one in progress (asked before the code is
/// redeemed and again before the sign-in is kept).
async fn complete(
    session: &Session,
    pending: &Pending,
    code: SignInCode,
    host: &dyn ServerSignInHost,
    still_current: &dyn Fn() -> bool,
) -> Completed {
    if !still_current() {
        return Completed::Replaced;
    }
    let http = match super::token_client(super::exchange::EXCHANGE_LIMIT) {
        Ok(http) => http,
        Err(error) => {
            log::error!("{error}");
            return Completed::Ended(Some(ServerSignInFailure::Failed));
        }
    };
    let chosen = &pending.provider;
    let client = provider::Client {
        http: &http,
        token_endpoint: &pending.discovery.token_endpoint,
        client_id: &chosen.client_id,
        client_secret: chosen.client_secret.as_deref(),
    };
    let tokens = match provider::redeem(&client, &code).await {
        Ok(tokens) => tokens,
        Err(error) => {
            log::warn!("The provider didn't redeem the sign-in's code ({error:?})");
            return Completed::Ended(Some(error.into()));
        }
    };
    let Some(refresh_token) = tokens.refresh_token.clone() else {
        return Completed::Ended(Some(ServerSignInFailure::Failed));
    };
    let Some(claims) = provider::read_id_token(&tokens.id_token, &chosen.issuer, &chosen.client_id)
    else {
        log::warn!("The provider's ID token names another issuer or client, or no person");
        return Completed::Ended(Some(ServerSignInFailure::Failed));
    };
    let now = session.now();
    let stored = ServerSignInStored {
        server: pending.base.clone(),
        provider: chosen.id.clone(),
        provider_name: chosen.name.clone(),
        issuer: chosen.issuer.clone(),
        client_id: chosen.client_id.clone(),
        client_secret: chosen.client_secret.clone(),
        token_endpoint: pending.discovery.token_endpoint.clone(),
        revocation_endpoint: pending.discovery.revocation_endpoint.clone(),
        exchange: pending.offer.exchange.clone(),
        refresh_token,
        subject: claims.subject.clone(),
        email: claims.email.clone(),
        signed_in_at: now,
        last_used_at: now,
    };
    if !still_current() {
        return Completed::Replaced;
    }
    if let Err(error) = session.begin(stored, tokens.id_token, claims, now).await {
        log::error!("Cannot keep the sign-in to the server: {error}");
        return Completed::Ended(Some(ServerSignInFailure::Failed));
    }
    // Before the link asks with it, which may open it at once, and whatever
    // the server says first: the sign-in holds until it lets the person in.
    host.signed_in(&pending.base);
    // Once now, so the person hears at once whether the server lets them
    // in; the link then finds the token there.
    let first = session.bearer_at(&http, now).await;
    host.credentials_changed();
    log::info!(
        "Signed in to the server with {} ({:?})",
        chosen.id,
        first.as_ref().err()
    );
    Completed::Ended(first.err().map(ServerSignInFailure::from))
}

#[cfg(test)]
mod tests {
    use super::super::fake::{form_of, jwt, Fake, Seen};
    use super::super::session::tests::MemoryStore;
    use super::*;
    use danywhere_core::server_post_process_choice::server_key;
    use serde_json::json;
    use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

    const WAIT: Duration = Duration::from_secs(60);
    const CLIENT: &str = "danywhere-app";

    fn page() -> CallbackPage {
        CallbackPage {
            success: "Signed in.".to_string(),
            failure: "That did not work.".to_string(),
            replaced: "Go on in the newer tab.".to_string(),
            signed_in: "This sign-in is done.".to_string(),
            ended: "This sign-in has ended.".to_string(),
            language: "en".to_string(),
            rtl: false,
        }
    }

    struct FakeHost {
        opened: Mutex<Vec<String>>,
        events: UnboundedSender<ServerSignInFinished>,
        fronted: Mutex<u32>,
        changed: Mutex<u32>,
        /// How often the credential had changed at each sign-in kept, and
        /// the server it is to.
        signed_in: Mutex<Vec<(u32, String)>>,
    }

    fn fake_host() -> (Arc<FakeHost>, UnboundedReceiver<ServerSignInFinished>) {
        let (events, received) = unbounded_channel();
        let host = FakeHost {
            opened: Mutex::new(Vec::new()),
            events,
            fronted: Mutex::new(0),
            changed: Mutex::new(0),
            signed_in: Mutex::new(Vec::new()),
        };
        (Arc::new(host), received)
    }

    impl ServerSignInHost for FakeHost {
        fn open_url(&self, url: &str) -> Result<(), String> {
            self.opened.lock().unwrap().push(url.to_string());
            Ok(())
        }
        fn signed_in(&self, server: &str) {
            let changed = *self.changed.lock().unwrap();
            let kept = (changed, server_key(server));
            self.signed_in.lock().unwrap().push(kept);
        }
        fn finished(&self, event: ServerSignInFinished) {
            let _ = self.events.send(event);
        }
        fn bring_to_front(&self) {
            *self.fronted.lock().unwrap() += 1;
        }
        fn credentials_changed(&self) {
            *self.changed.lock().unwrap() += 1;
        }
    }

    async fn next_event(
        events: &mut UnboundedReceiver<ServerSignInFinished>,
    ) -> ServerSignInFinished {
        tokio::time::timeout(WAIT, events.recv())
            .await
            .expect("the sign-in ends in time")
            .expect("an event")
    }

    /// The server and its provider in one fake: the offer, Dex's discovery,
    /// token and revocation, the server's exchange. `exchange` is how the
    /// exchange answers; `revocable` whether the discovery names a
    /// revocation endpoint.
    struct Server {
        fake: Fake,
        exchange: Arc<Mutex<(String, serde_json::Value)>>,
    }

    impl Server {
        fn address(&self) -> String {
            format!("{}/v1", self.fake.base)
        }
    }

    async fn server(revocable: bool) -> Server {
        server_gated(revocable, None).await
    }

    /// Holds the provider's first redemption of a code: it says so on
    /// `reached` and answers once `release` says so.
    struct Gate {
        reached: Mutex<Option<std::sync::mpsc::Sender<()>>>,
        release: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
        /// The held redemption is refused once released.
        refuse: bool,
    }

    async fn server_gated(revocable: bool, gate: Option<Arc<Gate>>) -> Server {
        let base = Arc::new(Mutex::new(String::new()));
        let exchange = Arc::new(Mutex::new((
            "200 OK".to_string(),
            json!({"access_token": "slt_first", "expires_in": 900}),
        )));
        let handler = {
            let (base, exchange) = (base.clone(), exchange.clone());
            Arc::new(move |seen: &Seen| {
                let base = base.lock().unwrap().clone();
                let issuer = format!("{base}/dex");
                let ok = |body: serde_json::Value| ("200 OK".to_string(), body.to_string());
                match seen.path.split('?').next().unwrap_or_default() {
                    "/auth/v1/providers" => ok(json!({
                        "providers": [
                            {"id": "google", "name": "Google", "issuer": "https://accounts.google.com",
                             "client_id": "desktop.apps.googleusercontent.com"},
                            {"id": "github", "name": "GitHub", "issuer": issuer,
                             "client_id": CLIENT, "authorize_params": {"connector_id": "github"}}
                        ],
                        "exchange": format!("{base}/auth/v1/token"),
                        "console": "https://account.danywhere.net"
                    })),
                    "/dex/.well-known/openid-configuration" => {
                        let mut document = json!({
                            "issuer": issuer,
                            "authorization_endpoint": format!("{issuer}/auth"),
                            "token_endpoint": format!("{issuer}/token")
                        });
                        if revocable {
                            document["revocation_endpoint"] = json!(format!("{issuer}/revoke"));
                        }
                        ok(document)
                    }
                    "/dex/token" => {
                        let first = gate
                            .as_ref()
                            .and_then(|gate| gate.reached.lock().unwrap().take());
                        if let (Some(gate), Some(reached)) = (&gate, first) {
                            let _ = reached.send(());
                            let release = gate.release.lock().unwrap().take();
                            if let Some(release) = release {
                                // The fake's other connections go on meanwhile.
                                tokio::task::block_in_place(|| {
                                    let _ = release.recv_timeout(Duration::from_secs(20));
                                });
                            }
                            if gate.refuse {
                                return (
                                    "400 Bad Request".to_string(),
                                    json!({"error": "invalid_grant"}).to_string(),
                                );
                            }
                        }
                        let now = super::super::unix_now();
                        ok(json!({
                            "id_token": jwt(&json!({"iss": issuer, "aud": CLIENT, "sub": "dex-sub-1",
                                                   "email": "jo@example.com", "iat": now, "exp": now + 900})),
                            "refresh_token": "refresh-from-code",
                            "access_token": "dex-access"
                        }))
                    }
                    "/dex/revoke" => ok(json!({})),
                    "/auth/v1/token" => {
                        let (status, body) = exchange.lock().unwrap().clone();
                        (status, body.to_string())
                    }
                    _ => ("404 Not Found".to_string(), "{}".to_string()),
                }
            })
        };
        let fake = Fake::start(handler).await;
        *base.lock().unwrap() = fake.base.clone();
        Server { fake, exchange }
    }

    fn query_of(url: &str) -> HashMap<String, String> {
        reqwest::Url::parse(url)
            .unwrap()
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect()
    }

    /// Plays the browser: calls back on the page's redirect URI with its
    /// state and `params`.
    async fn play_browser(auth_url: &str, params: &[(&str, &str)]) {
        let query = query_of(auth_url);
        let redirect = query.get("redirect_uri").expect("a redirect URI").clone();
        let mut pairs: Vec<(&str, &str)> = params.to_vec();
        pairs.push(("state", query.get("state").expect("a state")));
        let url = reqwest::Url::parse_with_params(&redirect, &pairs).unwrap();
        reqwest::Client::new().get(url).send().await.unwrap();
    }

    fn sign_ins() -> (ServerSignIns, Arc<MemoryStore>) {
        let store = Arc::new(MemoryStore::default());
        (ServerSignIns::new(store.clone()), store)
    }

    /// DanyWhere: what the rules of a dictation without the model's files
    /// hear of the sign-in (`danywhere_core::server_dictation`).
    #[test]
    fn the_credential_is_the_sign_in_with_its_last_problem_else_a_pasted_key() {
        use ServerCredential::*;
        assert_eq!(credential_of(false, false, None, false), Nothing);
        assert_eq!(credential_of(false, false, None, true), PastedKey);
        assert_eq!(credential_of(true, false, None, false), SignedIn);
        assert_eq!(credential_of(true, false, None, true), SignedIn);
        assert_eq!(
            credential_of(true, false, Some(BearerFault::NotUnlocked), true),
            NotUnlocked
        );
        assert_eq!(
            credential_of(true, false, Some(BearerFault::Expired), false),
            Expired
        );
        // The server's sign-in set up in a way that can't work: no person
        // "not let in", whoever runs the server mends it.
        assert_eq!(
            credential_of(true, false, Some(BearerFault::Misconfigured), false),
            Misconfigured
        );
        for problem in [BearerFault::Unreachable, BearerFault::Busy] {
            assert_eq!(
                credential_of(true, false, Some(problem), false),
                SignedIn,
                "{problem:?}"
            );
        }
        // A sign-in whose dates have run out has ended, without a request
        // and whatever its last request found.
        assert_eq!(credential_of(true, true, None, false), Expired);
        assert_eq!(credential_of(true, true, None, true), Expired);
        // A sign-in that ran its time is forgotten; its problem says it ended.
        assert_eq!(
            credential_of(false, false, Some(BearerFault::Expired), false),
            Expired
        );
        // A pasted key is what the link asks with then.
        assert_eq!(
            credential_of(false, false, Some(BearerFault::Expired), true),
            PastedKey
        );
    }

    #[test]
    fn the_credential_for_an_address_is_the_sign_in_made_for_it() {
        let (sign_ins, store) = sign_ins();
        const ADDRESS: &str = "https://api.example.net/v1";
        assert_eq!(sign_ins.credential_for(ADDRESS), ServerCredential::Nothing);
        sign_ins.set_pasted_key("sl_pasted").unwrap();
        assert_eq!(
            sign_ins.credential_for(ADDRESS),
            ServerCredential::PastedKey
        );
        let stored = ServerSignInStored {
            server: "https://api.example.net/auth/v1".to_string(),
            provider: "google".to_string(),
            provider_name: "Google".to_string(),
            issuer: "https://accounts.example.net".to_string(),
            client_id: CLIENT.to_string(),
            client_secret: None,
            token_endpoint: "https://accounts.example.net/token".to_string(),
            revocation_endpoint: None,
            exchange: "https://api.example.net/auth/v1/token".to_string(),
            refresh_token: "refresh-0".to_string(),
            subject: "sub-1".to_string(),
            email: None,
            signed_in_at: crate::server_signin::unix_now(),
            last_used_at: crate::server_signin::unix_now(),
        };
        *store.stored.lock().unwrap() = Some(stored.clone());
        assert_eq!(sign_ins.credential_for(ADDRESS), ServerCredential::SignedIn);
        // Its dates have run out: ended, without a request.
        *store.stored.lock().unwrap() = Some(ServerSignInStored {
            signed_in_at: 0,
            last_used_at: 0,
            ..stored.clone()
        });
        assert_eq!(sign_ins.credential_for(ADDRESS), ServerCredential::Expired);
        *store.stored.lock().unwrap() = Some(stored);
        // Made for another server: the pasted key is what is asked with.
        assert_eq!(
            sign_ins.credential_for("https://other.example.net/v1"),
            ServerCredential::PastedKey
        );
    }

    /// A sign-in that has run its time: the page says that it expired and
    /// offers to sign in again, before a request found that out and after
    /// one forgot the sign-in; not while a pasted key is what the app asks
    /// with.
    #[tokio::test]
    async fn the_page_says_that_a_sign_in_expired_also_once_it_is_forgotten() {
        let server = server(false).await;
        let (sign_ins, store) = sign_ins();
        let address = server.address();
        *store.stored.lock().unwrap() = Some(ServerSignInStored {
            server: offer::sign_in_base(&address).unwrap(),
            provider: "google".to_string(),
            refresh_token: "refresh-0".to_string(),
            subject: "sub-1".to_string(),
            signed_in_at: 0,
            last_used_at: 0,
            ..ServerSignInStored::default()
        });
        let source = sign_ins.source_for(&address).unwrap();

        let before = sign_ins.state(&address).await;
        assert_eq!(before.account, None, "the page offers to sign in");
        assert!(!before.providers.is_empty());
        assert_eq!(before.problem, Some(ServerSignInFailure::Expired));

        assert_eq!(source.bearer().await, Err(BearerFault::Expired));
        assert_eq!(store.load(), None);
        let after = sign_ins.state(&address).await;
        assert_eq!(after.account, None);
        assert_eq!(after.problem, Some(ServerSignInFailure::Expired));

        sign_ins.set_pasted_key("sl_pasted").unwrap();
        assert_eq!(sign_ins.state(&address).await.problem, None);
    }

    #[tokio::test]
    async fn signing_in_through_the_browser_keeps_the_sign_in_and_hands_the_link_a_token() {
        let server = server(false).await;
        let (sign_ins, store) = sign_ins();
        let (host, mut events) = fake_host();

        let state = sign_ins.state(&server.address()).await;
        let offered: Vec<(&str, &str)> = state
            .providers
            .iter()
            .map(|p| (p.id.as_str(), p.name.as_str()))
            .collect();
        assert_eq!(offered, [("google", "Google"), ("github", "GitHub")]);
        assert_eq!(
            state.console.as_deref(),
            Some("https://account.danywhere.net")
        );
        assert_eq!(state.account, None);

        let url = sign_ins
            .start(&server.address(), "github", page(), host.clone(), WAIT)
            .await
            .unwrap();
        assert_eq!(
            host.opened.lock().unwrap().as_slice(),
            std::slice::from_ref(&url)
        );
        assert!(
            url.starts_with(&format!("{}/dex/auth?", server.fake.base)),
            "{url}"
        );
        let query = query_of(&url);
        assert_eq!(query["client_id"], CLIENT);
        assert_eq!(query["connector_id"], "github");
        assert!(query["redirect_uri"].starts_with("http://localhost:"));
        assert_eq!(
            sign_ins
                .state(&server.address())
                .await
                .in_progress
                .as_deref(),
            Some("github")
        );

        play_browser(&url, &[("code", "dex-code-1")]).await;
        let event = next_event(&mut events).await;
        assert_eq!(
            event,
            ServerSignInFinished {
                provider: "github".to_string(),
                error: None
            }
        );
        assert_eq!(*host.fronted.lock().unwrap(), 1);
        assert!(*host.changed.lock().unwrap() >= 1);

        let redeemed = &server.fake.seen_at("/dex/token")[0];
        let form = form_of(&redeemed.body);
        assert_eq!(form["code"], "dex-code-1");
        assert_eq!(form["redirect_uri"], query["redirect_uri"]);
        assert!(!form["code_verifier"].is_empty());
        assert_eq!(server.fake.seen_at("/auth/v1/token").len(), 1);

        let stored = store.load().unwrap();
        assert_eq!(stored.server, format!("{}/auth/v1", server.fake.base));
        assert_eq!(stored.provider, "github");
        assert_eq!(stored.refresh_token, "refresh-from-code");
        assert_eq!(stored.subject, "dex-sub-1");
        assert_eq!(
            stored.exchange,
            format!("{}/auth/v1/token", server.fake.base)
        );
        let now = super::super::unix_now();
        assert!(
            (now - stored.signed_in_at).abs() < 60,
            "{}",
            stored.signed_in_at
        );
        assert_eq!(stored.last_used_at, stored.signed_in_at);

        let state = sign_ins.state(&server.address()).await;
        assert_eq!(
            state.account,
            Some(ServerSignInAccount {
                provider: "github".to_string(),
                email: Some("jo@example.com".to_string())
            })
        );
        assert_eq!(state.in_progress, None);
        assert_eq!(state.problem, None);

        // The link asks with this sign-in, and gets the token already there.
        let source = sign_ins.source_for(&server.address()).expect("a source");
        assert!(source.identity().contains("dex-sub-1"));
        assert_eq!(source.bearer().await.unwrap(), "slt_first");
        assert_eq!(server.fake.seen_at("/auth/v1/token").len(), 1);
        // A sign-in belongs to its server.
        assert!(sign_ins
            .source_for("https://api.danywhere.net/v1")
            .is_none());
    }

    #[tokio::test]
    async fn a_person_not_unlocked_yet_stays_signed_in_and_hears_so() {
        let server = server(false).await;
        *server.exchange.lock().unwrap() = (
            "400 Bad Request".to_string(),
            json!({"error": "invalid_grant"}),
        );
        let (sign_ins, store) = sign_ins();
        let (host, mut events) = fake_host();
        let url = sign_ins
            .start(&server.address(), "github", page(), host.clone(), WAIT)
            .await
            .unwrap();
        play_browser(&url, &[("code", "c")]).await;
        assert_eq!(
            next_event(&mut events).await.error,
            Some(ServerSignInFailure::NotUnlocked)
        );
        assert!(store.load().is_some());
        let state = sign_ins.state(&server.address()).await;
        assert!(state.account.is_some());
        assert_eq!(state.problem, Some(ServerSignInFailure::NotUnlocked));
    }

    /// Whatever the server's first answer is, the sign-in is kept, so the
    /// switch to the server's model is due: before the link asks with it.
    #[tokio::test]
    async fn a_person_whose_sign_in_is_kept_counts_as_signed_in_whatever_the_server_says() {
        for (status, answer) in [
            ("400 Bad Request", Some(json!({"error": "invalid_grant"}))),
            ("200 OK", None),
            ("503 Service Unavailable", Some(json!({}))),
        ] {
            let server = server(false).await;
            if let Some(answer) = answer {
                *server.exchange.lock().unwrap() = (status.to_string(), answer);
            }
            let (sign_ins, store) = sign_ins();
            let (host, mut events) = fake_host();
            let url = sign_ins
                .start(&server.address(), "github", page(), host.clone(), WAIT)
                .await
                .unwrap();
            play_browser(&url, &[("code", "c")]).await;
            next_event(&mut events).await;
            assert!(store.load().is_some(), "{status}");
            // The server the settings name, whatever the address behind it.
            let kept = [(0, server_key(&server.address()))];
            assert_eq!(*host.signed_in.lock().unwrap(), kept, "{status}");
            assert!(sign_ins.is_signed_in_to(&server.address()), "{status}");
            assert!(!sign_ins.is_signed_in_to("https://api.example.invalid/v1"));
        }
    }

    #[tokio::test]
    async fn a_person_who_declined_has_not_signed_in() {
        let server = server(false).await;
        let (sign_ins, _store) = sign_ins();
        let (host, mut events) = fake_host();
        let url = sign_ins
            .start(&server.address(), "github", page(), host.clone(), WAIT)
            .await
            .unwrap();
        play_browser(&url, &[("error", "access_denied")]).await;
        next_event(&mut events).await;
        assert!(host.signed_in.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_refusal_in_the_browser_and_a_cancel_keep_nothing() {
        let server = server(false).await;
        let (sign_ins, store) = sign_ins();
        let (host, mut events) = fake_host();

        let url = sign_ins
            .start(&server.address(), "github", page(), host.clone(), WAIT)
            .await
            .unwrap();
        play_browser(&url, &[("error", "access_denied")]).await;
        assert_eq!(
            next_event(&mut events).await.error,
            Some(ServerSignInFailure::Denied)
        );

        sign_ins
            .start(&server.address(), "github", page(), host.clone(), WAIT)
            .await
            .unwrap();
        sign_ins.cancel();
        assert_eq!(
            next_event(&mut events).await.error,
            Some(ServerSignInFailure::Cancelled)
        );
        assert_eq!(store.load(), None);
        assert!(server.fake.seen_at("/dex/token").is_empty());
        assert_eq!(
            *host.fronted.lock().unwrap(),
            1,
            "only after the browser called back"
        );

        // A provider the server doesn't offer can't be started.
        assert!(sign_ins
            .start(&server.address(), "gitlab", page(), host.clone(), WAIT)
            .await
            .is_err());
    }

    /// The tab of `auth_url` calls back with a code that looks valid: the
    /// page it gets.
    async fn old_tab(auth_url: &str) -> String {
        let query = query_of(auth_url);
        let redirect = query.get("redirect_uri").expect("a redirect URI").clone();
        let pairs = [
            ("code", "valid-looking"),
            ("state", query.get("state").expect("a state").as_str()),
        ];
        let url = reqwest::Url::parse_with_params(&redirect, &pairs).unwrap();
        let response = reqwest::Client::new()
            .get(url)
            .send()
            .await
            .expect("the old try's port answers");
        assert_eq!(response.status(), 200);
        let body = response.text().await.unwrap();
        assert!(!body.contains("valid-looking"), "{body}");
        body
    }

    #[tokio::test]
    async fn the_tab_of_an_earlier_try_says_what_holds_and_signs_nobody_in() {
        let server = server(false).await;
        let (sign_ins, store) = sign_ins();
        let (host, mut events) = fake_host();
        let first = sign_ins
            .start(&server.address(), "github", page(), host.clone(), WAIT)
            .await
            .unwrap();
        let second = sign_ins
            .start(&server.address(), "github", page(), host.clone(), WAIT)
            .await
            .unwrap();

        let body = old_tab(&first).await;
        assert!(body.contains("Go on in the newer tab."), "{body}");
        let quiet = tokio::time::timeout(Duration::from_millis(400), events.recv()).await;
        assert!(quiet.is_err(), "unexpected event: {quiet:?}");
        assert!(server.fake.seen_at("/dex/token").is_empty());
        assert_eq!(store.load(), None);
        assert_eq!(*host.changed.lock().unwrap(), 0);

        // The newer try still signs in, and its reloaded tab says so.
        play_browser(&second, &[("code", "dex-code-2")]).await;
        assert_eq!(next_event(&mut events).await.error, None);
        assert_eq!(server.fake.seen_at("/dex/token").len(), 1);
        let body = old_tab(&second).await;
        assert!(body.contains("This sign-in is done."), "{body}");
        assert_eq!(server.fake.seen_at("/dex/token").len(), 1);

        // A cancelled try's tab: ended.
        let cancelled = sign_ins
            .start(&server.address(), "github", page(), host.clone(), WAIT)
            .await
            .unwrap();
        sign_ins.cancel();
        assert_eq!(
            next_event(&mut events).await.error,
            Some(ServerSignInFailure::Cancelled)
        );
        let body = old_tab(&cancelled).await;
        assert!(body.contains("This sign-in has ended."), "{body}");
        assert_eq!(server.fake.seen_at("/dex/token").len(), 1);
        let quiet = tokio::time::timeout(Duration::from_millis(400), events.recv()).await;
        assert!(quiet.is_err(), "unexpected event: {quiet:?}");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_try_replaced_while_its_code_is_redeemed_keeps_nothing_and_its_tab_says_so() {
        let (reached, reached_rx) = std::sync::mpsc::channel();
        let (release, release_rx) = std::sync::mpsc::channel();
        let gate = Arc::new(Gate {
            reached: Mutex::new(Some(reached)),
            release: Mutex::new(Some(release_rx)),
            refuse: false,
        });
        let server = server_gated(false, Some(gate)).await;
        let (sign_ins, store) = sign_ins();
        let (host, mut events) = fake_host();
        let first = sign_ins
            .start(&server.address(), "github", page(), host.clone(), WAIT)
            .await
            .unwrap();
        play_browser(&first, &[("code", "dex-code-1")]).await;
        tokio::task::spawn_blocking(move || reached_rx.recv_timeout(Duration::from_secs(20)))
            .await
            .unwrap()
            .expect("the first try redeems its code");
        let second = sign_ins
            .start(&server.address(), "github", page(), host.clone(), WAIT)
            .await
            .unwrap();
        release.send(()).unwrap();

        let body = old_tab(&first).await;
        assert!(body.contains("Go on in the newer tab."), "{body}");
        assert_eq!(store.load(), None);
        assert_eq!(*host.changed.lock().unwrap(), 0);
        let quiet = tokio::time::timeout(Duration::from_millis(400), events.recv()).await;
        assert!(quiet.is_err(), "unexpected event: {quiet:?}");

        play_browser(&second, &[("code", "dex-code-2")]).await;
        assert_eq!(next_event(&mut events).await.error, None);
        assert!(store.load().is_some());
        assert_eq!(server.fake.seen_at("/dex/token").len(), 2);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_try_whose_code_is_refused_after_a_newer_try_began_sends_its_tab_to_the_newer_one() {
        let (reached, reached_rx) = std::sync::mpsc::channel();
        let (release, release_rx) = std::sync::mpsc::channel();
        let gate = Arc::new(Gate {
            reached: Mutex::new(Some(reached)),
            release: Mutex::new(Some(release_rx)),
            refuse: true,
        });
        let server = server_gated(false, Some(gate)).await;
        let (sign_ins, store) = sign_ins();
        let (host, mut events) = fake_host();
        let first = sign_ins
            .start(&server.address(), "github", page(), host.clone(), WAIT)
            .await
            .unwrap();
        play_browser(&first, &[("code", "dex-code-1")]).await;
        tokio::task::spawn_blocking(move || reached_rx.recv_timeout(Duration::from_secs(20)))
            .await
            .unwrap()
            .expect("the first try redeems its code");
        let second = sign_ins
            .start(&server.address(), "github", page(), host.clone(), WAIT)
            .await
            .unwrap();
        release.send(()).unwrap();

        let body = old_tab(&first).await;
        assert!(body.contains("Go on in the newer tab."), "{body}");
        assert_eq!(store.load(), None);
        let quiet = tokio::time::timeout(Duration::from_millis(400), events.recv()).await;
        assert!(quiet.is_err(), "unexpected event: {quiet:?}");

        play_browser(&second, &[("code", "dex-code-2")]).await;
        assert_eq!(next_event(&mut events).await.error, None);
        assert!(store.load().is_some());
    }

    #[tokio::test]
    async fn the_page_can_be_opened_again_while_the_sign_in_waits() {
        let server = server(false).await;
        let (sign_ins, _store) = sign_ins();
        let (host, mut events) = fake_host();
        assert!(sign_ins.reopen(host.as_ref()).is_err());
        let url = sign_ins
            .start(&server.address(), "github", page(), host.clone(), WAIT)
            .await
            .unwrap();
        assert_eq!(sign_ins.reopen(host.as_ref()).unwrap(), url);
        assert_eq!(host.opened.lock().unwrap().len(), 2);
        sign_ins.cancel();
        next_event(&mut events).await;
    }

    #[tokio::test]
    async fn signing_out_forgets_the_sign_in_and_takes_the_token_back_where_the_provider_can() {
        let server = server(true).await;
        let (sign_ins, store) = sign_ins();
        let (host, mut events) = fake_host();
        let url = sign_ins
            .start(&server.address(), "github", page(), host.clone(), WAIT)
            .await
            .unwrap();
        play_browser(&url, &[("code", "c")]).await;
        assert_eq!(next_event(&mut events).await.error, None);
        let changed = *host.changed.lock().unwrap();

        sign_ins.sign_out(host.as_ref()).await.unwrap();
        assert_eq!(store.load(), None);
        assert!(sign_ins.source_for(&server.address()).is_none());
        assert_eq!(*host.changed.lock().unwrap(), changed + 1);
        let revoked = server.fake.seen_at("/dex/revoke");
        assert_eq!(revoked.len(), 1);
        assert_eq!(form_of(&revoked[0].body)["token"], "refresh-from-code");
        assert_eq!(sign_ins.state(&server.address()).await.account, None);
    }

    #[tokio::test]
    async fn a_server_without_an_offer_offers_no_sign_in_and_the_pasted_key_is_kept_apart() {
        let empty = Fake::start(Arc::new(|_| ("404 Not Found".into(), "{}".into()))).await;
        let address = format!("{}/v1", empty.base);
        let (sign_ins, store) = sign_ins();
        let (host, _events) = fake_host();
        let state = sign_ins.state(&address).await;
        assert!(state.providers.is_empty());
        assert!(!state.key_stored);
        assert!(sign_ins
            .start(&address, "google", page(), host.clone(), WAIT)
            .await
            .is_err());

        sign_ins.set_pasted_key("  sl_pasted  ").unwrap();
        assert_eq!(store.pasted_key().as_deref(), Some("sl_pasted"));
        assert!(sign_ins.state(&address).await.key_stored);
        sign_ins.set_pasted_key("").unwrap();
        assert_eq!(store.pasted_key(), None);

        // An address without `/v1` has no sign-in at all.
        assert!(sign_ins
            .state("https://other.example")
            .await
            .providers
            .is_empty());
    }

    #[test]
    fn every_failure_has_its_name_on_the_wire() {
        let names: Vec<String> = [
            ServerSignInFailure::Cancelled,
            ServerSignInFailure::TimedOut,
            ServerSignInFailure::Denied,
            ServerSignInFailure::NotUnlocked,
            ServerSignInFailure::Expired,
            ServerSignInFailure::Unreachable,
            ServerSignInFailure::Busy,
            ServerSignInFailure::Misconfigured,
            ServerSignInFailure::Failed,
        ]
        .iter()
        .map(|failure| serde_json::to_string(failure).unwrap())
        .collect();
        assert_eq!(
            names,
            [
                "\"cancelled\"",
                "\"timed_out\"",
                "\"denied\"",
                "\"not_unlocked\"",
                "\"expired\"",
                "\"unreachable\"",
                "\"busy\"",
                "\"misconfigured\"",
                "\"failed\""
            ]
        );
        assert_eq!(
            ServerSignInFailure::from(BearerFault::NotUnlocked),
            ServerSignInFailure::NotUnlocked
        );
        assert_eq!(
            ServerSignInFailure::from(ProviderError::Unreachable),
            ServerSignInFailure::Unreachable
        );
        assert_eq!(
            wait_failure(&SignInError::TimedOut),
            ServerSignInFailure::TimedOut
        );
    }
}

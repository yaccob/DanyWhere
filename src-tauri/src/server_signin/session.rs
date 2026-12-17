//! A sign-in to a Sharplight server as each request uses it (sidecar
//! `qa/out/2026-12-11_0131_auftrag-stufe-2-anmeldung-aus-der-app-bauen/
//! schnittstelle.md`, section 3): the server's token while it holds for
//! [`RENEW_BEFORE`] more, else a new one, exchanged for the provider's ID
//! token, which is renewed first when it is about to run out or too old for
//! the server ([`ID_TOKEN_MAX_AGE`]). One renewal at a time: a second
//! request waits and then finds the token renewed.
//!
//! The provider's refresh token lives in the sign-in file ([`SignInStore`]);
//! a provider that hands out a new one with each renewal (Dex) has it saved
//! before it is used. A refresh token the provider refuses ends the sign-in.
//! A person the server doesn't let in yet (`invalid_grant` at the exchange)
//! keeps the sign-in, and the app asks again after [`REFUSED_PAUSE`] at the
//! earliest, so that a person unlocked meanwhile needs no new sign-in.
//!
//! The computer's clock may be off, and may be set right or wrong while the
//! app runs. Each token is judged by its own times on the computer's clock
//! and by how long the session has had it on a monotonic clock
//! ([`HeldIdToken::usable_at`], [`HeldToken::left_at`]), whichever says it
//! runs out first: neither a clock off by any amount nor one changed
//! meanwhile hands the server a token that ran out. The monotonic clock
//! (`Instant`) stands still while macOS and Linux sleep, so after a sleep it
//! takes a token for younger than it is; the computer's clock, where it is
//! right, still finds it run out. Where it isn't, the exchange may refuse an
//! ID token that ran out by the server's clock with `invalid_grant`, the
//! answer Sharplight also gives a person not let in. So an ID token held
//! that the exchange refuses so is renewed once and exchanged again where
//! there is a reason to doubt its age ([`HeldIdToken::age_in_doubt`]): the
//! computer's clock was more than a minute off the provider's `iat` when it
//! came, or the two clocks went more than a minute apart since (a clock set
//! meanwhile, a sleep). What the second exchange answers counts. A fresh ID
//! token is judged by the server's clock alone, so its `invalid_grant`
//! means "not let in" whatever this computer's clock says, and with no
//! reason to doubt the provider isn't asked. Nothing of the clock is
//! stored: no token outlives the app. The pause after a refusal runs on the
//! monotonic clock, so a clock set back doesn't lengthen it.

use std::sync::{Arc, Mutex, PoisonError};

use danywhere_core::server_let_in::{LetInWatch, TokenAsked};
use danywhere_transcription::sharplight_client::{BearerFault, BearerFuture, BearerSource};

use super::exchange::{self, Exchanged};
use super::provider::{self, IdClaims, ProviderError};
use crate::post_process_signin::vault::{ServerSignInStored, Vault};

/// A server token with less than this left (seconds) is renewed first.
pub const RENEW_BEFORE: i64 = 5 * 60;
/// An ID token with less than this left (seconds) is renewed first.
pub const ID_TOKEN_MARGIN: i64 = 2 * 60;
/// An ID token older than this (seconds) is renewed first: Sharplight takes
/// ID tokens up to an hour old (`oboMaxTokenAgeMinutes`, 60).
pub const ID_TOKEN_MAX_AGE: i64 = 50 * 60;
/// After the server didn't let the person in, so long (seconds, on the
/// monotonic clock) until the app asks again.
pub const REFUSED_PAUSE: i64 = 60;
/// A clock off by more than this (seconds) is a reason to doubt the age of
/// an ID token held that the exchange refused with `invalid_grant`.
pub const AGE_DOUBT: i64 = 60;
/// A sign-in ends this long (seconds) after the person signed in in the
/// browser (user, 2026-12-11, 211 a: 90 days). Dex holds its refresh tokens
/// as long; Google sets no such limit, so the app keeps it itself, for
/// every provider alike.
pub const SIGN_IN_LIFETIME: i64 = 90 * DAY;
/// A sign-in no request used for this long (seconds) ends (211 a: 30 days).
pub const UNUSED_LIMIT: i64 = 30 * DAY;
/// Use is noted in the sign-in file at most this often (seconds), not with
/// every request.
pub const USE_NOTED_EVERY: i64 = DAY;
const DAY: i64 = 24 * 60 * 60;

/// Where the sign-in is kept: the app's sign-in file, a fake in tests.
pub trait SignInStore: Send + Sync {
    /// The stored sign-in, if there is one.
    fn load(&self) -> Option<ServerSignInStored>;
    /// Keeps `stored`, replacing what was there.
    fn save(&self, stored: &ServerSignInStored) -> Result<(), String>;
    /// Forgets the sign-in.
    fn end(&self) -> Result<(), String>;
    /// The key the user pasted, if there is one.
    fn pasted_key(&self) -> Option<String>;
    /// Keeps `key` as the pasted key, or forgets it with `None`.
    fn set_pasted_key(&self, key: Option<&str>) -> Result<(), String>;
}

impl SignInStore for Vault {
    fn load(&self) -> Option<ServerSignInStored> {
        Vault::load(self)
            .server_sign_in
            .filter(|stored| !stored.refresh_token.is_empty())
    }

    fn save(&self, stored: &ServerSignInStored) -> Result<(), String> {
        self.update(|secrets| secrets.server_sign_in = Some(stored.clone()))
    }

    fn end(&self) -> Result<(), String> {
        self.update(|secrets| secrets.server_sign_in = None)
    }

    fn pasted_key(&self) -> Option<String> {
        Vault::load(self)
            .sharplight_access_key
            .map(|key| key.expose().trim().to_string())
            .filter(|key| !key.is_empty())
    }

    fn set_pasted_key(&self, key: Option<&str>) -> Result<(), String> {
        let key = key.map(str::trim).filter(|key| !key.is_empty());
        self.update(|secrets| {
            secrets.sharplight_access_key = key.map(danywhere_core::settings::Secret::new);
        })
    }
}

/// The provider's ID token as the session holds it.
struct HeldIdToken {
    token: String,
    claims: IdClaims,
    /// When the session got it from the provider, by the computer's clock.
    received_at: i64,
    /// The same moment on the session's monotonic clock.
    received_elapsed: i64,
    /// The exchange refused it with `invalid_grant` right after it came
    /// from the provider, judging it by the server's clock alone: the
    /// computer's clock is no reason to doubt it any more.
    refused_fresh: bool,
}

impl HeldIdToken {
    /// How far (seconds) the computer's clock was ahead of the provider's
    /// (behind where negative) when the token came: the provider made it a
    /// moment before (`iat`), from a code just redeemed or a renewal.
    fn clock_ahead(&self) -> i64 {
        self.received_at - self.claims.issued_at
    }

    /// Whether the session may have taken the token for younger than the
    /// server does at `now` and `elapsed`: the computer's clock was more
    /// than [`AGE_DOUBT`] off the provider's when it came (unless the
    /// exchange already refused it fresh), or the computer's clock and the
    /// monotonic clock went more than that apart since (the clock set
    /// meanwhile, or a sleep, which the monotonic clock doesn't count on
    /// macOS and Linux).
    fn age_in_doubt(&self, now: i64, elapsed: i64) -> bool {
        let drift = (now - self.received_at) - (elapsed - self.received_elapsed);
        (!self.refused_fresh && self.clock_ahead().abs() > AGE_DOUBT) || drift.abs() > AGE_DOUBT
    }

    /// Whether it may go to the exchange at `now` (the computer's clock)
    /// and `elapsed` (the monotonic clock): with at least
    /// [`ID_TOKEN_MARGIN`] left and younger than [`ID_TOKEN_MAX_AGE`], by
    /// its own times on the computer's clock and by the time the session has
    /// had it. The second moves with neither a clock that is off nor one
    /// set meanwhile: a clock 15 minutes slow took a token for 15 minutes
    /// younger than it was, and the server, by its own clock, found it run
    /// out.
    fn usable_at(&self, now: i64, elapsed: i64) -> bool {
        let lifetime = self.claims.expires_at - self.claims.issued_at;
        let had = elapsed - self.received_elapsed;
        self.claims.expires_at - now >= ID_TOKEN_MARGIN
            && now - self.claims.issued_at < ID_TOKEN_MAX_AGE
            && lifetime - had >= ID_TOKEN_MARGIN
            && had < ID_TOKEN_MAX_AGE
    }
}

/// The server's token as the session holds it.
struct HeldToken {
    exchanged: Exchanged,
    /// How long it lasts from when it came (seconds).
    lifetime: i64,
    /// When it came, on the session's monotonic clock.
    received_elapsed: i64,
}

impl HeldToken {
    /// How long (seconds) it still holds at `now` and `elapsed`: by its
    /// end on the computer's clock or by the time the session has had it,
    /// whichever is less, so a clock set back meanwhile doesn't lengthen it.
    fn left_at(&self, now: i64, elapsed: i64) -> i64 {
        (self.exchanged.expires_at - now).min(self.lifetime - (elapsed - self.received_elapsed))
    }
}

/// What lives in memory only, beside the stored sign-in.
#[derive(Default)]
struct Held {
    /// The provider's ID token, what it names and when it came.
    id_token: Option<HeldIdToken>,
    /// The server's token.
    token: Option<HeldToken>,
    /// Until when (on the session's monotonic clock) the server isn't
    /// asked again after it didn't let the person in.
    refused_until: Option<i64>,
}

/// The sign-in as requests use it.
pub struct Session {
    store: Arc<dyn SignInStore>,
    held: futures_util::lock::Mutex<Held>,
    /// Why the last request got no token; `None` after one that got one.
    problem: Mutex<Option<BearerFault>>,
    /// Whether the person waits to be let in (231 b).
    let_in: Mutex<LetInWatch>,
    /// Told when a person the server refused is let in.
    when_let_in: Mutex<Option<LetInTold>>,
    /// What tells the time of each request.
    clock: super::Clock,
    /// What tells how much time went by, whatever the computer's clock is
    /// set to meanwhile.
    elapsed: super::Clock,
}

/// What is told when a person the server refused is let in.
type LetInTold = Arc<dyn Fn() + Send + Sync>;

impl Session {
    /// [`with_clocks`](Self::with_clocks) on the system's clocks, for the
    /// tests of the session alone.
    #[cfg(test)]
    pub fn new(store: Arc<dyn SignInStore>) -> Session {
        Session::with_clocks(store, super::system_clock(), super::monotonic_clock())
    }

    /// The sign-in as requests use it, telling the time by `clock` and how
    /// long it held a token by `elapsed` (seconds, never set back).
    pub fn with_clocks(
        store: Arc<dyn SignInStore>,
        clock: super::Clock,
        elapsed: super::Clock,
    ) -> Session {
        Session {
            store,
            held: futures_util::lock::Mutex::new(Held::default()),
            problem: Mutex::new(None),
            let_in: Mutex::new(LetInWatch::default()),
            when_let_in: Mutex::new(None),
            clock,
            elapsed,
        }
    }

    /// Now, by the session's clock (Unix seconds).
    pub fn now(&self) -> i64 {
        (self.clock)()
    }

    /// Calls `told` whenever a person the server refused before gets a
    /// token (`danywhere_core::server_let_in`), from the request that got
    /// it; a later call replaces an earlier `told`.
    pub fn when_let_in(&self, told: impl Fn() + Send + Sync + 'static) {
        *self
            .when_let_in
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(told));
    }

    /// Follows what an ask for a token found, and tells a person let in
    /// after a refusal.
    fn follow(&self, result: &Result<String, BearerFault>) {
        let asked = match result {
            Ok(_) => TokenAsked::Got,
            Err(BearerFault::NotUnlocked) => TokenAsked::NotLetIn,
            Err(BearerFault::Expired) => TokenAsked::SignInGone,
            Err(BearerFault::Unreachable | BearerFault::Busy | BearerFault::Misconfigured) => {
                TokenAsked::Failed
            }
        };
        let tell = self
            .let_in
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .saw(asked);
        if !tell {
            return;
        }
        log::info!("The server lets the signed-in person in now");
        let told = self
            .when_let_in
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(told) = told {
            told();
        }
    }

    /// The stored sign-in.
    pub fn stored(&self) -> Option<ServerSignInStored> {
        self.store.load()
    }

    /// Why the last request got no token.
    pub fn problem(&self) -> Option<BearerFault> {
        *self.problem.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_problem(&self, problem: Option<BearerFault>) {
        *self.problem.lock().unwrap_or_else(PoisonError::into_inner) = problem;
    }

    /// A token for a request at `now` (Unix seconds), renewed first where
    /// it is due.
    pub async fn bearer_at(&self, http: &reqwest::Client, now: i64) -> Result<String, BearerFault> {
        let result = {
            let mut held = self.held.lock().await;
            let result = self.bearer_held(&mut held, http, now).await;
            self.set_problem(result.as_ref().err().copied());
            result
        };
        self.follow(&result);
        result
    }

    /// A token for a request at `now` after the server refused `refused`
    /// (401), a token this session gave: renewed now, by a new exchange,
    /// where `refused` is still the one held; where another request's
    /// refusal renewed it meanwhile, the one held then, so two refusals at
    /// once renew once.
    ///
    /// `identity` names the sign-in `refused` came from
    /// ([`identity_of`]: server, provider and person). Where the sign-in
    /// stored now is another one (signed out, signed in elsewhere or as
    /// somebody else), `refused` comes back as it was: no token of another
    /// sign-in goes where the refused one went, and the refusal stands.
    pub async fn renew_refused_at(
        &self,
        http: &reqwest::Client,
        refused: &str,
        identity: &str,
        now: i64,
    ) -> Result<String, BearerFault> {
        let result = {
            let mut held = self.held.lock().await;
            if self
                .store
                .load()
                .is_none_or(|stored| identity_of(&stored) != identity)
            {
                log::info!(
                    "The server refused a token of a sign-in that is no longer the one stored; \
                     nothing is renewed"
                );
                return Ok(refused.to_string());
            }
            if held
                .token
                .as_ref()
                .is_some_and(|token| token.exchanged.token == refused)
            {
                log::info!("The server refused the sign-in's token; it is renewed");
                held.token = None;
            }
            let result = self.bearer_held(&mut held, http, now).await;
            self.set_problem(result.as_ref().err().copied());
            result
        };
        self.follow(&result);
        result
    }

    async fn bearer_held(
        &self,
        held: &mut Held,
        http: &reqwest::Client,
        now: i64,
    ) -> Result<String, BearerFault> {
        let Some(mut stored) = self.store.load() else {
            *held = Held::default();
            return Err(BearerFault::Expired);
        };
        if has_run_its_time(&stored, now) {
            log::info!("The sign-in to the server has run its time; the person signs in again");
            if let Err(error) = self.store.end() {
                log::error!("Cannot forget the ended sign-in to the server: {error}");
            }
            *held = Held::default();
            return Err(BearerFault::Expired);
        }
        let token = self.token_held(held, http, &mut stored, now).await?;
        if now - stored.last_used_at >= USE_NOTED_EVERY {
            stored.last_used_at = now;
            if let Err(error) = self.store.save(&stored) {
                log::warn!("Cannot note the use of the sign-in to the server: {error}");
            }
        }
        Ok(token)
    }

    /// The token for a request with the sign-in `stored`, which is still
    /// in its time: the one held while it holds, else a new one.
    async fn token_held(
        &self,
        held: &mut Held,
        http: &reqwest::Client,
        stored: &mut ServerSignInStored,
        now: i64,
    ) -> Result<String, BearerFault> {
        let elapsed = (self.elapsed)();
        if let Some(token) = &held.token {
            if token.left_at(now, elapsed) > RENEW_BEFORE {
                return Ok(token.exchanged.token.clone());
            }
        }
        if held.refused_until.is_some_and(|until| elapsed < until) {
            return Err(BearerFault::NotUnlocked);
        }
        let usable = held
            .id_token
            .as_ref()
            .filter(|id_token| id_token.usable_at(now, elapsed))
            .map(|id_token| id_token.token.clone());
        let Some(id_token) = usable else {
            return self.renewed_and_exchanged(held, http, stored, now).await;
        };
        let result = self.exchanged(held, http, stored, &id_token, now).await;
        // The answer a person not let in gets, to an ID token the session
        // may have taken for younger than the server does: a new one from
        // the provider, once, and its answer counts.
        let in_doubt = held
            .id_token
            .as_ref()
            .is_some_and(|id_token| id_token.age_in_doubt(now, elapsed));
        if result != Err(BearerFault::NotUnlocked) || !in_doubt {
            return result;
        }
        log::info!(
            "The server's exchange refused the ID token the sign-in held, whose age is in \
             doubt by the clock; a new one is asked of the provider"
        );
        held.refused_until = None;
        self.renewed_and_exchanged(held, http, stored, now).await
    }

    /// A new ID token from the provider, exchanged at once. Where the
    /// exchange refuses it with `invalid_grant`, the server judged it by its
    /// own clock: the person isn't let in, and the token is noted as refused
    /// fresh.
    async fn renewed_and_exchanged(
        &self,
        held: &mut Held,
        http: &reqwest::Client,
        stored: &mut ServerSignInStored,
        now: i64,
    ) -> Result<String, BearerFault> {
        let id_token = self.renew_held(held, http, stored, now).await?;
        let result = self.exchanged(held, http, stored, &id_token, now).await;
        if result == Err(BearerFault::NotUnlocked) {
            if let Some(id_token) = held.id_token.as_mut() {
                id_token.refused_fresh = true;
            }
        }
        result
    }

    /// A new ID token from the provider for `stored`, held from `now` on.
    /// A refresh token the provider refuses ends the sign-in (`Expired`)
    /// and forgets what is held.
    async fn renew_held(
        &self,
        held: &mut Held,
        http: &reqwest::Client,
        stored: &mut ServerSignInStored,
        now: i64,
    ) -> Result<String, BearerFault> {
        match self.renewed_id_token(http, stored).await {
            Ok((token, claims)) => {
                held.id_token = Some(HeldIdToken {
                    token: token.clone(),
                    claims,
                    received_at: now,
                    received_elapsed: (self.elapsed)(),
                    refused_fresh: false,
                });
                Ok(token)
            }
            Err(BearerFault::Expired) => {
                *held = Held::default();
                Err(BearerFault::Expired)
            }
            Err(fault) => Err(fault),
        }
    }

    /// `id_token` exchanged at the server of `stored` for its token, which
    /// is held where it came.
    async fn exchanged(
        &self,
        held: &mut Held,
        http: &reqwest::Client,
        stored: &ServerSignInStored,
        id_token: &str,
        now: i64,
    ) -> Result<String, BearerFault> {
        match exchange::exchange(http, &stored.exchange, id_token, now).await {
            Ok(exchanged) => {
                let token = exchanged.token.clone();
                held.token = Some(HeldToken {
                    lifetime: exchanged.expires_at - now,
                    exchanged,
                    received_elapsed: (self.elapsed)(),
                });
                held.refused_until = None;
                Ok(token)
            }
            Err(BearerFault::NotUnlocked) => {
                log::info!("The server doesn't let the signed-in person in (yet)");
                held.token = None;
                held.refused_until = Some((self.elapsed)() + REFUSED_PAUSE);
                Err(BearerFault::NotUnlocked)
            }
            Err(fault) => {
                held.token = None;
                Err(fault)
            }
        }
    }

    /// A new sign-in from the browser: keeps `stored` in place of any
    /// earlier one and starts with the ID token it came with, received at
    /// `now` (Unix seconds, the session's clock).
    pub async fn begin(
        &self,
        stored: ServerSignInStored,
        id_token: String,
        claims: IdClaims,
        now: i64,
    ) -> Result<(), String> {
        let mut held = self.held.lock().await;
        self.store.save(&stored)?;
        *held = Held {
            id_token: Some(HeldIdToken {
                token: id_token,
                claims,
                received_at: now,
                received_elapsed: (self.elapsed)(),
                refused_fresh: false,
            }),
            token: None,
            refused_until: None,
        };
        self.set_problem(None);
        Ok(())
    }

    /// Ends the sign-in: gone from the file and from memory. Returns what
    /// was stored, for taking its refresh token back.
    pub async fn end(&self) -> Option<ServerSignInStored> {
        let mut held = self.held.lock().await;
        *held = Held::default();
        self.set_problem(None);
        self.let_in
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .signed_out();
        let stored = self.store.load();
        if let Err(error) = self.store.end() {
            log::error!("Cannot forget the sign-in to the server: {error}");
        }
        stored
    }

    /// A new ID token for `stored`, renewed at the provider; a rotated
    /// refresh token is kept in `stored` and saved first. A refresh token
    /// the provider refuses ends the sign-in (`Expired`).
    async fn renewed_id_token(
        &self,
        http: &reqwest::Client,
        stored: &mut ServerSignInStored,
    ) -> Result<(String, IdClaims), BearerFault> {
        let renewed = {
            let client = provider::Client {
                http,
                token_endpoint: &stored.token_endpoint,
                client_id: &stored.client_id,
                client_secret: stored.client_secret.as_deref(),
            };
            provider::refresh(&client, &stored.refresh_token).await
        };
        let tokens = match renewed {
            Ok(tokens) => tokens,
            Err(ProviderError::Refused) => {
                log::warn!(
                    "The provider ended the sign-in to the server; the person signs in again"
                );
                if let Err(error) = self.store.end() {
                    log::error!("Cannot forget the ended sign-in to the server: {error}");
                }
                return Err(BearerFault::Expired);
            }
            Err(ProviderError::Unreachable) => return Err(BearerFault::Unreachable),
            Err(ProviderError::Busy) => return Err(BearerFault::Busy),
            Err(ProviderError::Misconfigured | ProviderError::Unusable) => {
                return Err(BearerFault::Misconfigured)
            }
        };
        // A provider that hands out a new refresh token with each renewal
        // (Dex): kept before anything uses it.
        if let Some(rotated) = tokens.refresh_token {
            if rotated != stored.refresh_token {
                stored.refresh_token = rotated;
                self.store.save(stored).map_err(|error| {
                    log::error!("Cannot keep the renewed sign-in to the server: {error}");
                    BearerFault::Misconfigured
                })?;
            }
        }
        let claims = provider::read_id_token(&tokens.id_token, &stored.issuer, &stored.client_id)
            .filter(|claims| claims.subject == stored.subject)
            .ok_or_else(|| {
                log::warn!(
                    "The provider's renewed ID token names another issuer, client or person"
                );
                BearerFault::Misconfigured
            })?;
        Ok((tokens.id_token, claims))
    }
}

/// Whether the sign-in `stored` has run its time at `now` (Unix seconds),
/// from its dates alone: signed in longer than [`SIGN_IN_LIFETIME`] ago, or
/// unused for longer than [`UNUSED_LIMIT`]. No request is needed to know it;
/// what only the provider knows, a revoked sign-in, shows at the next
/// request.
pub fn has_run_its_time(stored: &ServerSignInStored, now: i64) -> bool {
    now - stored.signed_in_at > SIGN_IN_LIFETIME || now - stored.last_used_at > UNUSED_LIMIT
}

impl Session {
    /// Whether the stored sign-in has run its time at `now`, or is gone.
    pub fn ended_at(&self, now: i64) -> bool {
        self.store
            .load()
            .is_none_or(|stored| has_run_its_time(&stored, now))
    }
}

/// A sign-in as the link's [`BearerSource`]: the same identity for as long as
/// it is the same person at the same provider and server.
pub struct SignedIn {
    session: Arc<Session>,
    identity: String,
}

impl SignedIn {
    /// The source for `stored`, through `session`.
    pub fn new(session: Arc<Session>, stored: &ServerSignInStored) -> SignedIn {
        SignedIn {
            session,
            identity: identity_of(stored),
        }
    }
}

/// The name a sign-in goes by: server, provider and person, never a token.
pub fn identity_of(stored: &ServerSignInStored) -> String {
    format!("{} {} {}", stored.server, stored.provider, stored.subject)
}

impl BearerSource for SignedIn {
    fn identity(&self) -> String {
        self.identity.clone()
    }

    /// From the sign-in file's dates alone, without a request.
    fn ended(&self) -> bool {
        self.session.ended_at(self.session.now())
    }

    fn bearer(&self) -> BearerFuture<'_> {
        Box::pin(async move {
            let http = super::token_client(exchange::EXCHANGE_LIMIT).map_err(|error| {
                log::error!("The sign-in to the server has no HTTP client: {error}");
                BearerFault::Unreachable
            })?;
            self.session.bearer_at(&http, self.session.now()).await
        })
    }

    fn renew_refused(&self, token: &str) -> BearerFuture<'_> {
        let token = token.to_string();
        Box::pin(async move {
            let http = super::token_client(exchange::EXCHANGE_LIMIT).map_err(|error| {
                log::error!("The sign-in to the server has no HTTP client: {error}");
                BearerFault::Unreachable
            })?;
            self.session
                .renew_refused_at(&http, &token, &self.identity, self.session.now())
                .await
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::fake::{form_of, jwt, Fake, Seen};
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub(crate) const ISSUER_PATH: &str = "/dex";
    pub(crate) const CLIENT: &str = "danywhere-app";

    /// A store in memory that keeps what happened, in order.
    #[derive(Default)]
    pub(crate) struct MemoryStore {
        pub stored: Mutex<Option<ServerSignInStored>>,
        pub key: Mutex<Option<String>>,
        pub log: Mutex<Vec<String>>,
    }

    impl SignInStore for MemoryStore {
        fn load(&self) -> Option<ServerSignInStored> {
            self.stored.lock().unwrap().clone()
        }
        fn save(&self, stored: &ServerSignInStored) -> Result<(), String> {
            self.log
                .lock()
                .unwrap()
                .push(format!("save {}", stored.refresh_token));
            *self.stored.lock().unwrap() = Some(stored.clone());
            Ok(())
        }
        fn end(&self) -> Result<(), String> {
            self.log.lock().unwrap().push("end".to_string());
            *self.stored.lock().unwrap() = None;
            Ok(())
        }
        fn pasted_key(&self) -> Option<String> {
            self.key.lock().unwrap().clone()
        }
        fn set_pasted_key(&self, key: Option<&str>) -> Result<(), String> {
            *self.key.lock().unwrap() = key.map(str::to_string);
            Ok(())
        }
    }

    /// The provider and the server in one fake: `/dex/token` renews (with a
    /// new refresh token each time, as Dex does), `/auth/v1/token`
    /// exchanges. `exchange` says how the exchange answers.
    pub(crate) struct World {
        pub fake: Fake,
        pub renewals: Arc<AtomicUsize>,
        pub exchanges: Arc<AtomicUsize>,
        pub refresh_answer: Arc<Mutex<(String, serde_json::Value)>>,
        pub exchange_answer: Arc<Mutex<(String, serde_json::Value)>>,
        pub store_log: Option<Arc<MemoryStore>>,
        pub now: i64,
        /// The sessions' monotonic clock: seconds since the world began.
        pub elapsed: Arc<std::sync::atomic::AtomicI64>,
    }

    pub(crate) fn id_token_at(issuer: &str, iat: i64, exp: i64) -> String {
        jwt(&json!({"iss": issuer, "aud": CLIENT, "sub": "dex-sub-1",
                    "email": "jo@example.com", "iat": iat, "exp": exp}))
    }

    /// The `exp` of a JWT, read as the server reads it.
    fn exp_of(token: &str) -> Option<i64> {
        use base64::Engine as _;
        let payload = token.split('.').nth(1)?;
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(payload)
            .ok()?;
        serde_json::from_slice::<serde_json::Value>(&bytes).ok()?["exp"].as_i64()
    }

    pub(crate) async fn world(now: i64) -> World {
        let renewals = Arc::new(AtomicUsize::new(0));
        let exchanges = Arc::new(AtomicUsize::new(0));
        let issuer = Arc::new(Mutex::new(String::new()));
        let refresh_answer = Arc::new(Mutex::new(("200 OK".to_string(), json!(null))));
        let exchange_answer = Arc::new(Mutex::new((
            "200 OK".to_string(),
            json!({"access_token": "slt_", "expires_in": 900}),
        )));
        let handler = {
            let (renewals, exchanges, issuer) =
                (renewals.clone(), exchanges.clone(), issuer.clone());
            let (refresh_answer, exchange_answer) =
                (refresh_answer.clone(), exchange_answer.clone());
            Arc::new(move |seen: &Seen| match seen.path.as_str() {
                "/dex/token" => {
                    let n = renewals.fetch_add(1, Ordering::SeqCst) + 1;
                    let (status, body) = refresh_answer.lock().unwrap().clone();
                    if body.is_null() {
                        let issuer = issuer.lock().unwrap().clone();
                        let body = json!({"id_token": id_token_at(&issuer, now, now + 900),
                                          "refresh_token": format!("refresh-{n}")});
                        (status, body.to_string())
                    } else {
                        (status, body.to_string())
                    }
                }
                "/auth/v1/token" => {
                    let n = exchanges.fetch_add(1, Ordering::SeqCst) + 1;
                    // An ID token that ran out by the server's clock, more
                    // than the minute Sharplight allows: refused as a person
                    // not let in is.
                    let subject = form_of(&seen.body)
                        .get("subject_token")
                        .cloned()
                        .unwrap_or_default();
                    if exp_of(&subject).is_some_and(|exp| exp + 60 <= now) {
                        return (
                            "400 Bad Request".to_string(),
                            json!({"error": "invalid_grant"}).to_string(),
                        );
                    }
                    let (status, mut body) = exchange_answer.lock().unwrap().clone();
                    if body["access_token"] == "slt_" {
                        body["access_token"] = json!(format!("slt_{n}"));
                    }
                    (status, body.to_string())
                }
                _ => ("404 Not Found".to_string(), "{}".to_string()),
            })
        };
        let fake = Fake::start(handler).await;
        *issuer.lock().unwrap() = format!("{}{ISSUER_PATH}", fake.base);
        World {
            fake,
            renewals,
            exchanges,
            refresh_answer,
            exchange_answer,
            store_log: None,
            now,
            elapsed: Arc::new(std::sync::atomic::AtomicI64::new(0)),
        }
    }

    impl World {
        pub fn issuer(&self) -> String {
            format!("{}{ISSUER_PATH}", self.fake.base)
        }

        pub fn stored(&self) -> ServerSignInStored {
            ServerSignInStored {
                server: format!("{}/auth/v1", self.fake.base),
                provider: "github".to_string(),
                provider_name: "GitHub".to_string(),
                issuer: self.issuer(),
                client_id: CLIENT.to_string(),
                client_secret: None,
                token_endpoint: format!("{}/dex/token", self.fake.base),
                revocation_endpoint: None,
                exchange: format!("{}/auth/v1/token", self.fake.base),
                refresh_token: "refresh-0".to_string(),
                subject: "dex-sub-1".to_string(),
                email: Some("jo@example.com".to_string()),
                signed_in_at: self.now,
                last_used_at: self.now,
            }
        }

        /// A session signed in as `stored()`, with no ID token in memory.
        pub fn session(&mut self) -> (Arc<Session>, Arc<MemoryStore>) {
            let store = Arc::new(MemoryStore::default());
            *store.stored.lock().unwrap() = Some(self.stored());
            self.store_log = Some(store.clone());
            let elapsed = self.elapsed.clone();
            let session = Session::with_clocks(
                store.clone(),
                super::super::system_clock(),
                Arc::new(move || elapsed.load(Ordering::SeqCst)),
            );
            (Arc::new(session), store)
        }

        /// The monotonic clock reads `seconds` since the world began; the
        /// computer's clock is the `now` each request is asked at.
        pub fn elapsed_to(&self, seconds: i64) {
            self.elapsed.store(seconds, Ordering::SeqCst);
        }
    }

    fn count(counter: &AtomicUsize) -> usize {
        counter.load(Ordering::SeqCst)
    }

    #[tokio::test]
    async fn a_token_is_used_while_it_holds_and_renewed_before_it_runs_out() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, store) = world.session();
        let http = reqwest::Client::new();

        // No ID token in memory: renewed at the provider, then exchanged;
        // the new refresh token is kept before the exchange.
        assert_eq!(session.bearer_at(&http, now).await.unwrap(), "slt_1");
        assert_eq!((count(&world.renewals), count(&world.exchanges)), (1, 1));
        assert_eq!(*store.log.lock().unwrap(), ["save refresh-1"]);
        let renewal = &world.fake.seen_at("/dex/token")[0];
        assert_eq!(form_of(&renewal.body)["refresh_token"], "refresh-0");
        let exchanged = &world.fake.seen_at("/auth/v1/token")[0];
        assert!(form_of(&exchanged.body)["subject_token"].starts_with("eyJ"));
        assert_eq!(session.problem(), None);

        // Within its time, less five minutes: the same token, nothing asked.
        assert_eq!(session.bearer_at(&http, now + 599).await.unwrap(), "slt_1");
        assert_eq!((count(&world.renewals), count(&world.exchanges)), (1, 1));

        // Five minutes before its end: a new one, with the ID token kept in
        // memory (it holds for 15 min and is young).
        assert_eq!(session.bearer_at(&http, now + 600).await.unwrap(), "slt_2");
        assert_eq!((count(&world.renewals), count(&world.exchanges)), (1, 2));

        // The ID token runs out within two minutes: renewed first.
        assert_eq!(
            session.bearer_at(&http, now + 1_200).await.unwrap(),
            "slt_3"
        );
        assert_eq!((count(&world.renewals), count(&world.exchanges)), (2, 3));
        let second = &world.fake.seen_at("/dex/token")[1];
        assert_eq!(form_of(&second.body)["refresh_token"], "refresh-1");
        assert_eq!(store.load().unwrap().refresh_token, "refresh-2");
    }

    #[tokio::test]
    async fn an_old_id_token_is_renewed_even_while_it_holds() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, _store) = world.session();
        let http = reqwest::Client::new();
        // A Google ID token holds an hour; at 50 minutes it is too old for
        // the server.
        let claims = IdClaims {
            subject: "dex-sub-1".to_string(),
            email: None,
            expires_at: now + 3_600,
            issued_at: now,
        };
        session
            .begin(
                world.stored(),
                id_token_at(&world.issuer(), now, now + 3_600),
                claims,
                now,
            )
            .await
            .unwrap();
        assert_eq!(session.bearer_at(&http, now).await.unwrap(), "slt_1");
        assert_eq!(count(&world.renewals), 0);
        assert_eq!(
            session.bearer_at(&http, now + 3_000).await.unwrap(),
            "slt_2"
        );
        assert_eq!(count(&world.renewals), 1);
    }

    /// The server's exchange refuses an ID token the session took for
    /// valid, on a computer whose clock was 15 minutes slow when the token
    /// came (here one that ran out while its claims, as that clock read
    /// them, said it was young): the provider is asked for a new one once,
    /// the exchange is asked again with it, and the request gets its token;
    /// the sign-in stays.
    #[tokio::test]
    async fn an_id_token_refused_on_a_clock_that_is_off_is_renewed_once_and_exchanged_again() {
        let now = 1_800_000_000;
        let app_now = now - 900;
        let mut world = world(now).await;
        let (session, store) = world.session();
        let http = reqwest::Client::new();
        let claims = IdClaims {
            subject: "dex-sub-1".to_string(),
            email: None,
            expires_at: now + 3_600,
            issued_at: now,
        };
        session
            .begin(
                world.stored(),
                id_token_at(&world.issuer(), now - 3_660, now - 61),
                claims,
                app_now,
            )
            .await
            .unwrap();
        assert_eq!(session.bearer_at(&http, app_now).await.unwrap(), "slt_2");
        assert_eq!((count(&world.renewals), count(&world.exchanges)), (1, 2));
        assert_eq!(session.problem(), None);
        assert!(store.load().is_some());
    }

    /// A session that holds an ID token made at the provider's `now`,
    /// received when the computer's clock read `now + ahead`, and an
    /// exchange that refuses with `invalid_grant`.
    async fn holding_a_token_received_ahead(
        world: &mut World,
        ahead: i64,
    ) -> (Arc<Session>, Arc<MemoryStore>) {
        let now = world.now;
        let (session, store) = world.session();
        refuse(world);
        let claims = IdClaims {
            subject: "dex-sub-1".to_string(),
            email: None,
            expires_at: now + 3_600,
            issued_at: now,
        };
        session
            .begin(
                world.stored(),
                id_token_at(&world.issuer(), now, now + 3_600),
                claims,
                now + ahead,
            )
            .await
            .unwrap();
        (session, store)
    }

    /// Sharplight's `invalid_grant` says the same for an ID token that ran
    /// out as for a person not let in. To an ID token held that came while
    /// the computer's clock was more than a minute off, the provider is
    /// asked for a new one once and the exchange asked again, whose answer
    /// counts: "not let in", the same as with a right clock, where the
    /// provider isn't asked. Within the pause after it nothing is asked;
    /// after it the exchange once, and the new token, which the exchange
    /// refused fresh, isn't renewed again for the clock.
    #[tokio::test]
    async fn invalid_grant_to_an_id_token_held_renews_it_only_where_its_age_is_in_doubt() {
        let now = 1_800_000_000;
        // (clock ahead, renewals at the first ask, renewals after the
        // pause: the provider's new token lasts a quarter of an hour, which
        // a clock that much fast finds run out, and renews by its times)
        for (ahead, renewals, then) in [
            (-15 * 60, 1, 1),
            (15 * 60, 1, 2),
            (-61, 1, 1),
            (61, 1, 1),
            (-60, 0, 0),
            (60, 0, 0),
            (0, 0, 0),
        ] {
            let mut world = world(now).await;
            let (session, store) = holding_a_token_received_ahead(&mut world, ahead).await;
            let http = reqwest::Client::new();
            let app_now = now + ahead;
            assert_eq!(
                session.bearer_at(&http, app_now).await,
                Err(BearerFault::NotUnlocked),
                "{ahead}"
            );
            assert_eq!(
                (count(&world.renewals), count(&world.exchanges)),
                (renewals, renewals + 1),
                "{ahead}"
            );
            assert_eq!(session.problem(), Some(BearerFault::NotUnlocked), "{ahead}");
            assert!(store.load().is_some(), "{ahead}: the sign-in stays");

            world.elapsed_to(59);
            assert_eq!(
                session.bearer_at(&http, app_now + 59).await,
                Err(BearerFault::NotUnlocked),
                "{ahead}"
            );
            assert_eq!(
                (count(&world.renewals), count(&world.exchanges)),
                (renewals, renewals + 1),
                "{ahead}: nothing asked within the pause"
            );

            world.elapsed_to(60);
            assert_eq!(
                session.bearer_at(&http, app_now + 60).await,
                Err(BearerFault::NotUnlocked),
                "{ahead}"
            );
            assert_eq!(
                (count(&world.renewals), count(&world.exchanges)),
                (then, renewals + 2),
                "{ahead}: the exchange asked again once, the provider not for the clock"
            );
        }
    }

    /// Other refusals of an ID token held ask the provider for nothing,
    /// whatever the clock: a client the server doesn't know, an exchange
    /// that isn't there, a request it can't read.
    #[tokio::test]
    async fn other_refusals_of_an_id_token_held_renew_nothing() {
        let now = 1_800_000_000;
        for (status, body, fault) in [
            (
                "401 Unauthorized",
                json!({"error": "invalid_client"}),
                BearerFault::Misconfigured,
            ),
            ("404 Not Found", json!({}), BearerFault::Misconfigured),
            (
                "400 Bad Request",
                json!({"error": "invalid_request"}),
                BearerFault::Misconfigured,
            ),
        ] {
            for ahead in [-15 * 60, 0, 15 * 60] {
                let mut world = world(now).await;
                let (session, store) = holding_a_token_received_ahead(&mut world, ahead).await;
                *world.exchange_answer.lock().unwrap() = (status.to_string(), body.clone());
                let http = reqwest::Client::new();
                assert_eq!(
                    session.bearer_at(&http, now + ahead).await,
                    Err(fault),
                    "{status} {ahead}"
                );
                assert_eq!(
                    (count(&world.renewals), count(&world.exchanges)),
                    (0, 1),
                    "{status} {ahead}"
                );
                assert!(store.load().is_some(), "{status} {ahead}");
            }
        }
    }

    /// An exchange that refuses the ID token the provider has just made is
    /// asked once: nothing is renewed again for the same request.
    #[tokio::test]
    async fn a_fresh_id_token_the_exchange_refuses_is_not_renewed_again() {
        let now = 1_800_000_000;
        for (body, fault) in [
            (
                json!({"error": "invalid_request"}),
                BearerFault::Misconfigured,
            ),
            (json!({"error": "invalid_grant"}), BearerFault::NotUnlocked),
        ] {
            for ahead in [-15 * 60, 0, 15 * 60] {
                let mut world = world(now).await;
                let (session, store) = world.session();
                *world.exchange_answer.lock().unwrap() =
                    ("400 Bad Request".to_string(), body.clone());
                let http = reqwest::Client::new();
                assert_eq!(
                    session.bearer_at(&http, now + ahead).await,
                    Err(fault),
                    "{ahead}"
                );
                assert_eq!(
                    (count(&world.renewals), count(&world.exchanges)),
                    (1, 1),
                    "{ahead}"
                );
                assert!(store.load().is_some());
            }
        }
    }

    /// The computer slept with a right clock (the monotonic clock stood,
    /// the computer's clock went on) while the session held an ID token
    /// that its times still call usable: the exchange's `invalid_grant` may
    /// mean it ran out, so the provider is asked once and the exchange
    /// again, and the new token goes through.
    #[tokio::test]
    async fn after_a_sleep_an_id_token_refused_is_renewed_once() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, _store) = holding_a_token_received_ahead(&mut world, 0).await;
        // Forty minutes asleep: the token is 40 min old by its times.
        let woke = now + 40 * 60;
        // The server takes only the token the provider renews now.
        *world.exchange_answer.lock().unwrap() = (
            "400 Bad Request".to_string(),
            json!({"error": "invalid_grant"}),
        );
        let http = reqwest::Client::new();
        let answer = session.bearer_at(&http, woke).await;
        assert_eq!(answer, Err(BearerFault::NotUnlocked));
        assert_eq!((count(&world.renewals), count(&world.exchanges)), (1, 2));

        // Without the sleep, with the same answer: nothing renewed.
        let mut world = self::world(now).await;
        let (session, _store) = holding_a_token_received_ahead(&mut world, 0).await;
        world.elapsed_to(40 * 60);
        let answer = session.bearer_at(&http, woke).await;
        assert_eq!(answer, Err(BearerFault::NotUnlocked));
        assert_eq!((count(&world.renewals), count(&world.exchanges)), (0, 1));
    }

    /// The pause after a refusal runs on the monotonic clock: a person who
    /// sets a clock that was fast right while waiting waits no longer than
    /// the pause, and is asked for again once it is over.
    #[tokio::test]
    async fn the_pause_after_a_refusal_is_not_lengthened_by_a_clock_set_back() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, _store) = world.session();
        refuse(&world);
        let http = reqwest::Client::new();
        let fast = now + 15 * 60;
        assert_eq!(
            session.bearer_at(&http, fast).await,
            Err(BearerFault::NotUnlocked)
        );
        assert_eq!(count(&world.exchanges), 1);

        // Set right: the computer's clock goes back 15 minutes, while a
        // minute goes by.
        let_in(&world);
        world.elapsed_to(REFUSED_PAUSE);
        assert!(session.bearer_at(&http, now + REFUSED_PAUSE).await.is_ok());
        assert_eq!(count(&world.exchanges), 2);
    }

    /// An ID token is judged by its own times and by how long the session
    /// has had it on a clock nobody sets: a clock off either way, or set
    /// right or wrong meanwhile, never makes one that ran out look young; a
    /// right clock judges as before.
    #[test]
    fn an_id_token_is_usable_by_its_times_and_by_the_time_it_was_held() {
        // Made by the provider at 0, for an hour, and received at once.
        let held = |ahead: i64| HeldIdToken {
            token: String::new(),
            claims: IdClaims {
                subject: "s".to_string(),
                email: None,
                expires_at: 3_600,
                issued_at: 0,
            },
            received_at: ahead,
            received_elapsed: 0,
            refused_fresh: false,
        };
        // (the clock ahead when it came, the clock ahead now, seconds since
        // the provider made it, usable)
        for (then, now, after, usable) in [
            (0, 0, 0, true),
            (0, 0, 2_999, true),
            (0, 0, 3_000, false),
            (-660, -660, 2_999, true),
            (-660, -660, 3_000, false),
            (-660, -660, 3_630, false),
            (-900, -900, 3_000, false),
            (-900, -900, 3_630, false),
            (900, 900, 0, true),
            (900, 900, 2_099, true),
            (900, 900, 2_100, false),
            (-30 * 60, -30 * 60, 3_000, false),
            // Set right meanwhile.
            (-900, 0, 2_999, true),
            (-900, 0, 3_000, false),
            (900, 0, 3_000, false),
            // Set wrong meanwhile.
            (0, -900, 3_000, false),
            (0, -900, 3_630, false),
            (0, 900, 2_099, true),
            (0, 900, 2_100, false),
        ] {
            let token = held(then);
            assert_eq!(
                token.usable_at(after + now, after),
                usable,
                "{then} {now} {after}"
            );
            assert_eq!(token.clock_ahead(), then);
        }
    }

    /// Whether an ID token's age is in doubt: the clock was more than a
    /// minute off when it came, unless the exchange refused it fresh, or the
    /// computer's clock and the monotonic clock went more than a minute
    /// apart since (a clock set, a sleep).
    #[test]
    fn an_id_tokens_age_is_in_doubt_by_the_clock_when_it_came_and_since() {
        // Made at 0 and received at `ahead` on the computer's clock, 0 on
        // the monotonic one.
        let held = |ahead: i64, refused_fresh: bool| HeldIdToken {
            token: String::new(),
            claims: IdClaims {
                subject: "s".to_string(),
                email: None,
                expires_at: 3_600,
                issued_at: 0,
            },
            received_at: ahead,
            received_elapsed: 0,
            refused_fresh,
        };
        // (clock ahead when it came, refused fresh, computer's clock now,
        // monotonic clock now, in doubt)
        for (ahead, fresh, now, elapsed, doubt) in [
            (0, false, 600, 600, false),
            (60, false, 660, 600, false),
            (-60, false, 540, 600, false),
            (61, false, 661, 600, true),
            (-61, false, 539, 600, true),
            (-900, false, -300, 600, true),
            (-900, true, -300, 600, false),
            (900, true, 1_500, 600, false),
            // Asleep for 40 minutes with a right clock.
            (0, false, 3_000, 600, true),
            (0, true, 3_000, 600, true),
            // The clock set back, or forward, by a minute and a second.
            (0, false, 539, 600, true),
            (0, false, 661, 600, true),
            (0, false, 540, 600, false),
        ] {
            assert_eq!(
                held(ahead, fresh).age_in_doubt(now, elapsed),
                doubt,
                "{ahead} {fresh} {now} {elapsed}"
            );
        }
    }

    /// The server's token holds as long as its answer said from when it
    /// came, also where the computer's clock is set back meanwhile.
    #[test]
    fn a_servers_token_holds_no_longer_for_a_clock_set_back() {
        let token = HeldToken {
            exchanged: Exchanged {
                token: "slt".to_string(),
                expires_at: 900,
            },
            lifetime: 900,
            received_elapsed: 0,
        };
        // (seconds since it came, the clock ahead now, seconds left)
        for (after, ahead, left) in [
            (0, 0, 900),
            (600, 0, 300),
            (600, -600, 300),
            (950, -600, -50),
            (600, 300, 0),
        ] {
            assert_eq!(token.left_at(after + ahead, after), left, "{after} {ahead}");
        }
    }

    #[tokio::test]
    async fn a_refresh_token_the_provider_refuses_ends_the_sign_in() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, store) = world.session();
        *world.refresh_answer.lock().unwrap() = (
            "400 Bad Request".to_string(),
            json!({"error": "invalid_grant"}),
        );
        let http = reqwest::Client::new();
        assert_eq!(
            session.bearer_at(&http, now).await,
            Err(BearerFault::Expired)
        );
        assert_eq!(store.load(), None);
        assert_eq!(session.problem(), Some(BearerFault::Expired));
        assert_eq!(count(&world.exchanges), 0);
        // Nothing stored: nothing asked any more.
        assert_eq!(
            session.bearer_at(&http, now + 10).await,
            Err(BearerFault::Expired)
        );
        assert_eq!(count(&world.renewals), 1);
    }

    #[tokio::test]
    async fn a_provider_that_isnt_reached_keeps_the_sign_in() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, store) = world.session();
        *world.refresh_answer.lock().unwrap() = ("502 Bad Gateway".to_string(), json!({}));
        let http = reqwest::Client::new();
        assert_eq!(
            session.bearer_at(&http, now).await,
            Err(BearerFault::Unreachable)
        );
        assert!(store.load().is_some());
        // Busy, as the server's model list and a piece read 429 and 503.
        for status in ["429 Too Many Requests", "503 Service Unavailable"] {
            *world.refresh_answer.lock().unwrap() = (status.to_string(), json!({}));
            assert_eq!(
                session.bearer_at(&http, now).await,
                Err(BearerFault::Busy),
                "{status}"
            );
            assert!(store.load().is_some());
        }
        *world.refresh_answer.lock().unwrap() = (
            "401 Unauthorized".to_string(),
            json!({"error": "invalid_client"}),
        );
        assert_eq!(
            session.bearer_at(&http, now).await,
            Err(BearerFault::Misconfigured)
        );
        assert!(store.load().is_some());
    }

    #[tokio::test]
    async fn a_person_not_unlocked_keeps_the_sign_in_and_is_asked_for_again_after_a_pause() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, store) = world.session();
        *world.exchange_answer.lock().unwrap() = (
            "400 Bad Request".to_string(),
            json!({"error": "invalid_grant"}),
        );
        let http = reqwest::Client::new();
        assert_eq!(
            session.bearer_at(&http, now).await,
            Err(BearerFault::NotUnlocked)
        );
        assert_eq!(session.problem(), Some(BearerFault::NotUnlocked));
        assert!(store.load().is_some());
        assert_eq!(count(&world.exchanges), 1);

        // Within the pause: not asked again.
        assert_eq!(
            session.bearer_at(&http, now + 59).await,
            Err(BearerFault::NotUnlocked)
        );
        assert_eq!(count(&world.exchanges), 1);

        // Unlocked meanwhile: after the pause, a token, without a new
        // sign-in.
        *world.exchange_answer.lock().unwrap() = (
            "200 OK".to_string(),
            json!({"access_token": "slt_", "expires_in": 900}),
        );
        world.elapsed_to(REFUSED_PAUSE);
        assert_eq!(session.bearer_at(&http, now + 60).await.unwrap(), "slt_2");
        assert_eq!(session.problem(), None);
    }

    /// Counts how often the session tells that the person is let in.
    fn let_in_counter(session: &Session) -> Arc<AtomicUsize> {
        let told = Arc::new(AtomicUsize::new(0));
        let counter = told.clone();
        session.when_let_in(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        told
    }

    fn refuse(world: &World) {
        *world.exchange_answer.lock().unwrap() = (
            "400 Bad Request".to_string(),
            json!({"error": "invalid_grant"}),
        );
    }

    fn let_in(world: &World) {
        *world.exchange_answer.lock().unwrap() = (
            "200 OK".to_string(),
            json!({"access_token": "slt_", "expires_in": 900}),
        );
    }

    /// 231 b: a person the server refused hears once that it lets them in,
    /// from the request that got the token, however many follow.
    #[tokio::test]
    async fn a_person_let_in_after_a_refusal_is_told_once() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, _store) = world.session();
        let told = let_in_counter(&session);
        let http = reqwest::Client::new();
        refuse(&world);
        assert_eq!(
            session.bearer_at(&http, now).await,
            Err(BearerFault::NotUnlocked)
        );
        assert_eq!(
            session.bearer_at(&http, now + 30).await,
            Err(BearerFault::NotUnlocked)
        );
        assert_eq!(count(&told), 0);

        let_in(&world);
        world.elapsed_to(REFUSED_PAUSE);
        assert!(session.bearer_at(&http, now + 60).await.is_ok());
        assert_eq!(count(&told), 1);
        assert!(session.bearer_at(&http, now + 61).await.is_ok());
        assert_eq!(count(&told), 1);
    }

    /// A person the server lets in at once is told nothing: the onboarding
    /// says "You're in" itself.
    #[tokio::test]
    async fn a_person_let_in_at_once_is_not_told() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, _store) = world.session();
        let told = let_in_counter(&session);
        let http = reqwest::Client::new();
        assert!(session.bearer_at(&http, now).await.is_ok());
        assert!(session.bearer_at(&http, now + 10).await.is_ok());
        assert_eq!(count(&told), 0);
    }

    /// A person who signs out while waiting and signs in again is told
    /// nothing when the new sign-in gets a token.
    #[tokio::test]
    async fn signing_out_while_waiting_to_be_let_in_ends_the_wait() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, _store) = world.session();
        let told = let_in_counter(&session);
        let http = reqwest::Client::new();
        refuse(&world);
        assert_eq!(
            session.bearer_at(&http, now).await,
            Err(BearerFault::NotUnlocked)
        );
        session.end().await;

        let_in(&world);
        let claims = IdClaims {
            subject: "dex-sub-1".to_string(),
            email: None,
            expires_at: now + 3_600,
            issued_at: now,
        };
        session
            .begin(
                world.stored(),
                id_token_at(&world.issuer(), now, now + 3_600),
                claims,
                now,
            )
            .await
            .unwrap();
        assert!(session.bearer_at(&http, now + 5).await.is_ok());
        assert_eq!(count(&told), 0);
    }

    #[tokio::test]
    async fn requests_at_the_same_time_renew_once() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, _store) = world.session();
        let http = reqwest::Client::new();
        let (one, two, three) = tokio::join!(
            session.bearer_at(&http, now),
            session.bearer_at(&http, now),
            session.bearer_at(&http, now)
        );
        assert_eq!(
            (one.unwrap(), two.unwrap(), three.unwrap()),
            ("slt_1".into(), "slt_1".into(), "slt_1".into())
        );
        assert_eq!((count(&world.renewals), count(&world.exchanges)), (1, 1));
    }

    #[tokio::test]
    async fn ending_forgets_the_sign_in_and_its_tokens() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, store) = world.session();
        let http = reqwest::Client::new();
        session.bearer_at(&http, now).await.unwrap();
        let ended = session.end().await.unwrap();
        assert_eq!(ended.refresh_token, "refresh-1");
        assert_eq!(store.load(), None);
        assert_eq!(
            session.bearer_at(&http, now + 1).await,
            Err(BearerFault::Expired)
        );
        assert_eq!(count(&world.exchanges), 1, "the token in memory went too");
    }

    #[test]
    fn a_sign_in_goes_by_server_provider_and_person() {
        let stored = ServerSignInStored {
            server: "https://api.danywhere.net/auth/v1".into(),
            provider: "google".into(),
            subject: "sub-1".into(),
            refresh_token: "1//secret".into(),
            ..Default::default()
        };
        let identity = identity_of(&stored);
        assert_eq!(identity, "https://api.danywhere.net/auth/v1 google sub-1");
        assert!(!identity.contains("secret"));
    }

    #[test]
    fn the_sign_in_file_keeps_the_sign_in_and_the_pasted_key() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path().join("signin.json"));
        assert_eq!(SignInStore::load(&vault), None);
        let stored = ServerSignInStored {
            refresh_token: "r".into(),
            subject: "s".into(),
            ..Default::default()
        };
        SignInStore::save(&vault, &stored).unwrap();
        assert_eq!(SignInStore::load(&vault), Some(stored));
        SignInStore::end(&vault).unwrap();
        assert_eq!(SignInStore::load(&vault), None);

        assert_eq!(vault.pasted_key(), None);
        vault.set_pasted_key(Some("  sl_pasted \n")).unwrap();
        assert_eq!(vault.pasted_key().as_deref(), Some("sl_pasted"));
        vault.set_pasted_key(Some("   ")).unwrap();
        assert_eq!(vault.pasted_key(), None);
    }

    #[tokio::test]
    async fn a_sign_in_ends_ninety_days_after_it_was_made() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, store) = world.session();
        let mut stored = world.stored();
        stored.signed_in_at = now - SIGN_IN_LIFETIME + 10;
        *store.stored.lock().unwrap() = Some(stored);
        let http = reqwest::Client::new();
        assert_eq!(session.bearer_at(&http, now).await.unwrap(), "slt_1");
        // Ten seconds on, the token in memory would still hold: the
        // sign-in's end comes first.
        assert_eq!(
            session.bearer_at(&http, now + 11).await,
            Err(BearerFault::Expired)
        );
        assert_eq!(store.load(), None);
        assert_eq!(session.problem(), Some(BearerFault::Expired));
        assert_eq!(count(&world.exchanges), 1);
    }

    #[tokio::test]
    async fn a_sign_in_unused_for_thirty_days_ends() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, store) = world.session();
        let mut stored = world.stored();
        stored.signed_in_at = now - 40 * DAY;
        stored.last_used_at = now - UNUSED_LIMIT - 1;
        *store.stored.lock().unwrap() = Some(stored);
        let http = reqwest::Client::new();
        assert_eq!(
            session.bearer_at(&http, now).await,
            Err(BearerFault::Expired)
        );
        assert_eq!(store.load(), None);
        assert_eq!((count(&world.renewals), count(&world.exchanges)), (0, 0));
    }

    #[tokio::test]
    async fn use_is_noted_once_a_day_at_most() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, store) = world.session();
        let mut stored = world.stored();
        stored.signed_in_at = now - 10 * DAY;
        stored.last_used_at = now - 2 * DAY;
        *store.stored.lock().unwrap() = Some(stored);
        let http = reqwest::Client::new();
        session.bearer_at(&http, now).await.unwrap();
        assert_eq!(store.load().unwrap().last_used_at, now);
        let saves = || store.log.lock().unwrap().len();
        let after_first = saves();
        // Within the day: used, not noted again.
        session.bearer_at(&http, now + 100).await.unwrap();
        session.bearer_at(&http, now + 700).await.unwrap();
        assert_eq!(saves(), after_first, "nothing saved within the day");
        assert_eq!(store.load().unwrap().last_used_at, now);
        // A day on: noted again.
        session.bearer_at(&http, now + DAY).await.unwrap();
        assert_eq!(store.load().unwrap().last_used_at, now + DAY);
    }

    /// The app knows from the sign-in's dates alone when it has run its
    /// time, without asking anybody.
    #[test]
    fn a_sign_in_has_run_its_time_by_its_dates_alone() {
        let now = 1_800_000_000;
        let stored = |signed_in_ago: i64, used_ago: i64| ServerSignInStored {
            signed_in_at: now - signed_in_ago,
            last_used_at: now - used_ago,
            ..crate::post_process_signin::vault::ServerSignInStored::default()
        };
        assert!(!has_run_its_time(&stored(DAY, DAY), now));
        assert!(!has_run_its_time(
            &stored(SIGN_IN_LIFETIME, UNUSED_LIMIT),
            now
        ));
        assert!(has_run_its_time(&stored(SIGN_IN_LIFETIME + 1, DAY), now));
        assert!(has_run_its_time(&stored(DAY, UNUSED_LIMIT + 1), now));

        let store = Arc::new(MemoryStore::default());
        let session = Session::new(store.clone());
        assert!(session.ended_at(now), "no sign-in at all");
        *store.stored.lock().unwrap() = Some(stored(DAY, DAY));
        assert!(!session.ended_at(now));
        assert!(session.ended_at(now + UNUSED_LIMIT));
        assert!(store.log.lock().unwrap().is_empty(), "nothing changed");
    }

    // --- A token the server refused while the app took it for valid ----

    /// The server refused the token it gave a moment ago (a token taken
    /// back, a server started anew): a new exchange with the ID token held,
    /// no new sign-in at the provider.
    #[tokio::test]
    async fn a_refused_token_is_renewed_by_a_new_exchange() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, store) = world.session();
        let http = reqwest::Client::new();
        assert_eq!(session.bearer_at(&http, now).await.unwrap(), "slt_1");
        assert_eq!(
            session
                .renew_refused_at(&http, "slt_1", &identity_of(&world.stored()), now)
                .await,
            Ok("slt_2".to_string())
        );
        assert_eq!((count(&world.renewals), count(&world.exchanges)), (1, 2));
        assert_eq!(session.problem(), None);
        assert!(store.load().is_some());
        // The renewed token is the one held from now on.
        assert_eq!(session.bearer_at(&http, now + 1).await.unwrap(), "slt_2");
        assert_eq!(count(&world.exchanges), 2);
    }

    /// Two requests refused at the same time renew once together, and a
    /// refusal that comes after the renewal of the same old token gets the
    /// renewed one without asking anybody.
    #[tokio::test]
    async fn two_refusals_at_once_renew_once() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, _store) = world.session();
        let http = reqwest::Client::new();
        assert_eq!(session.bearer_at(&http, now).await.unwrap(), "slt_1");
        let identity = identity_of(&world.stored());
        let (one, other) = tokio::join!(
            session.renew_refused_at(&http, "slt_1", &identity, now),
            session.renew_refused_at(&http, "slt_1", &identity, now)
        );
        assert_eq!(one, Ok("slt_2".to_string()));
        assert_eq!(other, Ok("slt_2".to_string()));
        assert_eq!(count(&world.exchanges), 2);
        assert_eq!(
            session
                .renew_refused_at(&http, "slt_1", &identity_of(&world.stored()), now + 5)
                .await,
            Ok("slt_2".to_string())
        );
        assert_eq!((count(&world.renewals), count(&world.exchanges)), (1, 2));
    }

    /// The sign-in changed between the request and its refusal (signed in
    /// at another server, or as somebody else, or signed out): nothing is
    /// renewed, and the refused token comes back as it was, so that the
    /// refusal stands and no token of the new sign-in goes where the
    /// refused one went.
    #[tokio::test]
    async fn a_refusal_of_another_sign_ins_token_renews_nothing() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, store) = world.session();
        let http = reqwest::Client::new();
        assert_eq!(session.bearer_at(&http, now).await.unwrap(), "slt_1");
        let before = identity_of(&world.stored());
        for changed in ["server", "subject"] {
            let mut other = world.stored();
            if changed == "server" {
                other.server = "https://elsewhere.example/auth/v1".to_string();
            } else {
                other.subject = "somebody-else".to_string();
            }
            *store.stored.lock().unwrap() = Some(other);
            assert_eq!(
                session.renew_refused_at(&http, "slt_1", &before, now).await,
                Ok("slt_1".to_string()),
                "{changed}"
            );
        }
        *store.stored.lock().unwrap() = None;
        assert_eq!(
            session.renew_refused_at(&http, "slt_1", &before, now).await,
            Ok("slt_1".to_string())
        );
        // Only the first token's refresh and exchange: nothing renewed.
        assert_eq!((count(&world.renewals), count(&world.exchanges)), (1, 1));
        assert_eq!(session.problem(), None);
    }

    /// A person the server no longer lets in, whose token was still valid:
    /// the request is refused (401) and the exchange for a new token too
    /// (400 `invalid_grant`). Not let in, as a first exchange that is
    /// refused says: the sign-in stays, and the exchange is asked again
    /// after the pause, as for any person not let in yet.
    #[tokio::test]
    async fn a_person_locked_out_with_a_valid_token_is_not_let_in_and_stays_signed_in() {
        let now = 1_800_000_000;
        let mut world = world(now).await;
        let (session, store) = world.session();
        let http = reqwest::Client::new();
        assert_eq!(session.bearer_at(&http, now).await.unwrap(), "slt_1");
        *world.exchange_answer.lock().unwrap() = (
            "400 Bad Request".to_string(),
            json!({"error": "invalid_grant"}),
        );
        assert_eq!(
            session
                .renew_refused_at(&http, "slt_1", &identity_of(&world.stored()), now)
                .await,
            Err(BearerFault::NotUnlocked)
        );
        assert_eq!(session.problem(), Some(BearerFault::NotUnlocked));
        assert!(store.load().is_some(), "the sign-in stays");
        assert!(!store.log.lock().unwrap().iter().any(|line| line == "end"));
        // Within the pause nothing is asked; after it, the exchange again.
        assert_eq!(
            session.bearer_at(&http, now + 1).await,
            Err(BearerFault::NotUnlocked)
        );
        assert_eq!(count(&world.exchanges), 2);
        *world.exchange_answer.lock().unwrap() = (
            "200 OK".to_string(),
            json!({"access_token": "slt_", "expires_in": 900}),
        );
        world.elapsed_to(REFUSED_PAUSE);
        assert_eq!(
            session.bearer_at(&http, now + REFUSED_PAUSE).await,
            Ok("slt_3".to_string())
        );
        assert_eq!(session.problem(), None);
    }

    /// A renewal that doesn't get through (the server's exchange is busy,
    /// fails or isn't reached) says why and keeps the sign-in: it is no
    /// refusal of the person.
    #[tokio::test]
    async fn a_renewal_that_fails_says_why_and_keeps_the_sign_in() {
        let now = 1_800_000_000;
        for (status, fault) in [
            ("503 Service Unavailable", BearerFault::Busy),
            ("500 Internal Server Error", BearerFault::Unreachable),
        ] {
            let mut world = world(now).await;
            let (session, store) = world.session();
            let http = reqwest::Client::new();
            session.bearer_at(&http, now).await.unwrap();
            *world.exchange_answer.lock().unwrap() =
                (status.to_string(), json!({"error": "server_error"}));
            assert_eq!(
                session
                    .renew_refused_at(&http, "slt_1", &identity_of(&world.stored()), now)
                    .await,
                Err(fault),
                "{status}"
            );
            assert!(store.load().is_some(), "{status}");
            assert_eq!(session.problem(), Some(fault));
            // Back: the next request gets a token.
            *world.exchange_answer.lock().unwrap() = (
                "200 OK".to_string(),
                json!({"access_token": "slt_", "expires_in": 900}),
            );
            assert_eq!(
                session.bearer_at(&http, now + 1).await,
                Ok("slt_3".to_string()),
                "{status}"
            );
        }

        // Offline: nobody listens at the exchange's address.
        let mut world = world(now).await;
        let (session, store) = world.session();
        let http = reqwest::Client::new();
        session.bearer_at(&http, now).await.unwrap();
        store.stored.lock().unwrap().as_mut().unwrap().exchange = format!(
            "{}/auth/v1/token",
            danywhere_core::test_ports::refused_url()
        );
        assert_eq!(
            session
                .renew_refused_at(&http, "slt_1", &identity_of(&world.stored()), now)
                .await,
            Err(BearerFault::Unreachable)
        );
        assert!(store.load().is_some());
    }
}

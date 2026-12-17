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
/// After the server didn't let the person in, so long (seconds) until the
/// app asks again.
pub const REFUSED_PAUSE: i64 = 60;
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

/// What lives in memory only, beside the stored sign-in.
#[derive(Default)]
struct Held {
    /// The provider's ID token and what it names.
    id_token: Option<(String, IdClaims)>,
    /// The server's token.
    token: Option<Exchanged>,
    /// Until when the server isn't asked again after it didn't let the
    /// person in.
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
}

/// What is told when a person the server refused is let in.
type LetInTold = Arc<dyn Fn() + Send + Sync>;

impl Session {
    /// [`with_clock`](Self::with_clock) on the system's clock, for the
    /// tests of the session alone.
    #[cfg(test)]
    pub fn new(store: Arc<dyn SignInStore>) -> Session {
        Session::with_clock(store, super::system_clock())
    }

    /// The sign-in as requests use it, telling the time by `clock`.
    pub fn with_clock(store: Arc<dyn SignInStore>, clock: super::Clock) -> Session {
        Session {
            store,
            held: futures_util::lock::Mutex::new(Held::default()),
            problem: Mutex::new(None),
            let_in: Mutex::new(LetInWatch::default()),
            when_let_in: Mutex::new(None),
            clock,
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
                .is_some_and(|token| token.token == refused)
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
        if let Some(token) = &held.token {
            if token.expires_at - now > RENEW_BEFORE {
                return Ok(token.token.clone());
            }
        }
        if held.refused_until.is_some_and(|until| now < until) {
            return Err(BearerFault::NotUnlocked);
        }
        let usable = held.id_token.as_ref().filter(|(_, claims)| {
            claims.expires_at - now >= ID_TOKEN_MARGIN && now - claims.issued_at < ID_TOKEN_MAX_AGE
        });
        let id_token = match usable {
            Some((token, _)) => token.clone(),
            None => match self.renewed_id_token(http, stored).await {
                Ok((token, claims)) => {
                    held.id_token = Some((token.clone(), claims));
                    token
                }
                Err(BearerFault::Expired) => {
                    *held = Held::default();
                    return Err(BearerFault::Expired);
                }
                Err(fault) => return Err(fault),
            },
        };
        match exchange::exchange(http, &stored.exchange, &id_token, now).await {
            Ok(exchanged) => {
                let token = exchanged.token.clone();
                held.token = Some(exchanged);
                held.refused_until = None;
                Ok(token)
            }
            Err(BearerFault::NotUnlocked) => {
                log::info!("The server doesn't let the signed-in person in (yet)");
                held.token = None;
                held.refused_until = Some(now + REFUSED_PAUSE);
                Err(BearerFault::NotUnlocked)
            }
            Err(fault) => {
                held.token = None;
                Err(fault)
            }
        }
    }

    /// A new sign-in from the browser: keeps `stored` in place of any
    /// earlier one and starts with the ID token it came with.
    pub async fn begin(
        &self,
        stored: ServerSignInStored,
        id_token: String,
        claims: IdClaims,
    ) -> Result<(), String> {
        let mut held = self.held.lock().await;
        self.store.save(&stored)?;
        *held = Held {
            id_token: Some((id_token, claims)),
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
    }

    pub(crate) fn id_token_at(issuer: &str, iat: i64, exp: i64) -> String {
        jwt(&json!({"iss": issuer, "aud": CLIENT, "sub": "dex-sub-1",
                    "email": "jo@example.com", "iat": iat, "exp": exp}))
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
            (Arc::new(Session::new(store.clone())), store)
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
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = closed.local_addr().unwrap();
        drop(closed);
        store.stored.lock().unwrap().as_mut().unwrap().exchange =
            format!("http://{address}/auth/v1/token");
        assert_eq!(
            session
                .renew_refused_at(&http, "slt_1", &identity_of(&world.stored()), now)
                .await,
            Err(BearerFault::Unreachable)
        );
        assert!(store.load().is_some());
    }
}

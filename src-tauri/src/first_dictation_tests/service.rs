//! The service as the tests of the whole way meet it: one stub server
//! (`danywhere_transcription::sharplight_client::stub`) that answers what
//! DanyWhere's service answers, from the table `the_way.json`:
//!
//! - the identity provider (Dex in front of GitHub): its discovery, its
//!   page, which sends the browser back to the app's loopback port with a
//!   code, and its token endpoint, which redeems a code only with the
//!   verifier whose challenge the page got (PKCE, S256) and renews the ID
//!   token with the refresh token it handed out last (a new one each time,
//!   as Dex does);
//! - the server's sign-in: its offer and its exchange of an ID token for a
//!   token of its own, which holds `token_lifetime_s` by the test's clock
//!   and is refused (`invalid_grant`) while the person isn't let in, and,
//!   as Sharplight does, also for an ID token that ran out more than a
//!   minute before;
//! - the server's API, each request only with a token that holds now: the
//!   model list, the map of which model writes which language, a piece of
//!   a recording, a recording's live words and a post-processing.
//!
//! Time is the test's: [`Service::clock`] is what the app's sign-in reads,
//! and [`Service::advance`] moves it on, so a token runs out when the test
//! says so and never because the machine was slow.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use danywhere_transcription::sharplight_client::stub::{Answer, Request, Stub};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::server_signin::exchange::{GRANT_TYPE, ID_TOKEN_TYPE};
use crate::server_signin::fake::{form_of, jwt};
use crate::server_signin::Clock;

/// The table both sides read.
pub const THE_WAY: &str = include_str!("the_way.json");

/// [`THE_WAY`] read.
pub fn the_way() -> Value {
    serde_json::from_str(THE_WAY).expect("the_way.json reads")
}

/// How long (seconds) past its end the server's exchange still takes an ID
/// token, as Sharplight does.
const EXCHANGE_LEEWAY: i64 = 60;

/// The time the test's clock starts at: 2026-12-16, 09:00 UTC.
pub const START: i64 = 1_797_411_600;

/// What the service remembers.
#[derive(Default)]
struct World {
    /// The person is let in: the exchange hands out tokens.
    let_in: bool,
    /// The provider refuses every renewal (the person took DanyWhere's
    /// access back, or the provider ended the sign-in).
    renewal_refused: bool,
    /// The codes the page handed out and not redeemed yet, each with the
    /// challenge and the redirect URI the page got.
    codes: HashMap<String, (String, String)>,
    /// The refresh token the provider handed out last.
    refresh_token: Option<String>,
    /// The server's tokens, each with when it runs out.
    tokens: HashMap<String, i64>,
    /// For names that differ.
    counter: u32,
    /// The tokens of the server's that a request carried after they ran
    /// out, for the test to look at.
    ran_out: Vec<String>,
    /// Tokens the server took back before they ran out: refused with 401.
    taken_back: std::collections::HashSet<String>,
    /// The server refuses every token it hands out (with 401).
    refuses_every_token: bool,
    /// How many ID tokens the exchange refused because they had run out.
    run_out_id_tokens: usize,
}

/// The test service.
#[derive(Clone)]
pub struct Service {
    pub stub: Stub,
    world: Arc<Mutex<World>>,
    now: Arc<AtomicI64>,
}

impl Service {
    /// A service that lets the person in or not yet.
    pub fn start(let_in: bool) -> Service {
        let stub = Stub::start();
        let service = Service {
            stub,
            world: Arc::new(Mutex::new(World {
                let_in,
                ..World::default()
            })),
            now: Arc::new(AtomicI64::new(START)),
        };
        service.serve();
        service
    }

    /// The address the settings name, `http://127.0.0.1:<port>/v1`.
    pub fn address(&self) -> String {
        self.stub.base()
    }

    /// The service's host and port.
    pub fn host(&self) -> String {
        let address = self.address();
        address
            .trim_start_matches("http://")
            .trim_end_matches("/v1")
            .to_string()
    }

    /// The service's host without its port, as the link names the server
    /// (`{server}` in the table's states of the link).
    pub fn host_name(&self) -> String {
        "127.0.0.1".to_string()
    }

    /// The test's clock, as the app's sign-in reads it.
    pub fn clock(&self) -> Clock {
        let now = self.now.clone();
        Arc::new(move || now.load(Ordering::SeqCst))
    }

    /// Moves the test's clock on by `seconds`.
    pub fn advance(&self, seconds: i64) {
        self.now.fetch_add(seconds, Ordering::SeqCst);
    }

    /// The server lets the person in from now on.
    pub fn let_in(&self) {
        self.world().let_in = true;
    }

    /// The server no longer lets the person in (its exchange answers
    /// `invalid_grant`), while the tokens it handed out still hold.
    pub fn lock_out(&self) {
        self.world().let_in = false;
    }

    /// The provider refuses every renewal from now on.
    pub fn refuse_renewals(&self) {
        self.world().renewal_refused = true;
    }

    /// The server takes back every token it handed out so far, before it
    /// runs out (a server started anew, a token withdrawn): a request with
    /// one is refused with 401 although the app takes it for valid.
    pub fn take_back_tokens(&self) {
        let mut world = self.world();
        let handed_out: Vec<String> = world.tokens.keys().cloned().collect();
        world.taken_back.extend(handed_out);
    }

    /// The server refuses every token, also those it hands out from now on.
    pub fn refuse_every_token(&self) {
        self.world().refuses_every_token = true;
    }

    /// The ID tokens the server's exchange refused because they had run
    /// out by the server's clock.
    pub fn run_out_id_tokens(&self) -> usize {
        self.world().run_out_id_tokens
    }

    /// The server's tokens that a request carried after they ran out.
    pub fn ran_out(&self) -> Vec<String> {
        self.world().ran_out.clone()
    }

    /// The tokens the exchange handed out so far.
    pub fn tokens_handed_out(&self) -> usize {
        self.world().tokens.len()
    }

    /// The requests to `path` so far.
    pub fn seen_at(&self, path: &str) -> Vec<Request> {
        self.stub.seen_at(path)
    }

    fn world(&self) -> std::sync::MutexGuard<'_, World> {
        self.world.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn serve(&self) {
        let way = the_way();
        let service = way["service"].clone();
        let person = way["person"].clone();
        let root = format!("http://{}", self.host());
        let issuer = format!("{root}/dex");
        let client_id = service["providers"][0]["client_id"]
            .as_str()
            .expect("a client id")
            .to_string();

        // The server's offer of a sign-in and the provider's discovery.
        let mut providers = service["providers"].clone();
        for provider in providers.as_array_mut().expect("providers") {
            provider["issuer"] = json!(issuer);
        }
        let offer = json!({
            "providers": providers,
            "exchange": format!("{root}/auth/v1/token"),
            "console": service["console"],
        });
        self.stub.handle(
            "/auth/v1/providers",
            Arc::new(move |_| Answer::json(200, &offer.to_string())),
        );
        let discovery = json!({
            "issuer": issuer,
            "authorization_endpoint": format!("{issuer}/auth"),
            "token_endpoint": format!("{issuer}/token"),
        });
        self.stub.handle(
            "/dex/.well-known/openid-configuration",
            Arc::new(move |_| Answer::json(200, &discovery.to_string())),
        );

        // The provider's page: the person signs in there, and it sends the
        // browser back with a code.
        let (world, expected) = (self.world.clone(), client_id.clone());
        self.stub.handle(
            "/dex/auth",
            Arc::new(move |request| {
                let query = query_of(&request.path);
                let field = |name: &str| query.get(name).cloned().unwrap_or_default();
                if field("client_id") != expected
                    || field("response_type") != "code"
                    || field("code_challenge_method") != "S256"
                    || field("code_challenge").is_empty()
                    || field("redirect_uri").is_empty()
                {
                    return Answer::json(400, r#"{"error":"invalid_request"}"#);
                }
                let mut world = world.lock().unwrap_or_else(PoisonError::into_inner);
                world.counter += 1;
                let code = format!("code-{}", world.counter);
                world.codes.insert(
                    code.clone(),
                    (field("code_challenge"), field("redirect_uri")),
                );
                let back = reqwest::Url::parse_with_params(
                    &field("redirect_uri"),
                    &[("code", code.as_str()), ("state", field("state").as_str())],
                )
                .expect("a redirect URI");
                Answer::json(302, "{}").with_header("Location", back.as_str())
            }),
        );

        // The provider's token endpoint.
        let (world, now) = (self.world.clone(), self.now.clone());
        let id_token_lifetime = service["id_token_lifetime_s"].as_i64().expect("a lifetime");
        let (issuer_for_tokens, client) = (issuer.clone(), client_id.clone());
        self.stub.handle(
            "/dex/token",
            Arc::new(move |request| {
                let form = form_of(&String::from_utf8_lossy(&request.body));
                let field = |name: &str| form.get(name).cloned().unwrap_or_default();
                let refused = || Answer::json(400, r#"{"error":"invalid_grant"}"#);
                let mut world = world.lock().unwrap_or_else(PoisonError::into_inner);
                if field("client_id") != client {
                    return Answer::json(401, r#"{"error":"invalid_client"}"#);
                }
                match field("grant_type").as_str() {
                    "authorization_code" => {
                        let Some((challenge, redirect)) = world.codes.remove(&field("code")) else {
                            return refused();
                        };
                        if redirect != field("redirect_uri")
                            || challenge_of(&field("code_verifier")) != challenge
                        {
                            return refused();
                        }
                    }
                    "refresh_token" => {
                        if world.renewal_refused
                            || world.refresh_token.as_deref()
                                != Some(field("refresh_token").as_str())
                        {
                            return refused();
                        }
                    }
                    _ => return Answer::json(400, r#"{"error":"unsupported_grant_type"}"#),
                }
                world.counter += 1;
                let refresh = format!("refresh-{}", world.counter);
                world.refresh_token = Some(refresh.clone());
                let issued = now.load(Ordering::SeqCst);
                let id_token = jwt(&json!({
                    "iss": issuer_for_tokens,
                    "aud": client,
                    "sub": person["subject"],
                    "email": person["email"],
                    "iat": issued,
                    "exp": issued + id_token_lifetime,
                }));
                Answer::json(
                    200,
                    &json!({
                        "id_token": id_token,
                        "refresh_token": refresh,
                        "access_token": "dex-access",
                        "token_type": "bearer",
                    })
                    .to_string(),
                )
            }),
        );

        // The server's exchange: an ID token that holds now for a token of
        // its own, once the person is let in.
        let (world, now) = (self.world.clone(), self.now.clone());
        let lifetime = service["token_lifetime_s"].as_i64().expect("a lifetime");
        let (issuer_for_exchange, client) = (issuer.clone(), client_id.clone());
        self.stub.handle(
            "/auth/v1/token",
            Arc::new(move |request| {
                let form = form_of(&String::from_utf8_lossy(&request.body));
                let field = |name: &str| form.get(name).cloned().unwrap_or_default();
                let at = now.load(Ordering::SeqCst);
                let claims = claims_of(&field("subject_token"));
                let well_formed = field("grant_type") == GRANT_TYPE
                    && field("subject_token_type") == ID_TOKEN_TYPE;
                if !well_formed {
                    return Answer::json(400, r#"{"error":"invalid_request"}"#);
                }
                // Sharplight takes an ID token up to a minute past its end,
                // and refuses one that ran out with the answer a person not
                // let in gets: `invalid_grant`.
                let run_out = claims["exp"]
                    .as_i64()
                    .is_none_or(|exp| exp + EXCHANGE_LEEWAY <= at);
                let ours =
                    claims["iss"] == json!(issuer_for_exchange) && claims["aud"] == json!(client);
                let mut world = world.lock().unwrap_or_else(PoisonError::into_inner);
                if run_out {
                    world.run_out_id_tokens += 1;
                }
                if run_out || !ours {
                    return Answer::json(400, r#"{"error":"invalid_grant"}"#);
                }
                if !world.let_in {
                    return Answer::json(400, r#"{"error":"invalid_grant"}"#);
                }
                world.counter += 1;
                let token = format!("slt_{}", world.counter);
                world.tokens.insert(token.clone(), at + lifetime);
                Answer::json(
                    200,
                    &json!({
                        "access_token": token,
                        "issued_token_type": "urn:ietf:params:oauth:token-type:access_token",
                        "token_type": "Bearer",
                        "expires_in": lifetime,
                    })
                    .to_string(),
                )
            }),
        );

        // The API, each with a token that holds now.
        let models = service["models"].to_string();
        self.api("/v1/models", move |_| Answer::json(200, &models));
        let map = service["speech_models"].to_string();
        self.stub.handle(
            "/danywhere/speech-models.json",
            Arc::new(move |_| Answer::json(200, &map)),
        );
        let writer = service["speech_models"]["default"]["whole"][0]
            .as_str()
            .unwrap()
            .to_string();
        let live = service["speech_models"]["default"]["live"][0]
            .as_str()
            .unwrap()
            .to_string();
        let text = service["transcript"].as_str().unwrap().to_string();
        let words = service["live_words"].as_str().unwrap().to_string();
        self.api("/v1/audio/transcriptions", move |request| {
            let upgrade = request
                .headers
                .get("upgrade")
                .is_some_and(|value| value.eq_ignore_ascii_case("websocket"));
            if upgrade {
                if query_of(&request.path).get("model") != Some(&live) {
                    return Answer::json(404, r#"{"error":{"code":"model_not_found"}}"#);
                }
                let event = json!({"type": "transcript.final", "text": words}).to_string();
                return Answer::live(&[(3200, event.as_str())]);
            }
            if request.field("model").as_deref() != Some(writer.as_str())
                || request.file().is_none_or(|file| file.len() <= 44)
            {
                return Answer::json(400, r#"{"error":{"code":"invalid_request"}}"#);
            }
            Answer::json(200, &json!({ "text": text }).to_string())
        });
        let chat_model = way["window"]["post_process_model"]
            .as_str()
            .unwrap()
            .to_string();
        let polished = service["post_processed"].as_str().unwrap().to_string();
        self.api("/v1/chat/completions", move |request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
            if body["model"] != json!(chat_model) {
                return Answer::json(404, r#"{"error":{"code":"model_not_found"}}"#);
            }
            let field = danywhere_core::llm_request::PARTS_FIELD;
            let content = json!({ field: [polished] }).to_string();
            Answer::json(
                200,
                &json!({
                    "id": "chatcmpl-1",
                    "object": "chat.completion",
                    "model": chat_model,
                    "choices": [{
                        "index": 0,
                        "message": {"role": "assistant", "content": content},
                        "finish_reason": "stop"
                    }]
                })
                .to_string(),
            )
        });
    }

    /// `path` of the API answers with `answer`, for a request whose token
    /// holds now; anything else gets Sharplight's 401.
    fn api(&self, path: &str, answer: impl Fn(&Request) -> Answer + Send + Sync + 'static) {
        let (world, now) = (self.world.clone(), self.now.clone());
        self.stub.handle(
            path,
            Arc::new(move |request| {
                let bearer = request
                    .headers
                    .get("authorization")
                    .and_then(|value| value.strip_prefix("Bearer "))
                    .unwrap_or_default()
                    .to_string();
                let at = now.load(Ordering::SeqCst);
                let holds = {
                    let mut world = world.lock().unwrap_or_else(PoisonError::into_inner);
                    let until = world.tokens.get(&bearer).copied();
                    if until.is_some_and(|until| until <= at) {
                        world.ran_out.push(bearer.clone());
                    }
                    until.is_some_and(|until| until > at)
                        && !world.refuses_every_token
                        && !world.taken_back.contains(&bearer)
                };
                if holds {
                    answer(request)
                } else {
                    Answer::json(
                        401,
                        r#"{"error":{"message":"The token is not valid.","code":"invalid_token"}}"#,
                    )
                }
            }),
        );
    }
}

/// The query of a request's path.
fn query_of(path: &str) -> HashMap<String, String> {
    reqwest::Url::parse(&format!("http://stub.invalid{path}"))
        .map(|url| {
            url.query_pairs()
                .map(|(key, value)| (key.into_owned(), value.into_owned()))
                .collect()
        })
        .unwrap_or_default()
}

/// The S256 challenge of `verifier` (RFC 7636, 4.2), computed here and not
/// with the app's code, so that the app's mistake can't hide.
fn challenge_of(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// The claims of a JWT, `null` for anything else.
fn claims_of(token: &str) -> Value {
    token
        .split('.')
        .nth(1)
        .and_then(|payload| URL_SAFE_NO_PAD.decode(payload).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null)
}

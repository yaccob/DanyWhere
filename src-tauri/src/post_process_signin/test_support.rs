//! What the sign-in's tests share: a fake host, a fake server in the
//! providers' place, the test playing the browser, and the tokens and
//! settings the tests start from.

use super::chatgpt::{self, ChatGptSession};
use super::completion::OpenRouterSignedIn;
use super::sign_ins::{CallbackPage, Endpoints, SignInHost, SignIns};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use danywhere_core::events::{SignInFinished, SignInProvider};
use danywhere_core::post_process_setup::with_defaults;
use danywhere_core::profile_layers;
use danywhere_core::profile_layers::Scope;
use danywhere_core::settings::{get_default_settings, AppSettings, PostProcessMode};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

pub(super) const STORED_MODELS: &str = include_str!("testdata/openrouter_models.json");
pub(super) const NEW_KEY: &str = "sk-or-v1-new-key-for-the-test";
pub(super) const ISSUED: &str = "oaiapp_issued_for_the_test";
pub(super) const HOST_ID: &str = "urn:uuid:3f2a6c1e-8d4b-4c7a-9e21-5b6d7f8a9c0d";
pub(super) const PLAN_SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// Long enough for any test's callback, short enough to notice a hang.
pub(super) const WAIT: Duration = Duration::from_secs(60);

pub(super) fn page() -> CallbackPage {
    CallbackPage {
        success: "Connected.".to_string(),
        failure: "That did not work.".to_string(),
        replaced: "Go on in the newer tab.".to_string(),
        signed_in: "You are signed in already.".to_string(),
        ended: "This sign-in has ended.".to_string(),
        language: "en".to_string(),
        rtl: false,
    }
}

// --- a fake host ---------------------------------------------------------

pub(super) struct FakeHost {
    pub(super) open_fails: bool,
    pub(super) opened: Mutex<Vec<String>>,
    pub(super) client_id: Mutex<Option<String>>,
    pub(super) host_id: Mutex<Option<String>>,
    pub(super) calls: Mutex<Vec<&'static str>>,
    pub(super) saved_client_ids: Mutex<Vec<String>>,
    pub(super) chatgpt: Mutex<Option<ChatGptSession>>,
    pub(super) openrouter: Mutex<Option<OpenRouterSignedIn>>,
    pub(super) events: UnboundedSender<SignInFinished>,
    /// How often the sign-in brought the window to the front.
    pub(super) fronted: Mutex<u32>,
}

pub(super) fn fake_host(
    client_id: Option<&str>,
    open_fails: bool,
) -> (Arc<FakeHost>, UnboundedReceiver<SignInFinished>) {
    let (events, received) = unbounded_channel();
    let host = FakeHost {
        open_fails,
        opened: Mutex::new(Vec::new()),
        client_id: Mutex::new(client_id.map(str::to_string)),
        host_id: Mutex::new(None),
        calls: Mutex::new(Vec::new()),
        saved_client_ids: Mutex::new(Vec::new()),
        chatgpt: Mutex::new(None),
        openrouter: Mutex::new(None),
        events,
        fronted: Mutex::new(0),
    };
    (Arc::new(host), received)
}

impl SignInHost for FakeHost {
    fn open_url(&self, url: &str) -> Result<(), String> {
        if self.open_fails {
            return Err("no browser".to_string());
        }
        self.opened.lock().unwrap().push(url.to_string());
        Ok(())
    }

    fn chatgpt_identity(&self) -> Result<(Option<String>, String), String> {
        self.calls.lock().unwrap().push("identity");
        let mut host_id = self.host_id.lock().unwrap();
        let id = host_id.get_or_insert_with(|| HOST_ID.to_string()).clone();
        Ok((self.client_id.lock().unwrap().clone(), id))
    }

    fn save_chatgpt_client_id(&self, client_id: &str) -> Result<(), String> {
        self.calls.lock().unwrap().push("save_client_id");
        self.saved_client_ids
            .lock()
            .unwrap()
            .push(client_id.to_string());
        *self.client_id.lock().unwrap() = Some(client_id.to_string());
        Ok(())
    }

    fn forget_chatgpt_client_id(&self) -> Result<(), String> {
        self.calls.lock().unwrap().push("forget_client");
        *self.client_id.lock().unwrap() = None;
        Ok(())
    }

    fn store_chatgpt(&self, session: ChatGptSession) -> Result<(), String> {
        self.calls.lock().unwrap().push("store_chatgpt");
        *self.chatgpt.lock().unwrap() = Some(session);
        Ok(())
    }

    fn store_openrouter(&self, signed_in: OpenRouterSignedIn) -> Result<(), String> {
        self.calls.lock().unwrap().push("store_openrouter");
        *self.openrouter.lock().unwrap() = Some(signed_in);
        Ok(())
    }

    fn finished(&self, event: SignInFinished) {
        let _ = self.events.send(event);
    }

    fn bring_to_front(&self) {
        *self.fronted.lock().unwrap() += 1;
    }
}

pub(super) async fn next_event(events: &mut UnboundedReceiver<SignInFinished>) -> SignInFinished {
    tokio::time::timeout(WAIT, events.recv())
        .await
        .expect("the sign-in ends in time")
        .expect("an event")
}

/// No further event within a moment.
pub(super) async fn no_more_events(events: &mut UnboundedReceiver<SignInFinished>) {
    let more = tokio::time::timeout(Duration::from_millis(400), events.recv()).await;
    assert!(more.is_err(), "unexpected event: {more:?}");
}

// --- a fake server -------------------------------------------------------

#[derive(Debug, Clone)]
pub(super) struct Seen {
    /// "POST /api/v1/auth/keys"
    pub(super) line: String,
    pub(super) body: String,
}

pub(super) type Handler = Arc<dyn Fn(&Seen) -> (String, String) + Send + Sync>;

/// Answers every request with what `handler` says (status, which may
/// carry header lines after it, and body), and keeps the requests.
pub(super) async fn serve(handler: Handler) -> (String, Arc<Mutex<Vec<Seen>>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut request = Vec::new();
            let mut buffer = [0_u8; 8192];
            let mut got = None;
            loop {
                let n = stream.read(&mut buffer).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&request).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        let first = text.lines().next().unwrap_or("");
                        let line = first.rsplit_once(' ').map_or(first, |(l, _)| l);
                        got = Some(Seen {
                            line: line.to_string(),
                            body: text[end + 4..].to_string(),
                        });
                        break;
                    }
                }
            }
            let Some(seen) = got else { continue };
            kept.lock().unwrap().push(seen.clone());
            let (status, body) = handler(&seen);
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes()).await;
        }
    });
    (format!("http://{address}"), seen)
}

pub(super) fn lines(seen: &Arc<Mutex<Vec<Seen>>>) -> Vec<String> {
    seen.lock()
        .unwrap()
        .iter()
        .map(|s| s.line.clone())
        .collect()
}

pub(super) fn key_info_body(free_tier: bool) -> String {
    json!({"data": {
        "label": "sk-or-v1-abc...xyz", "limit": 10, "limit_remaining": 10, "usage": 0,
        "is_free_tier": free_tier,
        "free_model_daily_requests": {"used": 0, "limit": 50, "remaining": 50}
    }})
    .to_string()
}

/// OpenRouter: the exchange, the key info and the model list.
pub(super) fn openrouter_handler(free_tier: bool, models_status: &'static str) -> Handler {
    Arc::new(move |seen: &Seen| match seen.line.as_str() {
        "POST /api/v1/auth/keys" => (
            "200 OK".to_string(),
            json!({"key": NEW_KEY, "user_id": "user_test"}).to_string(),
        ),
        "GET /api/v1/key" => ("200 OK".to_string(), key_info_body(free_tier)),
        "GET /api/v1/models" => (models_status.to_string(), STORED_MODELS.to_string()),
        _ => ("404 Not Found".to_string(), "{}".to_string()),
    })
}

pub(super) fn endpoints(openrouter_base: &str, chatgpt_base: &str) -> Endpoints {
    Endpoints {
        openrouter_base: openrouter_base.to_string(),
        chatgpt_token_url: format!("{chatgpt_base}/api/accounts/oauth/token"),
    }
}

pub(super) fn query_of(url: &str) -> HashMap<String, String> {
    reqwest::Url::parse(url)
        .expect("url parses")
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

/// Plays the browser: calls back on the redirect URI named by
/// `callback_param` in `auth_url`, with the state and `params`.
pub(super) async fn play_browser(
    auth_url: &str,
    callback_param: &str,
    params: &[(&str, &str)],
) -> Result<reqwest::StatusCode, reqwest::Error> {
    let query = query_of(auth_url);
    let redirect = query.get(callback_param).expect("a redirect URI").clone();
    let mut pairs: Vec<(&str, &str)> = params.to_vec();
    pairs.push(("state", query.get("state").expect("a state")));
    let url = reqwest::Url::parse_with_params(&redirect, &pairs).unwrap();
    reqwest::Client::new()
        .get(url)
        .send()
        .await
        .map(|response| response.status())
}

/// [`play_browser`], also reading the page the browser shows.
pub(super) async fn browser_page(
    auth_url: &str,
    callback_param: &str,
    params: &[(&str, &str)],
) -> Result<(reqwest::StatusCode, String), reqwest::Error> {
    let query = query_of(auth_url);
    let redirect = query.get(callback_param).expect("a redirect URI").clone();
    let mut pairs: Vec<(&str, &str)> = params.to_vec();
    pairs.push(("state", query.get("state").expect("a state")));
    let url = reqwest::Url::parse_with_params(&redirect, &pairs).unwrap();
    let response = reqwest::Client::new().get(url).send().await?;
    let status = response.status();
    Ok((status, response.text().await?))
}

pub(super) fn jwt(claims: &Value) -> String {
    let header = json!({"alg": "RS256", "typ": "JWT"});
    format!(
        "{}.{}.c2lnbmF0dXJl",
        URL_SAFE_NO_PAD.encode(header.to_string()),
        URL_SAFE_NO_PAD.encode(claims.to_string())
    )
}

pub(super) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// ChatGPT's token endpoint: a good answer for the nonce the test puts
/// into `nonce` once it knows the page's URL, with `scope`.
pub(super) fn chatgpt_handler(nonce: Arc<Mutex<String>>, scope: &'static str) -> Handler {
    Arc::new(move |seen: &Seen| {
        if seen.line != "POST /api/accounts/oauth/token" {
            return ("404 Not Found".to_string(), "{}".to_string());
        }
        let form = query_of(&format!("http://x/?{}", seen.body));
        let client = form.get("client_id").cloned().unwrap_or_default();
        let id_token = jwt(&json!({
            "iss": chatgpt::ISSUER, "aud": [client], "sub": "user-sub-1",
            "email": "jo@example.com", "exp": now() + 3600, "iat": now(),
            "nonce": nonce.lock().unwrap().clone(),
        }));
        let answer = json!({
            "access_token": "access-1", "refresh_token": "refresh-1", "id_token": id_token,
            "token_type": "Bearer", "expires_in": 3600, "scope": scope,
        });
        ("200 OK".to_string(), answer.to_string())
    })
}

pub(super) fn failing_handler(status: &'static str) -> Handler {
    Arc::new(move |_| {
        (
            status.to_string(),
            json!({"error": "server_error"}).to_string(),
        )
    })
}

/// Starts a ChatGPT sign-in with `saved` as the saved client against
/// `base`, calls back with `params` and returns how it ended.
pub(super) async fn chatgpt_sign_in_with(
    saved: Option<&str>,
    nonce: Option<Arc<Mutex<String>>>,
    base: &str,
    params: &[(&str, &str)],
) -> (Arc<FakeHost>, SignInFinished) {
    let (host, mut events) = fake_host(saved, false);
    let sign_ins = SignIns::default();
    let auth_url = sign_ins
        .start(
            SignInProvider::Chatgpt,
            page(),
            None,
            host.clone(),
            endpoints(base, base),
            WAIT,
        )
        .unwrap();
    if let Some(nonce) = nonce {
        *nonce.lock().unwrap() = query_of(&auth_url)["nonce"].clone();
    }
    play_browser(&auth_url, "redirect_uri", params)
        .await
        .unwrap();
    let event = next_event(&mut events).await;
    (host, event)
}

/// Starts an OpenRouter sign-in against `base`, answers the callback
/// with a code and returns how it ended.
pub(super) async fn openrouter_sign_in_against(base: &str) -> (Arc<FakeHost>, SignInFinished) {
    let (host, mut events) = fake_host(None, false);
    let sign_ins = SignIns::default();
    let auth_url = sign_ins
        .start(
            SignInProvider::Openrouter,
            page(),
            None,
            host.clone(),
            endpoints(base, base),
            WAIT,
        )
        .unwrap();
    play_browser(&auth_url, "callback_url", &[("code", "c")])
        .await
        .unwrap();
    let event = next_event(&mut events).await;
    (host, event)
}

// --- the app's side: settings and the sign-in's file ------------------------

/// New-install settings whose defaults never post-process, with a
/// profile "Work" that follows them.
pub(super) fn new_install() -> AppSettings {
    let mut settings = get_default_settings();
    danywhere_core::profiles::ensure_profiles(&mut settings);
    let profile = danywhere_core::profiles::profile_for_test(&settings, "work", "Work", |_| {});
    settings.profiles.push(profile);
    profile_layers::set_value(
        &mut settings,
        &Scope::Defaults,
        "post_process_mode",
        serde_json::to_value(PostProcessMode::Never).unwrap(),
    )
    .unwrap();
    settings
}

pub(super) fn chatgpt_session() -> ChatGptSession {
    ChatGptSession {
        client_id: ISSUED.to_string(),
        access_token: "chatgpt-access-secret-1".to_string(),
        refresh_token: "chatgpt-refresh-secret-1".to_string(),
        expires_at: now() + 3600,
        email: Some("someone@example.com".to_string()),
        plan: Some("plus".to_string()),
        subject: "user-subject-secret".to_string(),
        earliest_refresh_at: None,
    }
}

pub(super) fn defaults_entry(settings: &AppSettings, field: &str, id: &str) -> Option<String> {
    let layer = with_defaults(settings);
    let map = match field {
        "models" => &layer.post_process_models,
        "efforts" => &layer.post_process_efforts,
        _ => panic!("{field}"),
    };
    map.get(id).cloned()
}

pub(super) const PARTICLE: &str = "particle-ai/particle-1:free";
pub(super) const NEMOTRON: &str = "nvidia/nemotron-3.5-super-vl:free";

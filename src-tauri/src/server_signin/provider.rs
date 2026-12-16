//! The identity provider's side of a sign-in from the app (Google directly,
//! GitHub through the server's Dex): the page the browser opens (OAuth with
//! PKCE, RFC 7636, and a loopback callback, RFC 8252), a code redeemed for
//! the provider's tokens, the refresh token used and taken back
//! (RFC 7009), and the ID token's claims read.
//!
//! The app reads the ID token's claims without checking its signature: only
//! for when it runs out and whom it names on the page. The server checks it
//! when it exchanges it (Sharplight `docs/identity.md`, "On-behalf-of
//! tokens").

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde::Deserialize;

use super::offer::{Discovery, OfferedProvider};
use crate::post_process_signin::loopback::{CallbackHost, CallbackSpec, Pkce};
use crate::post_process_signin::{SignInCode, SignInFlow};
use danywhere_transcription::sharplight_client::{self, Answered};

/// The path the provider calls back on: the loopback address's root, which
/// Google's desktop clients and Dex's public clients take with any port.
pub const CALLBACK_PATH: &str = "/";

/// The provider's page for one sign-in.
pub struct ProviderFlow {
    authorization_endpoint: String,
    client_id: String,
    scopes: Vec<String>,
    authorize_params: Vec<(String, String)>,
}

impl ProviderFlow {
    pub fn new(provider: &OfferedProvider, discovery: &Discovery) -> ProviderFlow {
        ProviderFlow {
            authorization_endpoint: discovery.authorization_endpoint.clone(),
            client_id: provider.client_id.clone(),
            scopes: provider.scopes.clone(),
            authorize_params: provider.authorize_params.clone(),
        }
    }
}

/// The parameters the app sets itself, which the offer's own can't change.
const OWN_PARAMS: [&str; 7] = [
    "response_type",
    "client_id",
    "redirect_uri",
    "scope",
    "state",
    "code_challenge",
    "code_challenge_method",
];

impl SignInFlow for ProviderFlow {
    fn callback(&self) -> CallbackSpec {
        CallbackSpec {
            host: CallbackHost::Localhost,
            path: CALLBACK_PATH,
        }
    }

    fn authorize_url(&self, redirect_uri: &str, state: &str, pkce: &Pkce) -> String {
        let scope = self.scopes.join(" ");
        let mut params: Vec<(&str, &str)> = vec![
            ("response_type", "code"),
            ("client_id", &self.client_id),
            ("redirect_uri", redirect_uri),
            ("scope", &scope),
            ("state", state),
            ("code_challenge", &pkce.challenge),
            ("code_challenge_method", "S256"),
        ];
        params.extend(
            self.authorize_params
                .iter()
                .filter(|(name, _)| !OWN_PARAMS.contains(&name.as_str()))
                .map(|(name, value)| (name.as_str(), value.as_str())),
        );
        reqwest::Url::parse_with_params(&self.authorization_endpoint, &params)
            .map(String::from)
            .unwrap_or_else(|_| self.authorization_endpoint.clone())
    }
}

/// What the provider's token endpoint gave. Its `Debug` hides the tokens.
#[derive(Clone, PartialEq, Eq)]
pub struct ProviderTokens {
    pub id_token: String,
    /// A new refresh token; `None` when the provider keeps the old one
    /// (Google), never empty.
    pub refresh_token: Option<String>,
}

impl std::fmt::Debug for ProviderTokens {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ProviderTokens")
            .field("id_token", &"<hidden>")
            .field(
                "refresh_token",
                &self.refresh_token.as_ref().map(|_| "<hidden>"),
            )
            .finish()
    }
}

/// Why the provider gave no tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderError {
    /// It didn't answer, or answered 5xx.
    Unreachable,
    /// It answered 429.
    Busy,
    /// It refused the code or the refresh token (`invalid_grant`): the
    /// sign-in has ended.
    Refused,
    /// It refused the app's client, or the request (`invalid_client`, …).
    Misconfigured,
    /// Its answer lacks what the app needs (an ID token).
    Unusable,
}

/// The client that asks the provider, and how.
pub struct Client<'a> {
    pub http: &'a reqwest::Client,
    pub token_endpoint: &'a str,
    pub client_id: &'a str,
    pub client_secret: Option<&'a str>,
}

/// Redeems the code of a finished browser sign-in for the provider's
/// tokens; the answer must carry an ID token and a refresh token.
pub async fn redeem(
    client: &Client<'_>,
    code: &SignInCode,
) -> Result<ProviderTokens, ProviderError> {
    let tokens = token_request(
        client,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code.code),
            ("redirect_uri", &code.redirect_uri),
            ("code_verifier", &code.verifier),
        ],
    )
    .await?;
    // Without a refresh token the sign-in would end with its first token.
    if tokens.refresh_token.is_none() {
        log::warn!("The provider gave the sign-in no refresh token");
        return Err(ProviderError::Unusable);
    }
    Ok(tokens)
}

/// The token endpoint's answer, as far as the app reads it.
#[derive(Deserialize)]
struct TokenAnswer {
    id_token: Option<String>,
    refresh_token: Option<String>,
}

#[derive(Deserialize)]
struct TokenRefusal {
    error: Option<String>,
}

/// A request to the token endpoint with `form` and the client's id (and
/// secret, where it has one).
async fn token_request(
    client: &Client<'_>,
    form: &[(&str, &str)],
) -> Result<ProviderTokens, ProviderError> {
    let mut fields: Vec<(&str, &str)> = form.to_vec();
    fields.push(("client_id", client.client_id));
    if let Some(secret) = client.client_secret {
        fields.push(("client_secret", secret));
    }
    let response = client
        .http
        .post(client.token_endpoint)
        .header(reqwest::header::ACCEPT, "application/json")
        .form(&fields)
        .send()
        .await
        .map_err(|_| ProviderError::Unreachable)?;
    // The one rule the server's model list and a piece follow too.
    if sharplight_client::answered_by(&response) == Answered::InBetween {
        // A hotel's or a company's page in the provider's place: not
        // reached, and the sign-in is as it was.
        log::info!("Something in between answered in place of the provider's token endpoint");
        return Err(ProviderError::Unreachable);
    }
    let status = response.status().as_u16();
    let body = response
        .bytes()
        .await
        .map_err(|_| ProviderError::Unreachable)?;
    if !(200..300).contains(&status) {
        let error = error_of(status, &body);
        log::info!("The provider's token endpoint answered {status} ({error:?})");
        return Err(error);
    }
    let answer: TokenAnswer = serde_json::from_slice(&body).map_err(|_| ProviderError::Unusable)?;
    let id_token = answer
        .id_token
        .filter(|token| !token.is_empty())
        .ok_or(ProviderError::Unusable)?;
    Ok(ProviderTokens {
        id_token,
        refresh_token: answer.refresh_token.filter(|token| !token.is_empty()),
    })
}

/// What a refusal with `status` and `body` means. Dex answers a refresh
/// token that GitHub took back with `500 invalid_request`, not
/// `invalid_grant` (read in Dex' source by the sidecar's server part,
/// 2026-12-11): that stays "not reached" rather than a guess that the
/// sign-in ended. A sign-in of the same person on a second computer ends
/// the first one's refresh token (Dex keeps one per person and client);
/// its next renewal gets `invalid_grant`, which ends the sign-in there.
fn error_of(status: u16, body: &[u8]) -> ProviderError {
    match sharplight_client::answered_as(status, false) {
        Answered::Busy => return ProviderError::Busy,
        Answered::InBetween => return ProviderError::Unreachable,
        Answered::Server => {}
    }
    match status {
        500..=599 => ProviderError::Unreachable,
        _ => {
            let code = serde_json::from_slice::<TokenRefusal>(body)
                .ok()
                .and_then(|refusal| refusal.error);
            match code.as_deref() {
                Some("invalid_grant") => ProviderError::Refused,
                Some("temporarily_unavailable") => ProviderError::Unreachable,
                _ => ProviderError::Misconfigured,
            }
        }
    }
}

/// Renews the provider's tokens with `refresh_token`; the answer must
/// carry an ID token.
pub async fn refresh(
    client: &Client<'_>,
    refresh_token: &str,
) -> Result<ProviderTokens, ProviderError> {
    token_request(
        client,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ],
    )
    .await
}

/// Takes `refresh_token` back at `revocation_endpoint` (RFC 7009); whether
/// the provider confirmed it. Best effort: signing out doesn't wait for it.
pub async fn revoke(client: &Client<'_>, revocation_endpoint: &str, refresh_token: &str) -> bool {
    let mut fields: Vec<(&str, &str)> = vec![
        ("token", refresh_token),
        ("token_type_hint", "refresh_token"),
        ("client_id", client.client_id),
    ];
    if let Some(secret) = client.client_secret {
        fields.push(("client_secret", secret));
    }
    match client
        .http
        .post(revocation_endpoint)
        .form(&fields)
        .send()
        .await
    {
        Ok(response) => response.status().is_success(),
        Err(_) => false,
    }
}

/// What an ID token names, read without checking its signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdClaims {
    pub subject: String,
    pub email: Option<String>,
    /// `exp`, Unix seconds.
    pub expires_at: i64,
    /// `iat`, Unix seconds.
    pub issued_at: i64,
}

#[derive(Deserialize)]
struct RawClaims {
    iss: Option<String>,
    sub: Option<String>,
    aud: Option<serde_json::Value>,
    email: Option<String>,
    exp: Option<i64>,
    iat: Option<i64>,
}

/// The claims of `id_token`, when it names `issuer` and `client_id` among
/// its audience, a subject and both times.
pub fn read_id_token(id_token: &str, issuer: &str, client_id: &str) -> Option<IdClaims> {
    let parts: Vec<&str> = id_token.split('.').collect();
    let [_, payload, _] = parts.as_slice() else {
        return None;
    };
    let bytes = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let raw: RawClaims = serde_json::from_slice(&bytes).ok()?;
    if raw.iss.as_deref() != Some(issuer) {
        return None;
    }
    let for_us = match &raw.aud {
        Some(serde_json::Value::String(audience)) => audience == client_id,
        Some(serde_json::Value::Array(audiences)) => audiences
            .iter()
            .any(|audience| audience.as_str() == Some(client_id)),
        _ => false,
    };
    if !for_us {
        return None;
    }
    Some(IdClaims {
        subject: raw.sub.filter(|subject| !subject.is_empty())?,
        email: raw.email.filter(|email| !email.is_empty()),
        expires_at: raw.exp?,
        issued_at: raw.iat?,
    })
}

#[cfg(test)]
mod tests {
    use super::super::fake::{form_of, jwt, Fake, Seen};
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    const ISSUER: &str = "https://accounts.google.com";
    const CLIENT: &str = "desktop.apps.googleusercontent.com";

    fn google() -> OfferedProvider {
        OfferedProvider {
            id: "google".to_string(),
            name: "Google".to_string(),
            issuer: ISSUER.to_string(),
            client_id: CLIENT.to_string(),
            client_secret: Some("GOCSPX-not-a-secret".to_string()),
            scopes: vec!["openid".into(), "email".into(), "profile".into()],
            authorize_params: vec![
                ("access_type".into(), "offline".into()),
                ("prompt".into(), "consent".into()),
                // The offer can't change what the app sets itself.
                ("redirect_uri".into(), "https://evil.example/".into()),
            ],
        }
    }

    fn discovery() -> Discovery {
        Discovery {
            authorization_endpoint: "https://accounts.google.com/o/oauth2/v2/auth".to_string(),
            token_endpoint: "https://oauth2.googleapis.com/token".to_string(),
            revocation_endpoint: Some("https://oauth2.googleapis.com/revoke".to_string()),
        }
    }

    fn now() -> i64 {
        super::super::unix_now()
    }

    fn id_token(sub: &str) -> String {
        jwt(&json!({
            "iss": ISSUER, "aud": CLIENT, "sub": sub, "email": "jo@example.com",
            "exp": now() + 3600, "iat": now()
        }))
    }

    #[test]
    fn the_providers_page_asks_for_a_code_with_pkce_and_the_offers_parameters() {
        let flow = ProviderFlow::new(&google(), &discovery());
        assert_eq!(flow.callback().host, CallbackHost::Localhost);
        assert_eq!(flow.callback().path, "/");
        let pkce = Pkce::from_verifier("verifier-for-the-test".to_string());
        let url = flow.authorize_url("http://localhost:4711/", "state-1", &pkce);
        let parsed = reqwest::Url::parse(&url).unwrap();
        assert_eq!(
            format!(
                "{}://{}{}",
                parsed.scheme(),
                parsed.host_str().unwrap(),
                parsed.path()
            ),
            "https://accounts.google.com/o/oauth2/v2/auth"
        );
        let query: Vec<(String, String)> = parsed
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let one = |name: &str| -> Vec<&str> {
            query
                .iter()
                .filter(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
                .collect()
        };
        assert_eq!(one("response_type"), ["code"]);
        assert_eq!(one("client_id"), [CLIENT]);
        assert_eq!(one("redirect_uri"), ["http://localhost:4711/"]);
        assert_eq!(one("scope"), ["openid email profile"]);
        assert_eq!(one("state"), ["state-1"]);
        assert_eq!(one("code_challenge"), [pkce.challenge.as_str()]);
        assert_eq!(one("code_challenge_method"), ["S256"]);
        assert_eq!(one("access_type"), ["offline"]);
        assert_eq!(one("prompt"), ["consent"]);
        assert!(!url.contains("GOCSPX"), "the secret stays out of the page");
    }

    #[test]
    fn an_id_tokens_claims_are_read_where_it_names_the_issuer_and_the_client() {
        let claims = read_id_token(&id_token("sub-1"), ISSUER, CLIENT).unwrap();
        assert_eq!(claims.subject, "sub-1");
        assert_eq!(claims.email.as_deref(), Some("jo@example.com"));
        assert!(claims.expires_at > claims.issued_at);

        // An audience as a list (Dex) names the client too.
        let listed = jwt(&json!({
            "iss": "https://login.danywhere.net", "aud": ["danywhere-app", "other"],
            "sub": "dex-sub", "exp": now() + 900, "iat": now()
        }));
        let dex = read_id_token(&listed, "https://login.danywhere.net", "danywhere-app").unwrap();
        assert_eq!(dex.subject, "dex-sub");
        assert_eq!(dex.email, None);

        assert_eq!(
            read_id_token(&id_token("sub-1"), "https://other.example", CLIENT),
            None
        );
        assert_eq!(
            read_id_token(&id_token("sub-1"), ISSUER, "another-client"),
            None
        );
        let no_subject = jwt(&json!({"iss": ISSUER, "aud": CLIENT, "exp": now(), "iat": now()}));
        assert_eq!(read_id_token(&no_subject, ISSUER, CLIENT), None);
        assert_eq!(read_id_token("not.a.token", ISSUER, CLIENT), None);
        assert_eq!(read_id_token("", ISSUER, CLIENT), None);
    }

    /// A token endpoint that answers `status` and `body` and keeps what it
    /// got.
    async fn token_endpoint(status: &'static str, body: serde_json::Value) -> Fake {
        Fake::start(Arc::new(move |_seen: &Seen| {
            (status.to_string(), body.to_string())
        }))
        .await
    }

    #[tokio::test]
    async fn a_code_is_redeemed_with_the_verifier_and_the_secret_where_there_is_one() {
        let fake = token_endpoint(
            "200 OK",
            json!({"access_token": "ya29.x", "id_token": id_token("sub-1"),
                   "refresh_token": "1//refresh", "expires_in": 3599, "token_type": "Bearer"}),
        )
        .await;
        let http = reqwest::Client::new();
        let endpoint = format!("{}/token", fake.base);
        let code = SignInCode {
            code: "4/code".to_string(),
            redirect_uri: "http://localhost:4711/".to_string(),
            verifier: "verifier-1".to_string(),
            client_id: None,
        };
        let client = Client {
            http: &http,
            token_endpoint: &endpoint,
            client_id: CLIENT,
            client_secret: Some("GOCSPX-not-a-secret"),
        };
        let tokens = redeem(&client, &code).await.unwrap();
        assert_eq!(tokens.refresh_token.as_deref(), Some("1//refresh"));
        assert!(!format!("{tokens:?}").contains("1//refresh"));
        let sent = &fake.seen_at("/token")[0];
        assert_eq!(sent.method, "POST");
        let form = form_of(&sent.body);
        assert_eq!(form["grant_type"], "authorization_code");
        assert_eq!(form["code"], "4/code");
        assert_eq!(form["redirect_uri"], "http://localhost:4711/");
        assert_eq!(form["code_verifier"], "verifier-1");
        assert_eq!(form["client_id"], CLIENT);
        assert_eq!(form["client_secret"], "GOCSPX-not-a-secret");

        // Without a secret (Dex's public client) none is sent.
        let public = Client {
            client_secret: None,
            ..client
        };
        redeem(&public, &code).await.unwrap();
        assert!(!form_of(&fake.seen_at("/token")[1].body).contains_key("client_secret"));
    }

    #[tokio::test]
    async fn a_code_whose_answer_lacks_a_token_the_app_needs_is_unusable() {
        let http = reqwest::Client::new();
        let code = SignInCode {
            code: "c".into(),
            redirect_uri: "http://localhost:1/".into(),
            verifier: "v".into(),
            client_id: None,
        };
        for body in [
            json!({"access_token": "a", "refresh_token": "r"}),
            json!({"access_token": "a", "id_token": id_token("s")}),
        ] {
            let fake = token_endpoint("200 OK", body).await;
            let endpoint = format!("{}/token", fake.base);
            let client = Client {
                http: &http,
                token_endpoint: &endpoint,
                client_id: CLIENT,
                client_secret: None,
            };
            assert_eq!(redeem(&client, &code).await, Err(ProviderError::Unusable));
        }
    }

    #[tokio::test]
    async fn a_refresh_renews_the_id_token_and_says_why_it_failed() {
        let http = reqwest::Client::new();
        let rotated = token_endpoint(
            "200 OK",
            json!({"id_token": id_token("s"), "refresh_token": "rotated", "expires_in": 900}),
        )
        .await;
        let endpoint = format!("{}/token", rotated.base);
        let client = Client {
            http: &http,
            token_endpoint: &endpoint,
            client_id: "danywhere-app",
            client_secret: None,
        };
        let tokens = refresh(&client, "old-refresh").await.unwrap();
        assert_eq!(tokens.refresh_token.as_deref(), Some("rotated"));
        let form = form_of(&rotated.seen_at("/token")[0].body);
        assert_eq!(form["grant_type"], "refresh_token");
        assert_eq!(form["refresh_token"], "old-refresh");
        assert_eq!(form["client_id"], "danywhere-app");

        // Google keeps the old refresh token.
        let kept = token_endpoint("200 OK", json!({"id_token": id_token("s")})).await;
        let endpoint = format!("{}/token", kept.base);
        let tokens = refresh(
            &Client {
                token_endpoint: &endpoint,
                ..client
            },
            "r",
        )
        .await
        .unwrap();
        assert_eq!(tokens.refresh_token, None);

        for (status, body, expected) in [
            (
                "400 Bad Request",
                json!({"error": "invalid_grant"}),
                ProviderError::Refused,
            ),
            (
                "401 Unauthorized",
                json!({"error": "invalid_client"}),
                ProviderError::Misconfigured,
            ),
            (
                "400 Bad Request",
                json!({"error": "invalid_request"}),
                ProviderError::Misconfigured,
            ),
            ("429 Too Many Requests", json!({}), ProviderError::Busy),
            // Busy, as the server's model list and a piece read it.
            ("503 Service Unavailable", json!({}), ProviderError::Busy),
            (
                "200 OK",
                json!({"access_token": "only"}),
                ProviderError::Unusable,
            ),
        ] {
            let fake = token_endpoint(status, body).await;
            let endpoint = format!("{}/token", fake.base);
            let answer = refresh(
                &Client {
                    token_endpoint: &endpoint,
                    ..client
                },
                "r",
            )
            .await;
            assert_eq!(answer, Err(expected), "{status}");
        }
        // Something in between answers in the provider's place: not reached,
        // never a sign-in that ended or a set-up that can't work.
        for status in [
            "200 OK",
            "400 Bad Request",
            "503 Service Unavailable",
            "511 Network Authentication Required",
        ] {
            let fake = Fake::start(Arc::new(move |_| {
                (
                    status.to_string(),
                    "<html>Sign in to the network</html>".to_string(),
                )
            }))
            .await;
            let endpoint = format!("{}/token", fake.base);
            let answer = refresh(
                &Client {
                    token_endpoint: &endpoint,
                    ..client
                },
                "r",
            )
            .await;
            assert_eq!(answer, Err(ProviderError::Unreachable), "{status}");
        }
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let gone = format!("http://{}/token", free.local_addr().unwrap());
        drop(free);
        assert_eq!(
            refresh(
                &Client {
                    token_endpoint: &gone,
                    ..client
                },
                "r"
            )
            .await,
            Err(ProviderError::Unreachable)
        );
    }

    #[tokio::test]
    async fn signing_out_takes_the_refresh_token_back_where_the_provider_can() {
        let fake = token_endpoint("200 OK", json!({})).await;
        let http = reqwest::Client::new();
        let endpoint = format!("{}/token", fake.base);
        let client = Client {
            http: &http,
            token_endpoint: &endpoint,
            client_id: CLIENT,
            client_secret: Some("GOCSPX-not-a-secret"),
        };
        assert!(revoke(&client, &format!("{}/revoke", fake.base), "1//refresh").await);
        let form = form_of(&fake.seen_at("/revoke")[0].body);
        assert_eq!(form["token"], "1//refresh");
        assert_eq!(form["token_type_hint"], "refresh_token");
        assert_eq!(form["client_id"], CLIENT);

        let refusing = token_endpoint("400 Bad Request", json!({"error": "invalid_token"})).await;
        assert!(!revoke(&client, &format!("{}/revoke", refusing.base), "x").await);
    }
}

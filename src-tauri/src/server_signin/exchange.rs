//! The server's side of a sign-in from the app: the provider's ID token
//! exchanged for the server's own token (RFC 8693; Sharplight #2210,
//! `docs/identity.md` "On-behalf-of tokens"). The front of the server adds
//! its application key on the way (sidecar `tools/front-server/`); the app
//! sends none. The answer is a token of a quarter of an hour (`slt_…`),
//! without a refresh token: the app exchanges again before it runs out.
//!
//! Sharplight's refusals say nothing about the person beyond "no": an
//! unknown person, one without a role and one that is locked get the same
//! `invalid_grant`. For the app it means "not unlocked yet".

use serde::Deserialize;
use std::time::Duration;

use danywhere_transcription::sharplight_client::{self, Answered, BearerFault};

/// How long an exchange may take.
pub const EXCHANGE_LIMIT: Duration = Duration::from_secs(10);

/// How long a token lasts when the answer doesn't say: Sharplight's
/// default (`identity:onBehalfOfTokenLifetime`, 15 min).
pub const DEFAULT_LIFETIME: i64 = 15 * 60;

/// The grant and the token type of the exchange (RFC 8693).
pub const GRANT_TYPE: &str = "urn:ietf:params:oauth:grant-type:token-exchange";
pub const ID_TOKEN_TYPE: &str = "urn:ietf:params:oauth:token-type:id_token";

/// The server's token. Its `Debug` hides it.
#[derive(Clone, PartialEq, Eq)]
pub struct Exchanged {
    pub token: String,
    /// When it runs out, Unix seconds.
    pub expires_at: i64,
}

impl std::fmt::Debug for Exchanged {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Exchanged")
            .field("token", &"<hidden>")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

#[derive(Deserialize)]
struct Answer {
    access_token: Option<String>,
    expires_in: Option<i64>,
}

#[derive(Deserialize)]
struct Refusal {
    error: Option<String>,
}

/// Exchanges `id_token` at `url` at the time `now` (Unix seconds).
pub async fn exchange(
    http: &reqwest::Client,
    url: &str,
    id_token: &str,
    now: i64,
) -> Result<Exchanged, BearerFault> {
    let response = http
        .post(url)
        .header(reqwest::header::ACCEPT, "application/json")
        .form(&[
            ("grant_type", GRANT_TYPE),
            ("subject_token", id_token),
            ("subject_token_type", ID_TOKEN_TYPE),
        ])
        .timeout(EXCHANGE_LIMIT)
        .send()
        .await
        .map_err(|_| BearerFault::Unreachable)?;
    // The one rule the model list and a piece follow too.
    match sharplight_client::answered_by(&response) {
        Answered::InBetween => {
            // A hotel's or a company's page in the server's place: the
            // server isn't reached, and the sign-in is as it was.
            log::info!("Something in between answered in place of the server's exchange");
            return Err(BearerFault::Unreachable);
        }
        Answered::Busy => {
            log::info!("The server's exchange is busy");
            return Err(BearerFault::Busy);
        }
        Answered::Server => {}
    }
    let status = response.status().as_u16();
    let body = response
        .bytes()
        .await
        .map_err(|_| BearerFault::Unreachable)?;
    if !(200..300).contains(&status) {
        let fault = fault_of(status, &body);
        log::info!("The server's exchange answered {status} ({fault:?})");
        return Err(fault);
    }
    let answer: Answer = serde_json::from_slice(&body).map_err(|_| BearerFault::Misconfigured)?;
    let token = answer
        .access_token
        .filter(|token| !token.is_empty())
        .ok_or(BearerFault::Misconfigured)?;
    let lifetime = answer
        .expires_in
        .filter(|seconds| *seconds > 0)
        .unwrap_or(DEFAULT_LIFETIME);
    Ok(Exchanged {
        token,
        expires_at: now + lifetime,
    })
}

/// What a refusal with `status` and `body` means for the app.
pub fn fault_of(status: u16, body: &[u8]) -> BearerFault {
    match sharplight_client::answered_as(status, false) {
        Answered::Busy => return BearerFault::Busy,
        Answered::InBetween => return BearerFault::Unreachable,
        Answered::Server => {}
    }
    match status {
        500..=599 => BearerFault::Unreachable,
        _ => {
            let code = serde_json::from_slice::<Refusal>(body)
                .ok()
                .and_then(|refusal| refusal.error);
            match code.as_deref() {
                Some("invalid_grant") => BearerFault::NotUnlocked,
                Some("temporarily_unavailable") => BearerFault::Unreachable,
                _ => BearerFault::Misconfigured,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::{form_of, Fake};
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    async fn server(status: &'static str, body: serde_json::Value) -> Fake {
        Fake::start(Arc::new(move |_| (status.to_string(), body.to_string()))).await
    }

    #[tokio::test]
    async fn the_id_token_is_exchanged_without_a_key_for_a_token_of_the_server() {
        let fake = server(
            "200 OK",
            json!({"access_token": "slt_abc", "issued_token_type":
                   "urn:ietf:params:oauth:token-type:access_token",
                   "token_type": "Bearer", "expires_in": 900, "scope": "inference"}),
        )
        .await;
        let http = reqwest::Client::new();
        let url = format!("{}/auth/v1/token", fake.base);
        let got = exchange(&http, &url, "eyJ.id.token", 1_000).await.unwrap();
        assert_eq!(got.token, "slt_abc");
        assert_eq!(got.expires_at, 1_900);
        assert!(!format!("{got:?}").contains("slt_abc"));

        let sent = &fake.seen_at("/auth/v1/token")[0];
        assert_eq!(sent.method, "POST");
        assert!(sent
            .headers
            .get("content-type")
            .is_some_and(|value| value.starts_with("application/x-www-form-urlencoded")));
        assert_eq!(
            sent.headers.get("authorization"),
            None,
            "the front adds the key"
        );
        let form = form_of(&sent.body);
        assert_eq!(form["grant_type"], GRANT_TYPE);
        assert_eq!(form["subject_token"], "eyJ.id.token");
        assert_eq!(form["subject_token_type"], ID_TOKEN_TYPE);
        assert_eq!(form.len(), 3);
    }

    #[tokio::test]
    async fn each_refusal_says_what_it_means_for_the_app() {
        let http = reqwest::Client::new();
        for (status, body, expected) in [
            (
                "400 Bad Request",
                json!({"error": "invalid_grant", "error_description": "x"}),
                BearerFault::NotUnlocked,
            ),
            (
                "401 Unauthorized",
                json!({"error": "invalid_client"}),
                BearerFault::Misconfigured,
            ),
            (
                "400 Bad Request",
                json!({"error": "unauthorized_client"}),
                BearerFault::Misconfigured,
            ),
            (
                "400 Bad Request",
                json!({"error": "invalid_scope"}),
                BearerFault::Misconfigured,
            ),
            (
                "429 Too Many Requests",
                json!({"error": "invalid_client"}),
                BearerFault::Busy,
            ),
            // Busy, as the model list and a piece read it.
            (
                "503 Service Unavailable",
                json!({"error": "temporarily_unavailable"}),
                BearerFault::Busy,
            ),
            ("503 Service Unavailable", json!({}), BearerFault::Busy),
            ("502 Bad Gateway", json!({}), BearerFault::Unreachable),
            ("404 Not Found", json!({}), BearerFault::Misconfigured),
            (
                "200 OK",
                json!({"token_type": "Bearer"}),
                BearerFault::Misconfigured,
            ),
        ] {
            let fake = server(status, body).await;
            let url = format!("{}/auth/v1/token", fake.base);
            assert_eq!(
                exchange(&http, &url, "id", 0).await,
                Err(expected),
                "{status}"
            );
        }
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let gone = format!("http://{}/auth/v1/token", free.local_addr().unwrap());
        drop(free);
        assert_eq!(
            exchange(&http, &gone, "id", 0).await,
            Err(BearerFault::Unreachable)
        );
    }

    /// Something in between that answers in the server's place (a hotel's
    /// or a company's sign-in or block page) is a server not reached, never
    /// a refusal that reads as a sign-in the server doesn't take.
    #[tokio::test]
    async fn a_page_of_something_in_between_is_a_server_not_reached() {
        let http = reqwest::Client::new();
        for status in [
            "200 OK",
            "403 Forbidden",
            "400 Bad Request",
            "429 Too Many Requests",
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
            let url = format!("{}/auth/v1/token", fake.base);
            assert_eq!(
                exchange(&http, &url, "id", 0).await,
                Err(BearerFault::Unreachable),
                "{status}"
            );
        }
    }

    #[test]
    fn a_refusal_is_read_by_its_error_code() {
        assert_eq!(
            fault_of(400, br#"{"error":"invalid_grant"}"#),
            BearerFault::NotUnlocked
        );
        assert_eq!(fault_of(400, b"not json"), BearerFault::Misconfigured);
    }

    #[tokio::test]
    async fn a_token_without_a_lifetime_lasts_the_servers_default() {
        let fake = server("200 OK", json!({"access_token": "slt_x"})).await;
        let http = reqwest::Client::new();
        let url = format!("{}/auth/v1/token", fake.base);
        let got = exchange(&http, &url, "id", 100).await.unwrap();
        assert_eq!(got.expires_at, 100 + DEFAULT_LIFETIME);
    }
}

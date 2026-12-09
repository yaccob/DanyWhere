//! OpenRouter beside a chat completion: what it says about a key
//! (`GET /api/v1/key`), and what that makes of a 429.
//!
//! The free models' daily limit: a 429 of a request on the free way whose
//! answer doesn't name that limit (OpenRouter's "Rate limit exceeded", a
//! busy free model) asks the key info once, within [`DAILY_LIMIT_TIMEOUT`];
//! no free request left today makes it `free-daily-limit`
//! ([`refine_failure`]; `free_requests_remaining == 0` is the safe sign).
//! The app asks so for its own requests, and the program `danywhere-server`
//! for a job it hands on, each with the way the key's sign-in was for
//! (`danywhere_core::openrouter_way`).
//!
//! Every request takes OpenRouter's site as a parameter, so tests point it
//! at a local server; whoever asks for real takes it from the provider's
//! address in the factory list ([`site_of`]), never from a job.
//!
//! Nothing here writes what OpenRouter answered to the log: a failed
//! request comes back as its error, and what a log line may say of it is
//! the caller's to decide.

use std::time::Duration;

use danywhere_core::openrouter_way::OpenRouterWay;
use danywhere_core::post_process_failure::{self, FailureReason, STATUS_ERROR_PREFIX};
use danywhere_core::settings::PostProcessProvider;
use serde_json::Value;

/// OpenRouter itself.
pub const SITE: &str = "https://openrouter.ai";

/// The time limit of the key info after a 429; the dictation's failure
/// waits for it.
pub const DAILY_LIMIT_TIMEOUT: Duration = Duration::from_secs(3);

/// OpenRouter's site for a provider's `base_url`
/// ("https://openrouter.ai/api/v1" gives "https://openrouter.ai");
/// [`SITE`] for any other.
pub fn site_of(base_url: &str) -> String {
    match base_url
        .trim()
        .trim_end_matches('/')
        .strip_suffix("/api/v1")
    {
        Some(site) if !site.is_empty() => site.to_string(),
        _ => SITE.to_string(),
    }
}

/// The JSON of a successful answer, or the error in the client's format
/// (`STATUS_ERROR_PREFIX`, the status, the answer's text), which
/// `post_process_failure::classify_llm_error` reads.
pub async fn json_answer(response: reqwest::Response) -> Result<Value, String> {
    let status = response.status();
    if !status.is_success() {
        let body = response
            .text()
            .await
            .unwrap_or_else(|_| "Failed to read error response".to_string());
        return Err(format!("{STATUS_ERROR_PREFIX}{status}: {body}"));
    }
    response
        .json::<Value>()
        .await
        .map_err(|error| transport_error("Failed to read OpenRouter's answer", &error))
}

/// A failed request in the format of `client::report_reqwest_error`
/// ("… (kind: connect, url: …)"), which `classify_llm_error` reads; the URL
/// without its query, and never a body.
pub fn transport_error(context: &str, error: &reqwest::Error) -> String {
    let mut kinds = Vec::new();
    if error.is_builder() {
        kinds.push("builder");
    }
    if error.is_connect() {
        kinds.push("connect");
    }
    if error.is_request() {
        kinds.push("request");
    }
    if error.is_redirect() {
        kinds.push("redirect");
    }
    if error.is_timeout() {
        kinds.push("timeout");
    }
    if error.is_body() {
        kinds.push("body");
    }
    if error.is_decode() {
        kinds.push("decode");
    }
    if kinds.is_empty() {
        kinds.push("unknown");
    }
    let url = error
        .url()
        .map(|url| {
            let mut url = url.clone();
            url.set_query(None);
            url.set_fragment(None);
            format!(", url: {url}")
        })
        .unwrap_or_default();
    let message = format!("{context} (kind: {}{url})", kinds.join(", "));
    log::error!("{message}");
    message
}

/// What `GET /api/v1/key` says about a key.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct KeyInfo {
    /// `is_free_tier`: the account never bought credits.
    pub free_tier: bool,
    /// `limit`: the key's credit limit in US dollars, `None` without one.
    pub limit_usd: Option<f64>,
    /// `usage`: what the key has used, in US dollars.
    pub usage_usd: f64,
    /// `label`. OpenRouter fills it with a shortened form of the key
    /// ("sk-or-v1-abc...xyz"), not with the `key_label` of the sign-in.
    pub label: Option<String>,
    /// `limit_remaining`: what is left of the limit, `None` without one.
    #[serde(default)]
    pub limit_remaining_usd: Option<f64>,
    /// `free_model_daily_requests.remaining`: free requests left today (UTC).
    #[serde(default)]
    pub free_requests_remaining: Option<u32>,
}

/// Reads what OpenRouter says about `key` (`GET {base}/api/v1/key`).
pub async fn key_info(client: &reqwest::Client, base: &str, key: &str) -> Result<KeyInfo, String> {
    let response = client
        .get(format!("{}/api/v1/key", base.trim_end_matches('/')))
        .bearer_auth(key)
        .send()
        .await
        .map_err(|error| transport_error("Failed to read the OpenRouter key", &error))?;
    let answer = json_answer(response).await?;
    let data = answer
        .get("data")
        .filter(|data| data.is_object())
        .ok_or_else(|| "OpenRouter's key info had no data".to_string())?;
    let free_tier = data
        .get("is_free_tier")
        .and_then(Value::as_bool)
        .ok_or_else(|| "OpenRouter's key info had no is_free_tier".to_string())?;
    Ok(KeyInfo {
        free_tier,
        limit_usd: data.get("limit").and_then(Value::as_f64),
        usage_usd: data.get("usage").and_then(Value::as_f64).unwrap_or(0.0),
        label: data
            .get("label")
            .and_then(Value::as_str)
            .map(str::to_string),
        limit_remaining_usd: data.get("limit_remaining").and_then(Value::as_f64),
        free_requests_remaining: data
            .get("free_model_daily_requests")
            .and_then(|requests| requests.get("remaining"))
            .and_then(Value::as_u64)
            .and_then(|remaining| u32::try_from(remaining).ok()),
    })
}

/// The client of the key info after a 429: no redirects (the request
/// carries the key) and `timeout` for connecting and for the request.
fn key_info_client(timeout: Duration) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(timeout)
        .timeout(timeout)
        .build()
        .map_err(|error| {
            format!("Failed to build the HTTP client for OpenRouter's key info: {error}")
        })
}

/// The reason of a failed request, once the key info was asked where it may
/// tell more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refined {
    /// The reason: the free models' daily limit where the key info said
    /// that no free request is left today, otherwise as it was.
    pub reason: FailureReason,
    /// Why the key info could not be read, where it was asked. It may hold
    /// what OpenRouter answered, and never the key.
    pub unread: Option<String>,
}

impl Refined {
    /// `reason` as it was: nobody was asked.
    fn unasked(reason: FailureReason) -> Self {
        Self {
            reason,
            unread: None,
        }
    }
}

/// Whether the failed request `error` with `reason`, sent on `way` with
/// `api_key`, may have met the free models' daily limit, so that the key
/// info is worth asking: only on the free way (never with credit, and never
/// for a key entered by hand or another provider, which have no way to the
/// free models), only with a key, and only for a 429 whose answer doesn't
/// name its limit (`post_process_failure::may_be_free_daily_limit`).
pub fn may_be_daily_limit(
    way: Option<&OpenRouterWay>,
    api_key: &str,
    error: &str,
    reason: &FailureReason,
) -> bool {
    way.is_some_and(OpenRouterWay::uses_free_models)
        && !api_key.trim().is_empty()
        && post_process_failure::may_be_free_daily_limit(error, reason)
}

/// The reason of the failed request `error` (so far `reason`), sent on
/// `way` with `api_key`: after asking the key info at `site` within
/// `timeout` when it may be the free models' daily limit
/// ([`may_be_daily_limit`]).
pub async fn refine_failure_at(
    way: Option<&OpenRouterWay>,
    api_key: &str,
    error: &str,
    reason: FailureReason,
    site: &str,
    timeout: Duration,
) -> Refined {
    if !may_be_daily_limit(way, api_key, error, &reason) {
        return Refined::unasked(reason);
    }
    let client = match key_info_client(timeout) {
        Ok(client) => client,
        Err(error) => {
            return Refined {
                reason,
                unread: Some(error),
            }
        }
    };
    match key_info(&client, site, api_key.trim()).await {
        Ok(info) => Refined::unasked(post_process_failure::with_free_requests_left(
            reason,
            info.free_requests_remaining,
        )),
        Err(error) => Refined {
            reason,
            unread: Some(error),
        },
    }
}

/// [`refine_failure_at`] at `provider`'s site within
/// [`DAILY_LIMIT_TIMEOUT`].
pub async fn refine_failure(
    way: Option<&OpenRouterWay>,
    provider: &PostProcessProvider,
    api_key: &str,
    error: &str,
    reason: FailureReason,
) -> Refined {
    refine_failure_at(
        way,
        api_key,
        error,
        reason,
        &site_of(&provider.base_url),
        DAILY_LIMIT_TIMEOUT,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http_stub::{HttpStub, Reply};
    use danywhere_core::post_process_failure::classify_llm_error;
    use serde_json::json;

    const KEY: &str = "sk-or-v1-key-of-the-daily-limit-test";
    const WAIT: Duration = Duration::from_secs(3);

    /// OpenRouter's own rate limit ("Errors and Debugging"), which doesn't
    /// say which limit.
    const RATE_429: &str = r#"API request failed with status 429 Too Many Requests: {"error":{"code":429,"message":"Rate limit exceeded","metadata":{"error_type":"rate_limit_exceeded"}}}"#;
    /// A busy free model (2026-11-26).
    const BUSY_429: &str = r#"API request failed with status 429 Too Many Requests: {"error":{"message":"Provider returned error","code":429,"metadata":{"raw":"google/gemma-4-31b-it:free is temporarily rate-limited upstream.","provider_name":"Google AI Studio","limit_source":"upstream_provider_shared_pool"}}}"#;
    const NO_CREDIT_429: &str = r#"API request failed with status 429 Too Many Requests: {"error":{"message":"insufficient_quota","code":429}}"#;
    const SERVER_500: &str = "API request failed with status 500 Internal Server Error: boom";

    fn free() -> OpenRouterWay {
        OpenRouterWay::Free {
            models: vec!["nvidia/nemotron-3.5-super-vl:free".to_string()],
        }
    }

    /// `GET /api/v1/key`'s answer, as on 2026-11-26.
    fn key_body(free_tier: bool, remaining: u32) -> String {
        json!({"data": {
            "label": "sk-or-v1-abc...xyz", "limit": 10, "limit_remaining": 10, "usage": 0,
            "is_free_tier": free_tier,
            "free_model_daily_requests": {"used": 50 - remaining.min(50), "limit": 50, "remaining": remaining}
        }})
        .to_string()
    }

    /// The reason of `error` on `way` with `key`, after the key info at
    /// `stub` where it is asked.
    async fn refined(
        way: Option<&OpenRouterWay>,
        key: &str,
        error: &str,
        stub: &HttpStub,
    ) -> Refined {
        let reason = classify_llm_error(error, true);
        refine_failure_at(way, key, error, reason, &stub.url(), WAIT).await
    }

    #[test]
    fn the_site_is_the_providers_base_without_the_api_path() {
        assert_eq!(
            site_of("https://openrouter.ai/api/v1"),
            "https://openrouter.ai"
        );
        assert_eq!(
            site_of("https://openrouter.ai/api/v1/"),
            "https://openrouter.ai"
        );
        assert_eq!(
            site_of("http://127.0.0.1:4711/api/v1"),
            "http://127.0.0.1:4711"
        );
        assert_eq!(site_of("https://example.com/v1"), SITE);
        assert_eq!(site_of("/api/v1"), SITE);
    }

    #[tokio::test]
    async fn the_daily_limit_is_named_when_no_free_request_is_left() {
        let stub = HttpStub::start();
        for error in [RATE_429, BUSY_429] {
            stub.exchange().reply(Reply::status(200, key_body(true, 0)));
            assert_eq!(
                refined(Some(&free()), KEY, error, &stub).await,
                Refined {
                    reason: FailureReason::FreeDailyLimit,
                    unread: None
                },
                "{error}"
            );
        }
        // The key info was asked with the key of the request, and nothing
        // else.
        let asked = stub.exchange().asked();
        assert_eq!(asked.len(), 2, "{asked:?}");
        for request in &asked {
            assert_eq!(request.method, "GET");
            assert_eq!(request.path, "/api/v1/key");
            assert_eq!(
                request.header("authorization"),
                Some(format!("Bearer {KEY}").as_str())
            );
            assert_eq!(request.body, "");
        }
    }

    // Signed in for the free models on an account with credit: still the
    // free models' limit.
    #[tokio::test]
    async fn the_free_way_on_an_account_with_credit_still_names_the_daily_limit() {
        let stub = HttpStub::start();
        stub.exchange()
            .reply(Reply::status(200, key_body(false, 0)));
        assert_eq!(
            refined(Some(&free()), KEY, RATE_429, &stub).await.reason,
            FailureReason::FreeDailyLimit
        );
    }

    #[tokio::test]
    async fn with_free_requests_left_a_429_keeps_its_reason() {
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::status(200, key_body(true, 7)));
        stub.exchange().reply(Reply::status(200, key_body(true, 7)));
        assert_eq!(
            refined(Some(&free()), KEY, RATE_429, &stub).await,
            Refined {
                reason: FailureReason::RateLimited,
                unread: None
            }
        );
        assert_eq!(
            refined(Some(&free()), KEY, BUSY_429, &stub).await.reason,
            FailureReason::FreeBusy
        );
        assert_eq!(stub.exchange().asked().len(), 2);
    }

    #[tokio::test]
    async fn only_a_429_on_the_free_way_asks_for_the_key_info() {
        let stub = HttpStub::start();
        // With credit, with a key entered by hand, and for a provider that
        // has no such way.
        for way in [
            Some(OpenRouterWay::Credit),
            Some(OpenRouterWay::ByHand),
            None,
        ] {
            assert_eq!(
                refined(way.as_ref(), KEY, RATE_429, &stub).await,
                Refined {
                    reason: FailureReason::RateLimited,
                    unread: None
                },
                "{way:?}"
            );
        }
        // On the free way: another status, an answer that names its limit,
        // and no key.
        assert_eq!(
            refined(Some(&free()), KEY, SERVER_500, &stub).await.reason,
            FailureReason::Status(500)
        );
        assert_eq!(
            refined(Some(&free()), KEY, NO_CREDIT_429, &stub)
                .await
                .reason,
            FailureReason::NoCredit
        );
        assert_eq!(
            refined(Some(&free()), "  ", RATE_429, &stub).await.reason,
            FailureReason::RateLimited
        );
        let asked = stub.exchange().asked();
        assert!(asked.is_empty(), "{asked:?}");
    }

    #[tokio::test]
    async fn a_failed_key_info_keeps_the_reason_and_says_why_without_the_key() {
        let stub = HttpStub::start();
        stub.exchange()
            .reply(Reply::status(500, r#"{"error":"Wegwarte"}"#));
        let refined_500 = refined(Some(&free()), KEY, BUSY_429, &stub).await;
        assert_eq!(refined_500.reason, FailureReason::FreeBusy);
        let unread = refined_500.unread.expect("it says why");
        assert!(unread.starts_with(STATUS_ERROR_PREFIX), "{unread}");
        assert!(!unread.contains(KEY), "{unread}");
        // An answer that is no key info.
        stub.exchange()
            .reply(Reply::status(200, r#"{"nothing":1}"#));
        let no_data = refined(Some(&free()), KEY, RATE_429, &stub).await;
        assert_eq!(no_data.reason, FailureReason::RateLimited);
        assert!(no_data.unread.is_some());
        assert_eq!(stub.exchange().asked().len(), 2);
    }

    #[tokio::test]
    async fn the_key_info_gives_up_at_its_own_short_time_limit() {
        let stub = HttpStub::start();
        stub.exchange()
            .reply(Reply::status(200, key_body(true, 0)).after(Duration::from_secs(120)));
        let reason = classify_llm_error(RATE_429, true);
        let began = std::time::Instant::now();
        let refined = refine_failure_at(
            Some(&free()),
            KEY,
            RATE_429,
            reason,
            &stub.url(),
            Duration::from_millis(300),
        )
        .await;
        assert!(
            began.elapsed() < Duration::from_secs(10),
            "{:?}",
            began.elapsed()
        );
        assert_eq!(refined.reason, FailureReason::RateLimited);
        let unread = refined.unread.expect("it says why");
        assert!(unread.contains("timeout"), "{unread}");
        assert!(!unread.contains(KEY), "{unread}");
    }

    #[tokio::test]
    async fn a_providers_own_site_is_where_its_key_info_is_asked() {
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::status(200, key_body(true, 0)));
        let provider =
            crate::client::testing::provider("openrouter", &format!("{}/api/v1", stub.url()));
        let reason = classify_llm_error(RATE_429, true);
        assert_eq!(
            refine_failure(Some(&free()), &provider, KEY, RATE_429, reason)
                .await
                .reason,
            FailureReason::FreeDailyLimit
        );
        assert_eq!(stub.exchange().asked()[0].path, "/api/v1/key");
    }
}

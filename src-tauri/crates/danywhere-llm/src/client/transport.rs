//! The connection to a provider: the clients every request shares, the
//! headers a provider gets, and what a failed request says in the log and in
//! its error, without a key, a token or a transcription in it.

use danywhere_core::settings::{PostProcessApiFormat, PostProcessProvider};
use log::error;
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE, REFERER, USER_AGENT};
use std::error::Error as StdError;
use std::sync::OnceLock;
use std::time::Duration;

/// DanyWhere: the app's site, as its requests name it (`Referer`).
pub const DANYWHERE_SITE: &str = "https://github.com/yaccob/DanyWhere";
/// DanyWhere: the `User-Agent` of every request to a provider or a sign-in.
pub const DANYWHERE_USER_AGENT: &str = "DanyWhere/1.0 (+https://github.com/yaccob/DanyWhere)";

/// Build headers for API requests based on provider type
pub fn build_headers(provider: &PostProcessProvider, api_key: &str) -> Result<HeaderMap, String> {
    let mut headers = HeaderMap::new();

    // Common headers
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(REFERER, HeaderValue::from_static(DANYWHERE_SITE));
    headers.insert(USER_AGENT, HeaderValue::from_static(DANYWHERE_USER_AGENT));
    headers.insert("X-Title", HeaderValue::from_static("DanyWhere"));

    // Provider-specific auth headers
    if !api_key.is_empty() {
        if provider.api_format == PostProcessApiFormat::Anthropic {
            headers.insert(
                "x-api-key",
                HeaderValue::from_str(api_key)
                    .map_err(|e| format!("Invalid API key header value: {}", e))?,
            );
            headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
        } else {
            headers.insert(
                AUTHORIZATION,
                HeaderValue::from_str(&format!("Bearer {}", api_key))
                    .map_err(|e| format!("Invalid authorization header value: {}", e))?,
            );
        }
    }

    Ok(headers)
}

/// HTTP client with provider-specific headers. The headers are set per
/// request, so every instance can share one connection pool and consecutive
/// requests reuse an open connection instead of a new TCP + TLS handshake.
pub(super) struct ProviderClient {
    client: reqwest::Client,
    headers: HeaderMap,
}

impl ProviderClient {
    pub(super) fn post(&self, url: &str) -> reqwest::RequestBuilder {
        self.client.post(url).headers(self.headers.clone())
    }

    pub(super) fn get(&self, url: &str) -> reqwest::RequestBuilder {
        self.client.get(url).headers(self.headers.clone())
    }
}

/// Process-wide clients, one per way a request takes (`http_route`): a
/// request to this computer (the local model's helper, a server on
/// `localhost`) never goes through a proxy, any other takes the system's
/// way. A short idle timeout and TCP keepalive keep the pools from handing
/// out connections that died during sleep or a network change.
pub fn shared_client(url: &str) -> Result<&'static reqwest::Client, String> {
    use crate::http_route::Route;
    static SYSTEM: OnceLock<reqwest::Client> = OnceLock::new();
    static DIRECT: OnceLock<reqwest::Client> = OnceLock::new();
    let shared = match crate::http_route::route_for(url) {
        Route::Direct => &DIRECT,
        Route::System => &SYSTEM,
    };
    if let Some(client) = shared.get() {
        return Ok(client);
    }
    let client = crate::http_route::builder_for(url)
        .pool_idle_timeout(Duration::from_secs(30))
        .tcp_keepalive(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| report_reqwest_error("Failed to build HTTP client", &e))?;
    Ok(shared.get_or_init(|| client))
}

tokio::task_local! {
    /// The connections the requests run inside [`over_connections`] take.
    static CONNECTIONS: reqwest::Client;
}

/// Runs `requests` over `connections` instead of the clients every other
/// request shares ([`shared_client`]).
///
/// A server that the app also asks for other things, as its link to a
/// Sharplight server does every few seconds, keeps a connection open with
/// it; a post-processing sent over the same connections finds that one open
/// and saves a new TCP + TLS handshake, which costs 0.1 to 0.2 s after a
/// pause of more than the shared clients' idle time. The requests take the
/// connections' own way past a proxy or through it.
///
/// The mark is the future's, as in [`without_providers_words_in_the_log`]:
/// requests of others that run meanwhile keep the shared clients.
pub async fn over_connections<F: std::future::Future>(
    connections: reqwest::Client,
    requests: F,
) -> F::Output {
    CONNECTIONS.scope(connections, requests).await
}

/// Create an HTTP client with provider-specific headers: over the
/// connections [`over_connections`] gives the request, else over the shared
/// ones for its way ([`shared_client`]).
pub(super) fn create_client(
    provider: &PostProcessProvider,
    api_key: &str,
) -> Result<ProviderClient, String> {
    let client = match CONNECTIONS.try_with(reqwest::Client::clone) {
        Ok(given) => given,
        Err(_) => shared_client(&provider.base_url)?.clone(),
    };
    Ok(ProviderClient {
        client,
        headers: build_headers(provider, api_key)?,
    })
}

/// Format a bounded error source chain.
///
/// `reqwest::Error`'s Display implementation intentionally gives only a short
/// summary. Nested causes contain the useful transport details, such as a
/// certificate validation failure, an HTTP/2 error, or a connection reset.
/// Callers must skip source types whose Display text can quote payload data.
fn error_source_chain(error: &(dyn StdError + 'static)) -> Vec<String> {
    let mut causes = Vec::new();
    let mut source = error.source();

    // Defensive cap in case a third-party error exposes a cyclic source chain.
    for _ in 0..16 {
        let Some(cause) = source else {
            break;
        };
        causes.push(cause.to_string());
        source = cause.source();
    }

    causes
}

fn reqwest_error_kinds(error: &reqwest::Error) -> String {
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
    if error.is_status() {
        kinds.push("status");
    }
    if error.is_body() {
        kinds.push("body");
    }
    if error.is_decode() {
        kinds.push("decode");
    }
    if error.is_upgrade() {
        kinds.push("upgrade");
    }

    if kinds.is_empty() {
        "unknown".to_string()
    } else {
        kinds.join(", ")
    }
}

pub(super) fn sanitized_url(url: &reqwest::Url) -> String {
    let mut url = url.clone();

    // Custom endpoints should not contain credentials or query-string tokens,
    // but omit them from diagnostics in case one does.
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_query(None);
    url.set_fragment(None);

    url.to_string()
}

/// `url` as a log may show it: without a user name, a password, a query or
/// a fragment. An address that can't be read is not repeated.
pub fn sanitized_url_for_log(url: &str) -> String {
    reqwest::Url::parse(url)
        .map(|url| sanitized_url(&url))
        // Do not echo an invalid URL: the parse failure might have been caused
        // by sensitive data entered in the custom endpoint field.
        .unwrap_or_else(|_| "<invalid URL>".to_string())
}

/// What a failed request says, in the log (as an error) and as the text it
/// hands back: `context`, the kinds of the failure ("(kind: connect, …)",
/// which `post_process_failure::classify_llm_error` reads), the address as
/// [`sanitized_url_for_log`] gives it, and the causes, unless they could quote
/// an answer.
pub fn report_reqwest_error(context: &str, error: &reqwest::Error) -> String {
    let kinds = reqwest_error_kinds(error);
    let url = error
        .url()
        .map(sanitized_url)
        .map(|url| format!(", url: {url}"))
        .unwrap_or_default();

    // serde_json's error text can quote values from a malformed response. That
    // response may contain transcription content, so retain the useful decode
    // classification but never put its nested source in logs or UI errors.
    let causes = if error.is_decode() {
        Vec::new()
    } else {
        error_source_chain(error)
    };
    let cause_details = if !causes.is_empty() {
        format!(": caused by: {}", causes.join(" -> "))
    } else if error.url().is_none() {
        // Reqwest's short Display text is safe when it cannot append a raw URL.
        format!(": {error}")
    } else {
        // The sanitized URL is already included above. Avoid formatting the
        // original error because its Display implementation includes the raw URL.
        String::new()
    };

    let details = format!("{context} (kind: {kinds}{url}){cause_details}");
    error!("{details}");
    details
}

/// What a log line holds in the place of a provider's words, where they are
/// kept out of the log ([`without_providers_words_in_the_log`]).
pub const WORDS_KEPT_OUT: &str = "[what it answered is kept out of this log]";

tokio::task_local! {
    /// Set for as long as requests run whose provider's words stay out of
    /// the log ([`without_providers_words_in_the_log`]).
    static WORDS_STAY_OUT: ();
}

/// Runs `requests` with every provider's own words kept out of the log.
///
/// An answer that refuses a request may repeat the request: its prompt, its
/// text. The app logs such an answer on purpose, shortened and without what
/// names an account, for whoever looks for the reason on their own
/// computer. The program `danywhere-server` keeps nothing of what a
/// dictation said, in no file and in no log, so it sends its requests
/// through here; the same lines then say what happened without the
/// provider's words.
///
/// The mark is the future's, not the thread's or the process's: requests of
/// others that run meanwhile are not touched by it, and it is gone when
/// these have ended, however they end.
pub async fn without_providers_words_in_the_log<F: std::future::Future>(requests: F) -> F::Output {
    WORDS_STAY_OUT.scope((), requests).await
}

/// `words`, a provider's answer to a request it refused, as a log line may
/// hold them: as they are, or [`WORDS_KEPT_OUT`] in their place inside
/// [`without_providers_words_in_the_log`].
pub(super) fn providers_words_for_the_log(words: &str) -> &str {
    if WORDS_STAY_OUT.try_with(|_| ()).is_ok() {
        WORDS_KEPT_OUT
    } else {
        words
    }
}

#[cfg(test)]
mod tests {
    use super::super::body::ChatCompletionResponse;
    use super::super::testing::{anthropic_format_provider, provider, serve_one_response};
    use super::*;
    use std::fmt;

    #[tokio::test]
    async fn a_provider_s_words_stay_out_of_the_log_only_where_that_is_asked() {
        let words = "the prompt was: Zitronenfalter";
        // The app's requests: its log lines hold them, as before.
        assert_eq!(providers_words_for_the_log(words), words);
        let inside = without_providers_words_in_the_log(async {
            // Also behind an await, as the client's own lines are.
            tokio::task::yield_now().await;
            providers_words_for_the_log(words).to_string()
        })
        .await;
        assert_eq!(inside, WORDS_KEPT_OUT);
        assert!(!inside.contains("Zitronenfalter"));
        // What the requests gave comes back as it is, and after them the
        // words are the app's to log again.
        assert_eq!(without_providers_words_in_the_log(async { 7 }).await, 7);
        assert_eq!(providers_words_for_the_log(words), words);
    }

    /// DanyWhere (user, 2026-12-12, 284 a): a request inside
    /// `over_connections` goes over the connections it was given, one
    /// outside it over the shared ones, as before.
    #[tokio::test]
    async fn requests_inside_over_connections_take_those_connections() {
        use crate::http_stub::{HttpStub, Reply};
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::completion("inside"));
        stub.exchange().reply(Reply::completion("outside"));
        let mut marked = HeaderMap::new();
        marked.insert("x-connections", HeaderValue::from_static("the link's"));
        let link = reqwest::Client::builder()
            .default_headers(marked)
            .build()
            .unwrap();
        let provider = provider("sharplight", &stub.base_url());
        let reasoning = super::super::ReasoningRequest::default();
        let ask = || {
            super::super::send_chat_completion(
                &provider,
                String::new(),
                "gemma-4-12b",
                "Hallo".to_string(),
                &reasoning,
            )
        };

        over_connections(link, ask()).await.unwrap();
        ask().await.unwrap();

        let asked = stub.exchange().asked();
        assert_eq!(asked.len(), 2, "{asked:?}");
        assert_eq!(asked[0].header("x-connections"), Some("the link's"));
        assert_eq!(asked[1].header("x-connections"), None);
    }

    #[derive(Debug)]
    struct TestError {
        message: &'static str,
        source: Option<Box<TestError>>,
    }

    impl fmt::Display for TestError {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str(self.message)
        }
    }

    impl StdError for TestError {
        fn source(&self) -> Option<&(dyn StdError + 'static)> {
            self.source
                .as_deref()
                .map(|source| source as &(dyn StdError + 'static))
        }
    }

    #[test]
    fn error_source_chain_includes_all_nested_causes() {
        let error = TestError {
            message: "request failed",
            source: Some(Box::new(TestError {
                message: "TLS handshake failed",
                source: Some(Box::new(TestError {
                    message: "unknown certificate authority",
                    source: None,
                })),
            })),
        };

        assert_eq!(
            error_source_chain(&error),
            vec!["TLS handshake failed", "unknown certificate authority"]
        );
    }

    #[test]
    fn log_url_sanitization_removes_credentials_and_tokens() {
        let url = "https://user:password@example.com/v1/models?api_key=secret#private";
        assert_eq!(sanitized_url_for_log(url), "https://example.com/v1/models");
    }

    #[test]
    fn invalid_log_urls_are_not_echoed() {
        assert_eq!(
            sanitized_url_for_log("not a URL containing secret"),
            "<invalid URL>"
        );
    }

    #[tokio::test]
    async fn decode_error_does_not_echo_response_values() {
        let base_url =
            serve_one_response("200 OK", r#"{"choices":"PRIVATE TRANSCRIPTION CONTENT"}"#).await;
        let error = reqwest::get(base_url)
            .await
            .unwrap()
            .json::<ChatCompletionResponse>()
            .await
            .unwrap_err();

        let details = report_reqwest_error("Failed to parse API response", &error);
        assert!(details.contains("kind: decode"));
        assert!(!details.contains("PRIVATE TRANSCRIPTION CONTENT"));
    }

    #[tokio::test]
    async fn raw_error_url_is_not_reintroduced_without_a_source() {
        let base_url = serve_one_response("400 Bad Request", "bad request").await;
        let error = reqwest::get(format!(
            "{base_url}/private?api_key=SECRET_QUERY_TOKEN#private"
        ))
        .await
        .unwrap()
        .error_for_status()
        .unwrap_err();

        let details = report_reqwest_error("Request failed", &error);
        assert!(details.contains(&format!("url: {base_url}/private")));
        assert!(!details.contains("SECRET_QUERY_TOKEN"));
        assert!(!details.contains("#private"));
    }

    #[test]
    fn anthropic_format_uses_api_key_headers() {
        let headers = build_headers(
            &anthropic_format_provider("https://example.com/anthropic/v1"),
            "key",
        )
        .unwrap();
        assert_eq!(headers["x-api-key"], "key");
        assert_eq!(headers["anthropic-version"], "2023-06-01");
        assert!(headers.get(AUTHORIZATION).is_none());

        let headers =
            build_headers(&provider("custom", "http://localhost:11434/v1"), "key").unwrap();
        assert_eq!(headers[AUTHORIZATION], "Bearer key");
        assert!(headers.get("x-api-key").is_none());
    }

    /// DanyWhere (review of 2026-11-27, N18): the requests name DanyWhere's
    /// own repository, not Handy's.
    #[test]
    fn the_requests_name_danywheres_repository() {
        let headers = build_headers(&provider("openrouter", "http://127.0.0.1:9"), "").unwrap();
        assert_eq!(
            headers.get(REFERER).and_then(|value| value.to_str().ok()),
            Some("https://github.com/yaccob/DanyWhere")
        );
        assert_eq!(
            headers
                .get(USER_AGENT)
                .and_then(|value| value.to_str().ok()),
            Some("DanyWhere/1.0 (+https://github.com/yaccob/DanyWhere)")
        );
        assert_eq!(headers.get("X-Title").unwrap(), "DanyWhere");
    }
}

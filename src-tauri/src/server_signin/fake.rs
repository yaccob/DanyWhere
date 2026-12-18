//! A fake HTTP server for the tests of the server sign-in: it plays the
//! server's offer, the identity provider (discovery, token, revocation) and
//! the server's exchange, answers each request with what the test's handler
//! says and keeps every request.

use danywhere_core::llm_test_server::{http_server_answering, Reply, Request};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// A request the fake got.
#[derive(Debug, Clone)]
pub struct Seen {
    pub method: String,
    /// The path with its query.
    pub path: String,
    /// The headers, by their names in lower case.
    pub headers: HashMap<String, String>,
    pub body: String,
}

/// The fields of a form body.
pub fn form_of(body: &str) -> HashMap<String, String> {
    reqwest::Url::parse(&format!("http://form.invalid/?{body}"))
        .map(|url| {
            url.query_pairs()
                .map(|(key, value)| (key.into_owned(), value.into_owned()))
                .collect()
        })
        .unwrap_or_default()
}

/// What the fake answers: status line ("200 OK") and JSON body.
pub type Handler = Arc<dyn Fn(&Seen) -> (String, String) + Send + Sync>;

/// The fake, listening on a port of its own for as long as the test runs
/// (`llm_test_server::http_server_answering`: only a request below its own
/// path, which its `base` ends in, each connection on a thread of its own).
/// The paths it keeps are those below its own.
#[derive(Clone)]
pub struct Fake {
    pub base: String,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Fake {
    /// Starts a fake that answers with `handler`.
    pub async fn start(handler: Handler) -> Fake {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = seen.clone();
        let base = http_server_answering(move |request| {
            let request = seen_of(request);
            kept.lock().unwrap().push(request.clone());
            let (status, body) = handler(&request);
            // A page, as something in between sends it.
            let kind = if body.starts_with('<') {
                "text/html; charset=utf-8"
            } else {
                "application/json"
            };
            Some(Reply::whole(status, kind, &body))
        });
        Fake { base, seen }
    }

    /// Every request so far.
    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    /// The requests to `path` (without the query).
    pub fn seen_at(&self, path: &str) -> Vec<Seen> {
        self.seen()
            .into_iter()
            .filter(|seen| seen.path.split('?').next() == Some(path))
            .collect()
    }
}

fn seen_of(request: &Request) -> Seen {
    let line = request.line();
    let headers: HashMap<String, String> = request
        .head
        .lines()
        .skip(1)
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    Seen {
        method: line.split(' ').next().unwrap_or_default().to_string(),
        path: request.target.clone(),
        headers,
        body: request.body.clone(),
    }
}

/// A JWT with `claims`, unsigned for the tests (the app never checks the
/// signature; the server does).
pub fn jwt(claims: &serde_json::Value) -> String {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine as _;
    let header = serde_json::json!({"alg": "RS256", "typ": "JWT", "kid": "test"});
    format!(
        "{}.{}.c2lnbmF0dXJl",
        URL_SAFE_NO_PAD.encode(header.to_string()),
        URL_SAFE_NO_PAD.encode(claims.to_string())
    )
}

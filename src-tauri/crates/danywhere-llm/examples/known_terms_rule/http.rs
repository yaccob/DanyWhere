//! The two local HTTP servers of the measurement, on 127.0.0.1: the
//! counter, which the app's client asks in the provider's place and which
//! hands every request on to the provider and adds up the tokens its
//! answers report, and, for the dry run, a fake provider that answers
//! without a network.
//!
//! Neither writes a header, a key or a body anywhere: the key reaches the
//! counter in the request's headers, as the app's client sends it, and
//! goes on to the provider in the same headers.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::cases::{Case, Kind};

/// One request as a server here gets it.
pub struct Request {
    pub path: String,
    /// Names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// What a server here answers.
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Starts a server on 127.0.0.1 that answers each request with `handle`;
/// returns its base address (`http://127.0.0.1:<port>`).
pub async fn serve<H, F>(handle: H) -> std::io::Result<String>
where
    H: Fn(Request) -> F + Send + Sync + 'static,
    F: std::future::Future<Output = Response> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = format!("http://{}", listener.local_addr()?);
    let handle = Arc::new(handle);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let handle = handle.clone();
            tokio::spawn(async move {
                if let Some(request) = read_request(stream).await {
                    let (request, mut stream) = request;
                    let response = handle(request).await;
                    let _ = write_response(&mut stream, response).await;
                }
            });
        }
    });
    Ok(address)
}

async fn read_request(mut stream: TcpStream) -> Option<(Request, TcpStream)> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(at) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let path = lines.next()?.split(' ').nth(1)?.to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    let length: usize = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.parse().ok())
        .unwrap_or(0);
    let mut body = buffer[head_end + 4..].to_vec();
    while body.len() < length {
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 {
            return None;
        }
        body.extend_from_slice(&chunk[..read]);
    }
    Some((
        Request {
            path,
            headers,
            body,
        },
        stream,
    ))
}

async fn write_response(stream: &mut TcpStream, response: Response) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        response.status,
        response.body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(&response.body).await?;
    stream.shutdown().await
}

/// What the counter added up.
#[derive(Default)]
pub struct Tokens {
    pub requests: AtomicU64,
    pub input: AtomicU64,
    pub output: AtomicU64,
}

impl Tokens {
    pub fn read(&self) -> (u64, u64, u64) {
        (
            self.requests.load(Ordering::SeqCst),
            self.input.load(Ordering::SeqCst),
            self.output.load(Ordering::SeqCst),
        )
    }

    /// Adds the `usage` of an answer: OpenAI's names, or Anthropic's with
    /// the cache's input.
    pub fn add(&self, answer: &[u8]) {
        self.requests.fetch_add(1, Ordering::SeqCst);
        let Ok(answer) = serde_json::from_slice::<Value>(answer) else {
            return;
        };
        let usage = &answer["usage"];
        let number = |name: &str| usage[name].as_u64().unwrap_or(0);
        let input = number("prompt_tokens")
            + number("input_tokens")
            + number("cache_read_input_tokens")
            + number("cache_creation_input_tokens");
        let output = number("completion_tokens") + number("output_tokens");
        self.input.fetch_add(input, Ordering::SeqCst);
        self.output.fetch_add(output, Ordering::SeqCst);
    }
}

/// Headers the counter doesn't hand on: the connection's own.
const OWN_HEADERS: [&str; 5] = [
    "host",
    "content-length",
    "connection",
    "accept-encoding",
    "transfer-encoding",
];

/// Starts the counter in front of `upstream` (the provider's base address);
/// returns its base address, which the app's client is given as the
/// provider's.
pub async fn counter(upstream: String, tokens: Arc<Tokens>) -> std::io::Result<String> {
    let client = reqwest::Client::new();
    let upstream = upstream.trim_end_matches('/').to_string();
    serve(move |request: Request| {
        let client = client.clone();
        let url = format!("{upstream}{}", request.path);
        let tokens = tokens.clone();
        async move {
            let mut forward = client.post(url).body(request.body);
            for (name, value) in &request.headers {
                if !OWN_HEADERS.contains(&name.as_str()) {
                    forward = forward.header(name, value);
                }
            }
            match forward.send().await {
                Ok(answer) => {
                    let status = answer.status().as_u16();
                    let body = answer.bytes().await.map(|b| b.to_vec()).unwrap_or_default();
                    tokens.add(&body);
                    Response { status, body }
                }
                // The client sees a gateway's error, as from a proxy.
                Err(_) => Response {
                    status: 502,
                    body: b"{\"error\":\"the counter could not reach the provider\"}".to_vec(),
                },
            }
        }
    })
    .await
}

/// What the fake provider was sent: the keys in the headers, and the text
/// of each request's messages.
#[derive(Default)]
pub struct Seen {
    pub keys: std::sync::Mutex<Vec<String>>,
    pub texts: std::sync::Mutex<Vec<String>>,
}

/// How the fake provider answers a case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fake {
    /// With the text as dictated.
    Echo,
    /// As the reported model did: every watched word becomes its term, a
    /// right one too.
    Swap,
}

/// What the fake answers to the text of `case`.
fn fake_text(fake: Fake, case: &Case) -> String {
    match (fake, case.kind, &case.watch) {
        (Fake::Echo, _, _) => case.text.clone(),
        (Fake::Swap, Kind::Keep | Kind::Mend, Some(watch)) => {
            case.text.replacen(&watch.heard, &watch.term, 1)
        }
        (Fake::Swap, _, _) => case.text.clone(),
    }
}

/// The text of every message of an OpenAI or Anthropic request, joined.
fn messages_text(request: &Value) -> String {
    let mut text = request["system"].as_str().unwrap_or_default().to_string();
    for message in request["messages"].as_array().into_iter().flatten() {
        match &message["content"] {
            Value::String(content) => text.push_str(content),
            Value::Array(blocks) => blocks
                .iter()
                .filter_map(|block| block["text"].as_str())
                .for_each(|block| text.push_str(block)),
            _ => {}
        }
    }
    text
}

/// Starts a fake provider that answers every case of `cases` as `fake`
/// says, in OpenAI's format at `/chat/completions` and Anthropic's at
/// `/messages`, with a `usage` of a token per four bytes; `seen` gets what
/// it was sent, for the tests.
pub async fn fake_provider(
    cases: Vec<Case>,
    fake: Fake,
    seen: Arc<Seen>,
) -> std::io::Result<String> {
    let cases = Arc::new(cases);
    serve(move |request: Request| {
        let cases = cases.clone();
        let seen = seen.clone();
        async move {
            for (name, value) in &request.headers {
                if name == "authorization" || name == "x-api-key" {
                    seen.keys.lock().unwrap().push(value.clone());
                }
            }
            let Ok(asked) = serde_json::from_slice::<Value>(&request.body) else {
                return Response {
                    status: 400,
                    body: b"{}".to_vec(),
                };
            };
            let text = messages_text(&asked);
            seen.texts.lock().unwrap().push(text.clone());
            // The longest text of a case that the request holds: one text
            // may begin another.
            let Some(case) = cases
                .iter()
                .filter(|case| text.contains(&case.text))
                .max_by_key(|case| case.text.len())
            else {
                return Response {
                    status: 400,
                    body: b"{\"error\":\"no case\"}".to_vec(),
                };
            };
            let answer = fake_text(fake, case);
            let content = if asked.get("response_format").is_some() {
                json!({ "parts": [answer] }).to_string()
            } else {
                answer
            };
            let input = (text.len() / 4) as u64;
            let output = (content.len() / 4) as u64;
            let body = if request.path.ends_with("/messages") {
                json!({
                    "content": [{ "type": "text", "text": content }],
                    "stop_reason": "end_turn",
                    "usage": { "input_tokens": input, "output_tokens": output }
                })
            } else {
                json!({
                    "choices": [{
                        "message": { "role": "assistant", "content": content },
                        "finish_reason": "stop"
                    }],
                    "usage": { "prompt_tokens": input, "completion_tokens": output }
                })
            };
            Response {
                status: 200,
                body: body.to_string().into_bytes(),
            }
        }
    })
    .await
}

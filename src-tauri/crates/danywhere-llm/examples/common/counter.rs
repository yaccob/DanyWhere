//! The local HTTP server of a measurement against a model, on 127.0.0.1,
//! shared by the examples that measure (`known_terms_rule`,
//! `spoken_instruction_rule`): a server that answers each request with a
//! handler, and the counter, which the app's client asks in the provider's
//! place and which hands every request on to the provider and adds up the
//! tokens its answers report.
//!
//! Neither writes a header, a key or a body anywhere: the key reaches the
//! counter in the request's headers, as the app's client sends it, and
//! goes on to the provider in the same headers.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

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

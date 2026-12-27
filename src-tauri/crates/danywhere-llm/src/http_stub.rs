//! A local HTTP server for tests: it answers what a test scripted and keeps
//! what it was asked. It stands for whatever speaks OpenAI's API over HTTP:
//! a provider, or the helper `danywhere-llm-host`.
//!
//! It runs on threads of its own and needs no runtime, so the blocking
//! callers of the program `danywhere-server` can be tested against it as
//! well as asynchronous ones. For this crate's tests and, with the feature
//! `test-support`, for those of other crates.

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// How often a stub looks whether it was stopped.
const POLL: Duration = Duration::from_millis(2);

/// How long a stub waits for the rest of a request.
const READ_LIMIT: Duration = Duration::from_secs(5);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a stub answers to one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub body: String,
    /// How long the stub takes over the answer.
    pub after: Duration,
    /// More headers of the answer, such as `retry-after`.
    pub headers: Vec<(String, String)>,
    /// The connection is closed after half of the body, which its
    /// `Content-Length` still announces whole.
    pub broken_off: bool,
}

impl Reply {
    /// An answer with `status` and `body`.
    pub fn status(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            body: body.into(),
            after: Duration::ZERO,
            headers: Vec::new(),
            broken_off: false,
        }
    }

    /// A chat completion in OpenAI's format with `content`.
    pub fn completion(content: &str) -> Self {
        let body = serde_json::json!({
            "choices": [{
                "message": { "role": "assistant", "content": content },
                "finish_reason": "stop",
            }],
        });
        Self::status(200, body.to_string())
    }

    /// A chat completion whose content is `text` after the schema a
    /// post-processing asks for (`llm_request::answer_schema`): the list
    /// `parts` with `text` as its one entry.
    pub fn transcription(text: &str) -> Self {
        let field = danywhere_core::llm_request::PARTS_FIELD;
        Self::completion(&serde_json::json!({ field: [text] }).to_string())
    }

    /// A chat completion whose content is `text` after the schema of a
    /// prompt with `${output}` (`prompt_frame::transcription_output_schema`).
    pub fn transcription_field(text: &str) -> Self {
        let field = danywhere_core::prompt_frame::TRANSCRIPTION_FIELD;
        Self::completion(&serde_json::json!({ field: text }).to_string())
    }

    /// An answer in Anthropic's Messages format with `text`.
    pub fn message(text: &str) -> Self {
        let body = serde_json::json!({
            "content": [{ "type": "text", "text": text }],
            "stop_reason": "end_turn",
        });
        Self::status(200, body.to_string())
    }

    /// This answer with the header `name` set to `value`.
    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// This answer, broken off after half of its body.
    pub fn broken_off(mut self) -> Self {
        self.broken_off = true;
        self
    }

    /// This answer, `after` so long.
    pub fn after(mut self, after: Duration) -> Self {
        self.after = after;
        self
    }
}

/// A request a stub was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub method: String,
    pub path: String,
    /// The headers, their names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Asked {
    /// The value of the header `name` (in lower case).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.as_str())
    }

    /// The body as JSON; `Null` when it is none.
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap_or(serde_json::Value::Null)
    }

    /// The content of the body's message with `role` (OpenAI's format).
    pub fn message(&self, role: &str) -> Option<String> {
        self.json()["messages"]
            .as_array()?
            .iter()
            .find(|message| message["role"] == role)
            .and_then(|message| message["content"].as_str())
            .map(str::to_string)
    }
}

/// How a stub answers by what it was asked ([`Exchange::answer_by`]).
type Rule = Arc<dyn Fn(&Asked) -> Reply + Send + Sync>;

#[derive(Default)]
struct Shared {
    /// A health path answers 503 this many times more, then 200.
    health_refusals: Mutex<usize>,
    /// The key the helper's readiness question must carry.
    ready_key: Mutex<Option<String>>,
    health_paths: Mutex<Vec<String>>,
    replies: Mutex<VecDeque<Reply>>,
    /// Answers a request that no reply is scripted for.
    rule: Mutex<Option<Rule>>,
    asked: Mutex<Vec<Asked>>,
    /// The requests whose asker went away before their answer.
    abandoned: AtomicUsize,
    /// The connections taken, whatever came over them.
    connections: AtomicUsize,
    /// The bytes that came over the connections a silent stub took
    /// ([`HttpStub::silent`]), which it reads and never answers.
    heard: AtomicUsize,
}

/// What stubs answer and what they were asked. Several stubs may share one:
/// a helper that is started again answers from the same script.
#[derive(Clone, Default)]
pub struct Exchange(Arc<Shared>);

impl Exchange {
    /// Scripts the answer to the next request that has none yet. A request
    /// without one gets a 500 that says so.
    pub fn reply(&self, reply: Reply) {
        lock(&self.0.replies).push_back(reply);
    }

    /// Has `rule` answer every request no reply is scripted for: a provider
    /// whose answer depends on what the request says, such as its answer
    /// limit.
    pub fn answer_by(&self, rule: impl Fn(&Asked) -> Reply + Send + Sync + 'static) {
        *lock(&self.0.rule) = Some(Arc::new(rule));
    }

    /// The requests asked so far, without those for a health path.
    pub fn asked(&self) -> Vec<Asked> {
        lock(&self.0.asked).clone()
    }

    /// Has a health path (`GET /health/…`) answer 503 `times` more, as a
    /// helper that still loads its model does.
    pub fn refuse_health(&self, times: usize) {
        *lock(&self.0.health_refusals) = times;
    }

    /// Has the helper's readiness question (`helper::READY_PATH`) answer
    /// 401 unless it carries `key` as a bearer token, as the helper does.
    pub fn require_key(&self, key: &str) {
        *lock(&self.0.ready_key) = Some(key.to_string());
    }

    /// The health paths and readiness questions asked so far, in their
    /// order.
    pub fn health_paths(&self) -> Vec<String> {
        lock(&self.0.health_paths).clone()
    }

    /// How many requests were let go by whoever asked them, while the stub
    /// took its time over the answer ([`Reply::after`]): the connection was
    /// closed before the answer was due.
    pub fn abandoned(&self) -> usize {
        self.0.abandoned.load(Ordering::SeqCst)
    }

    /// How many connections the stubs took, a request read over them or
    /// not.
    pub fn connections(&self) -> usize {
        self.0.connections.load(Ordering::SeqCst)
    }

    /// How many bytes came over the connections of a silent stub: once any
    /// came, whoever connected has its connection standing and sends over
    /// it (a request, or TLS's first message).
    pub fn heard(&self) -> usize {
        self.0.heard.load(Ordering::SeqCst)
    }
}

/// The stub: it listens on `127.0.0.1` until it is dropped.
pub struct HttpStub {
    address: SocketAddr,
    exchange: Exchange,
    stopped: Arc<AtomicBool>,
    accepting: Option<thread::JoinHandle<()>>,
}

/// What a stub does with a connection it took.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Manner {
    /// Reads a request and answers it.
    Answers,
    /// Reads nothing and says nothing, until the stub goes.
    Silent,
}

impl HttpStub {
    /// A stub on a free port, with an exchange of its own.
    pub fn start() -> Self {
        Self::on(0, Exchange::default()).expect("a free port on this computer")
    }

    /// A stub on `port` (0: a free one) that answers from `exchange`.
    pub fn on(port: u16, exchange: Exchange) -> io::Result<Self> {
        Self::serving(port, exchange, Manner::Answers)
    }

    /// A stub on a free port that takes every connection and says nothing
    /// over it, neither an answer nor TLS's part of a handshake, until it is
    /// dropped: a provider that takes the connection and never answers.
    /// [`Exchange::connections`] counts them, [`Exchange::heard`] what came
    /// over them.
    pub fn silent() -> Self {
        Self::serving(0, Exchange::default(), Manner::Silent).expect("a free port on this computer")
    }

    fn serving(port: u16, exchange: Exchange, manner: Manner) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        let address = listener.local_addr()?;
        listener.set_nonblocking(true)?;
        let stopped = Arc::new(AtomicBool::new(false));
        let accepting = {
            let (exchange, stopped) = (exchange.clone(), Arc::clone(&stopped));
            thread::Builder::new()
                .name("http-stub".to_string())
                .spawn(move || accept(&listener, &exchange, &stopped, manner))?
        };
        Ok(Self {
            address,
            exchange,
            stopped,
            accepting: Some(accepting),
        })
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }

    /// `http://127.0.0.1:<port>`.
    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    /// `https://127.0.0.1:<port>/v1`, as a provider's base URL whose
    /// connection begins with TLS's handshake (for [`HttpStub::silent`]).
    pub fn https_base_url(&self) -> String {
        format!("https://{}/v1", self.address)
    }

    /// `http://127.0.0.1:<port>/v1`, as a provider's base URL.
    pub fn base_url(&self) -> String {
        format!("{}/v1", self.url())
    }

    pub fn exchange(&self) -> &Exchange {
        &self.exchange
    }
}

impl Drop for HttpStub {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        // Its port is free again once the thread has let go of the listener.
        if let Some(accepting) = self.accepting.take() {
            let _ = accepting.join();
        }
    }
}

/// Takes connections until the stub is stopped, each on a thread of its
/// own: an answer that takes its time holds up no other.
fn accept(listener: &TcpListener, exchange: &Exchange, stopped: &Arc<AtomicBool>, manner: Manner) {
    while !stopped.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                exchange.0.connections.fetch_add(1, Ordering::SeqCst);
                let (exchange, stopped) = (exchange.clone(), Arc::clone(stopped));
                let _ = thread::Builder::new()
                    .name("http-stub-connection".to_string())
                    .spawn(move || match manner {
                        Manner::Answers => {
                            let _ = serve(stream, &exchange, &stopped);
                        }
                        Manner::Silent => keep_silent(stream, &exchange, &stopped),
                    });
            }
            Err(_) => thread::sleep(POLL),
        }
    }
}

/// Holds `stream` open without a word until the stub is stopped, and counts
/// what comes over it ([`Exchange::heard`]).
fn keep_silent(mut stream: TcpStream, exchange: &Exchange, stopped: &AtomicBool) {
    // Where a connection inherits the listener's mode, it would not wait.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(POLL));
    let mut buffer = [0; 4096];
    while !stopped.load(Ordering::SeqCst) {
        match stream.read(&mut buffer) {
            Ok(0) => thread::sleep(POLL),
            Ok(read) => {
                exchange.0.heard.fetch_add(read, Ordering::SeqCst);
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(_) => thread::sleep(POLL),
        }
    }
    drop(stream);
}

/// Reads one request from `stream` and answers it.
fn serve(stream: TcpStream, exchange: &Exchange, stopped: &AtomicBool) -> io::Result<()> {
    // Where a connection inherits the listener's mode, it would not block.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(READ_LIMIT))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut words = line.split_whitespace();
    let method = words.next().unwrap_or_default().to_string();
    let path = words.next().unwrap_or_default().to_string();
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    let length = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body)?;
    let body = String::from_utf8_lossy(&body).into_owned();

    let ready_path = path == crate::helper::READY_PATH;
    let reply = if method == "GET" && (path.starts_with("/health") || ready_path) {
        lock(&exchange.0.health_paths).push(path);
        let key_refused = ready_path
            && lock(&exchange.0.ready_key).as_ref().is_some_and(|key| {
                headers
                    .iter()
                    .find(|(name, _)| name == "authorization")
                    .map(|(_, value)| value.as_str())
                    != Some(format!("Bearer {key}").as_str())
            });
        // One refusal less, if any is left. (Under a lock and not with the
        // atomic's own update: that method has another name from one Rust
        // to the next, and the older name warns on the newer.)
        let refused = {
            let mut left = lock(&exchange.0.health_refusals);
            let any = *left > 0;
            *left = left.saturating_sub(1);
            any
        };
        if key_refused {
            Reply::status(401, "")
        } else if refused {
            Reply::status(503, "")
        } else {
            Reply::status(200, "{\"status\":\"ok\"}")
        }
    } else {
        let asked = Asked {
            method,
            path,
            headers,
            body,
        };
        lock(&exchange.0.asked).push(asked.clone());
        let scripted = lock(&exchange.0.replies).pop_front();
        let rule = lock(&exchange.0.rule).clone();
        scripted
            .or_else(|| rule.map(|rule| rule(&asked)))
            .unwrap_or_else(|| Reply::status(500, "the test scripted no answer for this request"))
    };
    // An answer that takes its time is given up when the stub goes, and
    // when whoever asked has gone: nobody waits for it any more.
    if !reply.after.is_zero() {
        stream.set_nonblocking(true)?;
        let began = Instant::now();
        while began.elapsed() < reply.after {
            if stopped.load(Ordering::SeqCst) {
                return Ok(());
            }
            // Nothing more to read and no error: the other end has closed.
            if matches!(stream.peek(&mut [0u8; 1]), Ok(0)) {
                exchange.0.abandoned.fetch_add(1, Ordering::SeqCst);
                return Ok(());
            }
            thread::sleep(POLL);
        }
        stream.set_nonblocking(false)?;
    }
    let mut stream = stream;
    let headers: String = reply
        .headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    // Half of the body, cut where a character begins.
    let body = if reply.broken_off {
        let mut half = reply.body.len() / 2;
        while !reply.body.is_char_boundary(half) {
            half -= 1;
        }
        &reply.body[..half]
    } else {
        reply.body.as_str()
    };
    write!(
        stream,
        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n{body}",
        reply.status,
        reason(reply.status),
        reply.body.len(),
    )?;
    stream.flush()
}

/// The words after a status in an answer's first line.
fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        429 => "Too Many Requests",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sends `request` to `stub` and returns the whole answer.
    fn ask(stub: &HttpStub, request: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", stub.port())).expect("the stub listens");
        stream.write_all(request.as_bytes()).expect("it takes it");
        let mut answer = String::new();
        stream.read_to_string(&mut answer).expect("it answers");
        answer
    }

    fn post(path: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: stub\r\nAuthorization: Bearer k3y\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn a_stub_answers_what_was_scripted_in_turn_and_keeps_what_it_was_asked() {
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::completion("eins"));
        stub.exchange()
            .reply(Reply::status(429, "{\"error\":\"zu viel\"}"));
        let body = "{\"messages\":[{\"role\":\"system\",\"content\":\"S\"},{\"role\":\"user\",\"content\":\"U\"}]}";

        let first = ask(&stub, &post("/v1/chat/completions", body));
        assert!(first.starts_with("HTTP/1.1 200 OK\r\n"), "{first}");
        assert!(first.contains("eins"), "{first}");
        let second = ask(&stub, &post("/v1/chat/completions", "{}"));
        assert!(second.starts_with("HTTP/1.1 429 "), "{second}");
        assert!(second.ends_with("{\"error\":\"zu viel\"}"), "{second}");
        // Nothing scripted for a third.
        let third = ask(&stub, &post("/v1/chat/completions", "{}"));
        assert!(third.starts_with("HTTP/1.1 500 "), "{third}");

        let asked = stub.exchange().asked();
        assert_eq!(asked.len(), 3);
        assert_eq!(asked[0].method, "POST");
        assert_eq!(asked[0].path, "/v1/chat/completions");
        assert_eq!(asked[0].header("authorization"), Some("Bearer k3y"));
        assert_eq!(asked[0].message("system").as_deref(), Some("S"));
        assert_eq!(asked[0].message("user").as_deref(), Some("U"));
        assert_eq!(asked[1].json(), serde_json::json!({}));
    }

    #[test]
    fn a_health_path_is_refused_as_often_as_told_and_is_no_request_of_the_script() {
        let stub = HttpStub::start();
        stub.exchange().refuse_health(2);
        let get = "GET /health/live HTTP/1.1\r\nHost: stub\r\n\r\n";
        assert!(ask(&stub, get).starts_with("HTTP/1.1 503 "));
        assert!(ask(&stub, get).starts_with("HTTP/1.1 503 "));
        assert!(ask(&stub, get).starts_with("HTTP/1.1 200 OK"));
        assert_eq!(stub.exchange().health_paths(), vec!["/health/live"; 3]);
        assert!(stub.exchange().asked().is_empty());
    }

    #[test]
    fn a_stub_that_is_dropped_frees_its_port_and_gives_up_a_slow_answer() {
        let stub = HttpStub::start();
        let port = stub.port();
        stub.exchange()
            .reply(Reply::completion("spät").after(Duration::from_secs(60)));
        let mut waiting = TcpStream::connect(("127.0.0.1", port)).expect("the stub listens");
        waiting
            .write_all(post("/v1/chat/completions", "{}").as_bytes())
            .expect("it takes it");
        // The request has arrived before the stub goes.
        let began = Instant::now();
        while stub.exchange().asked().is_empty() {
            assert!(began.elapsed() < READ_LIMIT, "the request never arrived");
            thread::sleep(POLL);
        }
        drop(stub);
        let mut answer = String::new();
        let _ = waiting.read_to_string(&mut answer);
        assert_eq!(answer, "", "no answer comes from a stub that is gone");
        // The same port can be taken again at once.
        let again = HttpStub::on(port, Exchange::default()).expect("the port is free");
        assert_eq!(again.port(), port);
        assert_eq!(again.base_url(), format!("http://127.0.0.1:{port}/v1"));
    }

    #[test]
    fn a_stub_notes_an_asker_that_went_away_before_its_answer() {
        let stub = HttpStub::start();
        stub.exchange()
            .reply(Reply::completion("spät").after(Duration::from_secs(60)));
        stub.exchange().reply(Reply::completion("gleich"));
        let mut waiting = TcpStream::connect(("127.0.0.1", stub.port())).expect("it listens");
        waiting
            .write_all(post("/v1/chat/completions", "{}").as_bytes())
            .expect("it takes it");
        let began = Instant::now();
        while stub.exchange().asked().is_empty() {
            assert!(began.elapsed() < READ_LIMIT, "the request never arrived");
            thread::sleep(POLL);
        }
        assert_eq!(stub.exchange().abandoned(), 0);
        drop(waiting);
        while stub.exchange().abandoned() == 0 {
            assert!(began.elapsed() < READ_LIMIT, "the stub never noticed");
            thread::sleep(POLL);
        }
        // An answer that is given at once is no request anyone let go.
        let second = ask(&stub, &post("/v1/chat/completions", "{}"));
        assert!(second.contains("gleich"), "{second}");
        assert_eq!(stub.exchange().abandoned(), 1);
    }
}

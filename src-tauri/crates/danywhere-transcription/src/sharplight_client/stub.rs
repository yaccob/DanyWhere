//! A Sharplight server for the tests: a local HTTP server on a thread of its
//! own that keeps every request and answers each with what the test
//! scripted for its path, the last answer again once the script is used up,
//! or with what a test's function makes of the request ([`Stub::handle`]),
//! for a service that remembers (a sign-in's code, a token's time).
//! An answer of [`Answer::live`] takes a WebSocket's handshake and sends its
//! events as the audio comes in ([`LiveSeen`]).
//!
//! The app's tests use it too (feature `test-support`): the way from the
//! sign-in to the first dictation (`first_dictation_tests` in the app).
//!
//! Its address has a path of its own before `/v1`, as
//! `danywhere_core::llm_test_server::http_server`'s has: a request below
//! another path, another test's that reached this port, is dropped
//! unanswered and never seen, and the paths a test scripts and reads
//! (`/v1/models`) are those below it. Each connection is read on a thread
//! of its own, its request within a time limit.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// An answer the stub gives.
#[derive(Debug, Clone)]
pub struct Answer {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// How long the stub waits before it answers.
    pub delay: Duration,
    /// For a WebSocket's handshake: the events to send, each once this many
    /// bytes of audio have come in.
    pub live: Option<Vec<(usize, String)>>,
    /// The connection ends without a byte of an answer.
    pub hangs_up: bool,
}

impl Answer {
    /// No answer: the request is read, and its connection ends, as with a
    /// server that sheds load or a connection that is reset.
    pub fn hang_up() -> Self {
        Self {
            hangs_up: true,
            ..Self::json(0, "")
        }
    }

    pub fn json(status: u16, body: &str) -> Self {
        Self {
            status,
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: body.as_bytes().to_vec(),
            delay: Duration::ZERO,
            live: None,
            hangs_up: false,
        }
    }

    /// An HTML page, as something in between the app and the server sends
    /// it: a hotel's or a company's sign-in page.
    pub fn html(status: u16) -> Self {
        Self {
            status,
            headers: vec![("Content-Type".into(), "text/html; charset=utf-8".into())],
            body: b"<!DOCTYPE html><html><body>Please sign in to the network</body></html>"
                .to_vec(),
            delay: Duration::ZERO,
            live: None,
            hangs_up: false,
        }
    }

    /// Takes a WebSocket's handshake and sends `events` in order, each once
    /// as many bytes of audio as it names have come in.
    pub fn live(events: &[(usize, &str)]) -> Self {
        Self {
            status: 101,
            headers: Vec::new(),
            body: Vec::new(),
            delay: Duration::ZERO,
            live: Some(
                events
                    .iter()
                    .map(|(after, event)| (*after, event.to_string()))
                    .collect(),
            ),
            hangs_up: false,
        }
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn after(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

/// What answers every request to a path, made from the request.
pub type Handler = Arc<dyn Fn(&Request) -> Answer + Send + Sync>;

/// A request the stub got.
#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    pub path: String,
    /// The headers, by their names in lower case.
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl Request {
    /// The value of the multipart form's text field `name`.
    pub fn field(&self, name: &str) -> Option<String> {
        let marker = format!("name=\"{name}\"\r\n\r\n");
        let text = String::from_utf8_lossy(&self.body);
        let start = text.find(&marker)? + marker.len();
        let end = text[start..].find("\r\n--")? + start;
        Some(text[start..end].to_string())
    }

    /// The bytes of the multipart form's file part.
    pub fn file(&self) -> Option<Vec<u8>> {
        let marker = b"filename=\"";
        let at = find(&self.body, marker)?;
        let head_end = find(&self.body[at..], b"\r\n\r\n")? + at + 4;
        let end = find(&self.body[head_end..], b"\r\n--")? + head_end;
        Some(self.body[head_end..end].to_vec())
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// What one WebSocket of the stub got.
#[derive(Debug, Clone, Default)]
pub struct LiveSeen {
    /// The audio's bytes, in the order they came.
    pub audio: Vec<u8>,
    /// The text messages.
    pub texts: Vec<String>,
    /// The client closed the connection.
    pub closed: bool,
    /// The connection ended, closed or broken off: everything the client
    /// wrote into it is in `audio` and `texts`, and nothing more comes.
    pub over: bool,
}

#[derive(Default)]
struct Script {
    answers: HashMap<String, Vec<Answer>>,
    /// The paths a function answers, before any scripted answer.
    handlers: HashMap<String, Handler>,
    seen: Vec<Request>,
    live: Vec<LiveSeen>,
    /// How long a WebSocket waits before it reads its next message.
    reading_pause: Duration,
    /// The bytes that came in of bodies sent in chunks, whole or not.
    arrived: usize,
    /// The next body sent in chunks ends with its connection once this many
    /// bytes of it are there.
    hang_up_after: Option<usize>,
}

/// The stub, listening on a port of its own until the test ends.
#[derive(Clone)]
pub struct Stub {
    address: SocketAddr,
    /// The path before every path it answers.
    own: Arc<str>,
    script: Arc<Mutex<Script>>,
}

impl Stub {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port for the stub");
        let address = listener.local_addr().expect("the stub's address");
        let script = Arc::new(Mutex::new(Script::default()));
        // The listener goes once no clone of the stub is left, so that a
        // test binary with many stubs keeps within macOS's 256 open files.
        listener
            .set_nonblocking(true)
            .expect("a listener that doesn't block");
        let shared = Arc::downgrade(&script);
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
        let own: Arc<str> = format!(
            "/test-server-{}-stub-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        )
        .into();
        let path = Arc::clone(&own);
        std::thread::spawn(move || loop {
            let Some(script) = shared.upgrade() else {
                return;
            };
            match listener.accept() {
                Ok((stream, _)) => {
                    // macOS hands an accepted socket the listener's mode.
                    let _ = stream.set_nonblocking(false);
                    let own = Arc::clone(&path);
                    std::thread::spawn(move || serve(stream, &own, &script));
                }
                Err(_) => {
                    drop(script);
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        });
        Self {
            address,
            own,
            script,
        }
    }

    /// The base address, as the settings would name it.
    pub fn base(&self) -> String {
        format!("http://{}{}/v1", self.address, self.own)
    }

    /// The requests to `path` answer `answers`, one after the other.
    pub fn answer(&self, path: &str, answers: Vec<Answer>) {
        self.lock().answers.insert(path.to_string(), answers);
    }

    /// Every request to `path` is answered by `handler`, called with it,
    /// whatever [`answer`](Self::answer) scripted for that path.
    pub fn handle(&self, path: &str, handler: Handler) {
        self.lock().handlers.insert(path.to_string(), handler);
    }

    /// Every request so far.
    pub fn seen(&self) -> Vec<Request> {
        self.lock().seen.clone()
    }

    /// The bytes that came in so far of bodies sent in chunks, of requests
    /// that are still under way too.
    pub fn arrived(&self) -> usize {
        self.lock().arrived
    }

    /// The connection of the next body sent in chunks ends in the middle of
    /// it, once `bytes` of it are there.
    pub fn hang_up_after(&self, bytes: usize) {
        self.lock().hang_up_after = Some(bytes);
    }

    /// What each WebSocket got so far, in the order they opened.
    pub fn live(&self) -> Vec<LiveSeen> {
        self.lock().live.clone()
    }

    /// From now on a WebSocket waits `pause` before it reads its next
    /// message: what the client wrote stays on its way meanwhile.
    pub fn read_slowly(&self, pause: Duration) {
        self.lock().reading_pause = pause;
    }

    /// The requests so far to `path`.
    pub fn seen_at(&self, path: &str) -> Vec<Request> {
        self.seen()
            .into_iter()
            .filter(|request| request.path.split('?').next() == Some(path))
            .collect()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Script> {
        self.script.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn serve(mut stream: TcpStream, own: &str, script: &Mutex<Script>) {
    // A connection that says nothing ends some time, not never.
    if stream
        .set_read_timeout(Some(Duration::from_secs(60)))
        .is_err()
    {
        return;
    }
    let Some(request) = read_request(&mut stream, own, script) else {
        return;
    };
    // Kept open as long as the client likes from here on (a WebSocket).
    let _ = stream.set_read_timeout(None);
    let path = request
        .path
        .split('?')
        .next()
        .unwrap_or_default()
        .to_string();
    let upgrade = request
        .headers
        .get("upgrade")
        .is_some_and(|value| value.eq_ignore_ascii_case("websocket"));
    let socket_key = request.headers.get("sec-websocket-key").cloned();
    let (answer, handler) = {
        let mut script = script.lock().unwrap_or_else(PoisonError::into_inner);
        script.seen.push(request.clone());
        let handler = script.handlers.get(&path).cloned();
        let answer = match script.answers.get_mut(&path) {
            Some(answers) if answers.len() > 1 => Some(answers.remove(0)),
            Some(answers) => answers.first().cloned(),
            None => None,
        };
        (answer, handler)
    };
    // Outside the lock: a handler may take its time.
    let answer = handler
        .map(|handler| handler(&request))
        .or(answer)
        .unwrap_or_else(|| {
            Answer::json(
                404,
                r#"{"error":{"message":"no route","code":"not_found"}}"#,
            )
        });
    std::thread::sleep(answer.delay);
    if answer.hangs_up {
        return;
    }
    if let (true, Some(events), Some(key)) = (upgrade, answer.live.clone(), socket_key) {
        live(stream, &key, events, script);
        return;
    }
    let mut head = format!(
        "HTTP/1.1 {} Stub\r\nContent-Length: {}\r\nConnection: close\r\n",
        answer.status,
        answer.body.len()
    );
    for (name, value) in &answer.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&answer.body);
    let _ = stream.flush();
}

/// The request on `stream`, with its path below `own`; `None` for one below
/// another path, before its body is read.
fn read_request(stream: &mut TcpStream, own: &str, script: &Mutex<Script>) -> Option<Request> {
    let mut data = Vec::new();
    let mut buffer = [0u8; 8192];
    let head_end = loop {
        let read = stream.read(&mut buffer).ok()?;
        if read == 0 {
            return None;
        }
        data.extend_from_slice(&buffer[..read]);
        if let Some(end) = find(&data, b"\r\n\r\n") {
            break end + 4;
        }
    };
    let head = String::from_utf8_lossy(&data[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_string();
    let path = first.next()?.strip_prefix(own)?.to_string();
    if !(path.starts_with('/') || path.starts_with('?')) {
        return None;
    }
    let headers: HashMap<String, String> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    if headers
        .get("transfer-encoding")
        .is_some_and(|value| value.eq_ignore_ascii_case("chunked"))
    {
        let body = read_chunks(stream, data.split_off(head_end), script)?;
        return Some(Request {
            method,
            path,
            headers,
            body,
        });
    }
    let length: usize = headers
        .get("content-length")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    while data.len() < head_end + length {
        let read = stream.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..read]);
    }
    Some(Request {
        method,
        path,
        headers,
        body: data[head_end..].to_vec(),
    })
}

/// A body sent in chunks, of which `data` came with the head; `None` when the
/// connection ends before the body does.
fn read_chunks(
    stream: &mut TcpStream,
    mut data: Vec<u8>,
    script: &Mutex<Script>,
) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        while let Some(line) = find(&data, b"\r\n") {
            let size = std::str::from_utf8(&data[..line]).ok()?;
            let size = usize::from_str_radix(size.trim(), 16).ok()?;
            if data.len() < line + 2 + size + 2 {
                break;
            }
            if size == 0 {
                return Some(body);
            }
            body.extend_from_slice(&data[line + 2..line + 2 + size]);
            data.drain(..line + 2 + size + 2);
            let mut script = script.lock().unwrap_or_else(PoisonError::into_inner);
            script.arrived += size;
            if script
                .hang_up_after
                .is_some_and(|after| body.len() >= after)
            {
                script.hang_up_after = None;
                return None;
            }
        }
        let read = stream.read(&mut buffer).ok()?;
        if read == 0 {
            return None;
        }
        data.extend_from_slice(&buffer[..read]);
    }
}

/// A WebSocket from the handshake for `key` to its end: there before the
/// client may write into it, and said to be over once nothing more comes.
fn live(stream: TcpStream, key: &str, events: Vec<(usize, String)>, script: &Mutex<Script>) {
    let lock = || script.lock().unwrap_or_else(PoisonError::into_inner);
    let index = {
        let mut script = lock();
        script.live.push(LiveSeen::default());
        script.live.len() - 1
    };
    read_live(stream, key, events, script, index);
    lock().live[index].over = true;
}

/// Answers the handshake for `key`, keeps what comes in as the WebSocket
/// `index` and sends `events` as the audio reaches each one's count of bytes.
fn read_live(
    mut stream: TcpStream,
    key: &str,
    events: Vec<(usize, String)>,
    script: &Mutex<Script>,
    index: usize,
) {
    use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
    use tokio_tungstenite::tungstenite::protocol::Role;
    use tokio_tungstenite::tungstenite::{Message, WebSocket};

    let head = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
        derive_accept_key(key.as_bytes())
    );
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    let seen = |change: &dyn Fn(&mut LiveSeen)| {
        let mut script = script.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut script.live[index]);
    };
    let mut socket = WebSocket::from_raw_socket(stream, Role::Server, None);
    let mut events = events.into_iter().peekable();
    let mut received = 0;
    loop {
        while let Some((after, _)) = events.peek() {
            if *after > received {
                break;
            }
            let Some((_, event)) = events.next() else {
                break;
            };
            if socket.send(Message::text(event)).is_err() {
                return;
            }
        }
        let pause = {
            let script = script.lock().unwrap_or_else(PoisonError::into_inner);
            script.reading_pause
        };
        std::thread::sleep(pause);
        match socket.read() {
            Ok(Message::Binary(bytes)) => {
                received += bytes.len();
                seen(&|live| live.audio.extend_from_slice(&bytes));
            }
            Ok(Message::Text(text)) => {
                let text = text.to_string();
                seen(&|live| live.texts.push(text.clone()));
            }
            Ok(Message::Close(_)) => {
                seen(&|live| live.closed = true);
                let _ = socket.flush();
                return;
            }
            Ok(_) => {}
            Err(_) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sends `GET path` to `host` and gives back what came, within five
    /// seconds.
    fn get(host: &str, path: &str) -> String {
        let mut stream = TcpStream::connect(host).expect("connects");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a read timeout");
        write!(stream, "GET {path} HTTP/1.1\r\nhost: {host}\r\n\r\n").expect("sends");
        let mut text = String::new();
        let _ = stream.read_to_string(&mut text);
        text
    }

    #[test]
    fn a_request_meant_for_another_server_takes_none_of_its_answers() {
        // Another test's client that asks its own stub once more after that
        // one ended can reach this one where the system gave it the same
        // port: it may neither take this test's answer nor be seen.
        let stub = Stub::start();
        stub.answer(
            "/v1/models",
            vec![
                Answer::json(200, r#"{"answer":"first"}"#),
                Answer::json(200, r#"{"answer":"second"}"#),
            ],
        );
        let base = stub.base();
        let rest = base.strip_prefix("http://").expect("an http address");
        let slash = rest.find('/').unwrap_or(rest.len());
        let (host, path) = rest.split_at(slash);

        let stray = get(host, "/v1/models");
        let own = get(host, &format!("{path}/models"));

        assert!(!stray.contains("first"), "{stray}");
        assert!(own.contains("first"), "{own}");
        assert_eq!(stub.seen_at("/v1/models").len(), 1);
        assert_eq!(stub.seen().len(), 1);
    }
}

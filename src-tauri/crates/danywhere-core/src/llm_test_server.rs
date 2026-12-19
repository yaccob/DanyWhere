//! DanyWhere: a post-processing provider on this computer, for tests that
//! post-process for real (the whole dictation, `word_list_check`,
//! `profile_redo`). Moved out of the dictation's fakes in step 1g of the
//! backend rework, so the core's tests reach it without the app layer.
//! Beside it, [`http_server`] for a test that needs another HTTP server of
//! its own, by the same rules.

/// A post-processing provider on this computer: answers one request per
/// entry of `responses` (status line, body), in turn, and hands over each
/// request's JSON body. Returns its URL and the bodies. What it saw, it
/// notes for [`seen_by_servers_of_this_thread`]. It is an [`http_server`]
/// whose replies are JSON.
pub fn llm_server(
    responses: Vec<(&'static str, &'static str)>,
) -> (String, std::sync::mpsc::Receiver<serde_json::Value>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let replies = responses
        .into_iter()
        .map(|(status, body)| Reply::whole(status, "application/json", body))
        .collect();
    let url = serve(
        replies,
        None,
        Box::new(move |request: Request| {
            let _ = tx.send(serde_json::from_str(&request.body).unwrap_or(serde_json::Value::Null));
        }),
    );
    (url, rx)
}

/// An HTTP server on this computer for a test: answers one request per
/// entry of `replies`, in turn, and hands over each request whole. Returns
/// its URL and the requests. What it saw, it notes for
/// [`seen_by_servers_of_this_thread`].
///
/// Its URL has a path of its own, and only a request below that path is
/// answered: another test's client that asks its own server once more
/// after that server stopped may reach this one where the system gave it
/// the same port (Windows tries a refused connection for about two
/// seconds), and would otherwise take this test's answer and leave its
/// request waiting. Each connection is read on a thread of its own, so one
/// that says nothing holds no other up. It closes its listener before it
/// gives its last answer, so a request past the answers finds nobody.
pub fn http_server(replies: Vec<Reply>) -> (String, std::sync::mpsc::Receiver<Request>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let url = serve(
        replies,
        None,
        Box::new(move |request: Request| {
            let _ = tx.send(request);
        }),
    );
    (url, rx)
}

/// An [`http_server`] that hands each request it answers to `each`, which
/// runs before the answer goes out: a test that reads what it kept once its
/// client has the answer finds the request there. Returns its URL.
pub fn http_server_calling(replies: Vec<Reply>, each: impl Fn(Request) + Send + 'static) -> String {
    serve(replies, None, Box::new(each))
}

/// An HTTP server by the rules of [`http_server`] that answers each request
/// below its own path with what `answer` makes of it, for as long as the
/// test runs; a request `answer` gives no reply goes unanswered. `answer`
/// runs on the request's own thread, so one that takes its time holds no
/// other request up. Returns its URL.
pub fn http_server_answering(
    answer: impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static,
) -> String {
    serve(Vec::new(), Some(Box::new(answer)), Box::new(|_| {}))
}

/// How an [`http_server_answering`] answers.
type Answering = Box<dyn Fn(&Request) -> Option<Reply> + Send + Sync>;

/// One answer of an [`http_server`].
pub struct Reply {
    /// The status line's code and reason, `"200 OK"`.
    pub status: String,
    /// Left out where empty.
    pub content_type: &'static str,
    /// Further header lines, `"content-range: bytes 0-9/10"`, after the
    /// status line.
    pub headers: Vec<String>,
    /// The body, written piece by piece a few milliseconds apart.
    pub chunks: Vec<Vec<u8>>,
    pub length: Length,
    /// Where not zero, the connection stays open this long without an
    /// answer, then closes.
    pub hold: std::time::Duration,
    /// Where not zero, the connection stays open this long after the body,
    /// then closes: a body that stalls.
    pub stall: std::time::Duration,
}

/// What a [`Reply`]'s head says of its body's length.
#[derive(Clone, Copy)]
pub enum Length {
    /// `content-length` of the whole body.
    OfBody,
    /// Nothing: the body ends where the connection closes.
    Unsaid,
    /// `content-length` of this many bytes, whatever the body has.
    Promised(usize),
}

impl Reply {
    /// `body` in one piece, with its length.
    pub fn whole(status: impl Into<String>, content_type: &'static str, body: &str) -> Self {
        Self {
            status: status.into(),
            content_type,
            chunks: vec![body.as_bytes().to_vec()],
            length: Length::OfBody,
            hold: std::time::Duration::ZERO,
            headers: Vec::new(),
            stall: std::time::Duration::ZERO,
        }
    }

    /// `chunks` one after the other, ended by closing the connection.
    pub fn streamed(
        status: impl Into<String>,
        content_type: &'static str,
        chunks: Vec<Vec<u8>>,
    ) -> Self {
        Self {
            status: status.into(),
            content_type,
            chunks,
            length: Length::Unsaid,
            hold: std::time::Duration::ZERO,
            headers: Vec::new(),
            stall: std::time::Duration::ZERO,
        }
    }

    /// `body` after the status line and exactly `headers`: no content type,
    /// and the length only where `headers` says it.
    pub fn raw(status: impl Into<String>, headers: &[String], body: &[u8]) -> Self {
        Self {
            headers: headers.to_vec(),
            ..Self::streamed(status, "", vec![body.to_vec()])
        }
    }

    /// No answer: the connection stays open for `hold`, then closes.
    pub fn silent_for(hold: std::time::Duration) -> Self {
        Self {
            hold,
            ..Self::streamed("200 OK", "text/plain", Vec::new())
        }
    }
}

/// A request as an [`http_server`] got it.
#[derive(Clone, Debug)]
pub struct Request {
    /// The request line and the headers.
    pub head: String,
    pub body: String,
    /// The request's target below the server's own path, `"/chat/completions"`.
    pub target: String,
}

impl Request {
    /// The request line with the target below the server's own path,
    /// `"POST /chat/completions HTTP/1.1"`.
    pub fn line(&self) -> String {
        let line = self.head.lines().next().unwrap_or_default();
        let mut parts = line.splitn(3, ' ');
        let method = parts.next().unwrap_or_default();
        let _ = parts.next();
        match parts.next() {
            Some(version) => format!("{method} {} {version}", self.target),
            None => format!("{method} {}", self.target),
        }
    }

    /// The value of header `name`, whatever its case.
    pub fn header(&self, name: &str) -> Option<String> {
        self.head.lines().skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim()
                .eq_ignore_ascii_case(name)
                .then(|| value.trim().to_string())
        })
    }
}

/// Starts a server with `replies`, or that asks `answering` for each, that
/// hands each request it answers from `replies` to `requests`, and returns
/// its URL.
fn serve(
    replies: Vec<Reply>,
    answering: Option<Answering>,
    requests: Box<dyn Fn(Request) + Send>,
) -> String {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let path = own_path();
    let url = format!("http://{address}{path}");
    let seen = Seen::new(&url);
    let done = Arc::new(AtomicBool::new(replies.is_empty() && answering.is_none()));
    let server = Arc::new(Server {
        path,
        address,
        answering,
        answers: Mutex::new(Answers {
            left: replies.into(),
            given: 0,
            requests,
        }),
        done: Arc::clone(&done),
        seen: seen.clone(),
    });
    if done.load(Ordering::SeqCst) {
        // Without answers it never listens, so a request finds nobody.
        seen.listening.close(listener);
        seen.note("has no answer and doesn't listen".to_string());
        return url;
    }
    std::thread::spawn(move || {
        for (index, stream) in listener.incoming().enumerate() {
            if done.load(Ordering::SeqCst) {
                break;
            }
            let number = index + 1;
            match stream {
                Ok(stream) => {
                    let peer = stream
                        .peer_addr()
                        .map_or_else(|_| "?".to_string(), |peer| peer.to_string());
                    seen.note(format!("connection {number} from {peer}"));
                    let server = Arc::clone(&server);
                    std::thread::spawn(move || server.serve(stream, number));
                }
                Err(error) => seen.note(format!("connection {number} failed: {error}")),
            }
        }
        seen.listening.close(listener);
        seen.note("stopped listening".to_string());
    });
    url
}

/// A path no other test server has, of this process or another.
fn own_path() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    format!(
        "/test-server-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}

/// One test server, shared by the threads of its connections.
struct Server {
    /// The path its URL has; requests below another go unanswered.
    path: String,
    address: std::net::SocketAddr,
    /// Answers every request in the place of the answers in turn.
    answering: Option<Answering>,
    answers: std::sync::Mutex<Answers>,
    /// Every answer is given: the listener closes at its next connection,
    /// which the connection that took the last answer makes
    /// ([`Server::stop_listening`]).
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
    seen: Seen,
}

/// The answers left, in turn, and where the requests they answer go.
struct Answers {
    left: std::collections::VecDeque<Reply>,
    given: usize,
    requests: Box<dyn Fn(Request) + Send>,
}

impl Server {
    /// Reads connection `number`'s request and answers it where it is this
    /// server's and an answer is left; drops it unanswered otherwise.
    fn serve(&self, mut stream: std::net::TcpStream, number: usize) {
        use std::io::Read;

        // A connection that says nothing ends some time, not never.
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(60)));
        let mut request = Vec::new();
        let mut buffer = [0; 8192];
        let whole = loop {
            let n = match stream.read(&mut buffer) {
                Ok(n) => n,
                Err(error) => {
                    self.seen
                        .note(format!("read of connection {number} failed: {error}"));
                    0
                }
            };
            if n == 0 {
                break None;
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
                    break Some((text, end));
                }
            }
        };
        let Some((text, end)) = whole else {
            self.seen.note(format!(
                "connection {number} ended before its request was whole, after {} bytes",
                request.len()
            ));
            return;
        };
        let line = text.lines().next().unwrap_or_default();
        // The start of its body says whose request it is.
        let about = format!(
            "{line:?}, {} bytes, body begins {:?}",
            request.len(),
            text[end + 4..].chars().take(160).collect::<String>()
        );
        let Some(target) = self.own_target(line) else {
            self.seen.note(format!(
                "connection {number}: a request for another server, dropped unanswered: {about}"
            ));
            return;
        };
        let request = Request {
            head: text[..end].to_string(),
            body: text[end + 4..].to_string(),
            target,
        };
        let (answer_number, reply, last) = if let Some(answering) = &self.answering {
            let Some(reply) = answering(&request) else {
                self.seen
                    .note(format!("connection {number}: left unanswered: {about}"));
                return;
            };
            let mut answers = self
                .answers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            answers.given += 1;
            (answers.given, reply, false)
        } else {
            let mut answers = self
                .answers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(reply) = answers.left.pop_front() else {
                self.seen.note(format!(
                    "connection {number}: no answer left, dropped unanswered: {about}"
                ));
                return;
            };
            answers.given += 1;
            (answers.requests)(request);
            let last = answers.left.is_empty();
            if last {
                self.done.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            (answers.given, reply, last)
        };
        self.seen.note(format!(
            "request {answer_number} on connection {number}: {about}"
        ));
        if last {
            // Closed before the last answer goes out, so a request that
            // follows it finds nobody.
            self.stop_listening();
        }
        let status = reply.status.clone();
        let written = if reply.hold.is_zero() {
            write_reply(&mut stream, reply)
        } else {
            std::thread::sleep(reply.hold);
            self.seen
                .note(format!("held {answer_number} without an answer"));
            Ok(())
        };
        match written {
            Ok(()) => self
                .seen
                .note(format!("answered {answer_number} with {status:?}")),
            Err(error) => self
                .seen
                .note(format!("answer {answer_number} failed: {error}")),
        }
    }

    /// Wakes the listener, which then sees every answer given and closes,
    /// and waits until it has. The call goes out only while the listener is
    /// open, under the lock it is closed under, so it reaches this server
    /// and never another that got the port after it closed.
    fn stop_listening(&self) {
        let listening = &self.seen.listening;
        let mut closed = listening.lock();
        if *closed {
            return;
        }
        let call = match std::net::TcpStream::connect(self.address) {
            Ok(call) => call,
            Err(error) => {
                self.seen
                    .note(format!("could not wake the listener: {error}"));
                return;
            }
        };
        while !*closed {
            closed = listening
                .changed
                .wait(closed)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        drop(call);
    }

    /// The target of the request with request line `line` below the
    /// server's path, where it is meant for this server: its target lies
    /// below the server's path (in origin form, or in absolute form as a
    /// proxy gets it).
    fn own_target(&self, line: &str) -> Option<String> {
        let target = line.split(' ').nth(1).unwrap_or_default();
        let target = match target.strip_prefix("http://") {
            Some(rest) => rest.find('/').map_or("", |slash| &rest[slash..]),
            None => target,
        };
        let rest = target.strip_prefix(self.path.as_str())?;
        (rest.is_empty() || rest.starts_with('/') || rest.starts_with('?'))
            .then(|| rest.to_string())
    }
}

/// Writes `reply`'s head and its body's pieces, a few milliseconds apart.
fn write_reply(stream: &mut std::net::TcpStream, reply: Reply) -> std::io::Result<()> {
    use std::io::Write;

    let length = match reply.length {
        Length::OfBody => Some(reply.chunks.iter().map(Vec::len).sum()),
        Length::Unsaid => None,
        Length::Promised(length) => Some(length),
    };
    let length = length.map_or_else(String::new, |length| {
        format!("content-length: {length}\r\n")
    });
    let content_type = if reply.content_type.is_empty() {
        String::new()
    } else {
        format!("content-type: {}\r\n", reply.content_type)
    };
    let headers: String = reply
        .headers
        .iter()
        .map(|header| format!("{header}\r\n"))
        .collect();
    let head = format!(
        "HTTP/1.1 {}\r\n{headers}{content_type}{length}connection: close\r\n\r\n",
        reply.status
    );
    stream.write_all(head.as_bytes())?;
    for (index, chunk) in reply.chunks.iter().enumerate() {
        if index > 0 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        stream.write_all(chunk)?;
        stream.flush()?;
    }
    std::thread::sleep(reply.stall);
    Ok(())
}

/// What one test server saw, each line with the time since it began, and
/// whether it still listens.
#[derive(Clone)]
struct Seen {
    since: std::time::Instant,
    lines: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    listening: std::sync::Arc<Listening>,
}

/// Whether a test server's listener is still open. It is closed only under
/// this lock, so whoever holds the lock and finds it open may call it and
/// reaches this server, never another that got its port since.
#[derive(Default)]
struct Listening {
    closed: std::sync::Mutex<bool>,
    changed: std::sync::Condvar,
}

impl Listening {
    fn lock(&self) -> std::sync::MutexGuard<'_, bool> {
        self.closed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Closes `listener`, which is this server's.
    fn close(&self, listener: std::net::TcpListener) {
        let mut closed = self.lock();
        drop(listener);
        *closed = true;
        self.changed.notify_all();
    }

    /// For this module's tests, which ask the server rather than its port.
    #[cfg(test)]
    fn is_closed(&self) -> bool {
        *self.lock()
    }
}

std::thread_local! {
    /// The servers the test on this thread started, by their URL.
    static SERVERS: std::cell::RefCell<Vec<(String, Seen)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

impl Seen {
    /// A record for the server at `url`, kept for the calling thread.
    fn new(url: &str) -> Self {
        let seen = Self {
            since: std::time::Instant::now(),
            lines: std::sync::Arc::default(),
            listening: std::sync::Arc::default(),
        };
        SERVERS.with(|servers| servers.borrow_mut().push((url.to_string(), seen.clone())));
        seen
    }

    fn note(&self, line: String) {
        let at = self.since.elapsed().as_millis();
        self.lines
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(format!("{at} ms: {line}"));
    }
}

/// What every test server ([`llm_server`], [`http_server`]) the calling
/// thread started saw so far, for a
/// test's failure: when each connection came, what its request was and
/// whether it was answered.
pub fn seen_by_servers_of_this_thread() -> String {
    SERVERS.with(|servers| {
        let servers = servers.borrow();
        if servers.is_empty() {
            return "no provider's server started on this thread".to_string();
        }
        servers
            .iter()
            .map(|(url, seen)| {
                let lines = seen
                    .lines
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                format!("{url}:\n  {}", lines.join("\n  "))
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

/// A URL where no provider listens: every request fails at once
/// ([`crate::test_ports`]).
pub fn no_server() -> String {
    crate::test_ports::refused_url()
}

/// A provider's reply "polished", without structured output.
pub const POLISHED: &str = r#"{"choices":[{"message":{"content":"polished"}}]}"#;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::Duration;

    /// Host and port of `url`, and its path.
    fn parts(url: &str) -> (String, String) {
        let rest = url.strip_prefix("http://").expect("an http URL");
        match rest.find('/') {
            Some(slash) => (rest[..slash].to_string(), rest[slash..].to_string()),
            None => (rest.to_string(), String::new()),
        }
    }

    /// Sends a POST to `path` at `host`, without waiting for an answer.
    fn post(host: &str, path: &str, body: &str) -> TcpStream {
        let mut stream = TcpStream::connect(host).expect("connects");
        let request = format!(
            "POST {path} HTTP/1.1\r\nhost: {host}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).expect("sends");
        stream
    }

    /// The answer on `stream`, or what came of it within five seconds.
    fn answer(mut stream: TcpStream) -> String {
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a read timeout");
        let mut text = String::new();
        match stream.read_to_string(&mut text) {
            Ok(_) => text,
            Err(error) => format!("no answer: {error} after {text:?}"),
        }
    }

    #[test]
    fn a_request_meant_for_another_server_takes_none_of_its_answers() {
        // Another test's client that asks its own server once more after
        // that server stopped can reach this one where the system gave it
        // the same port (Windows tries a refused connection for about two
        // seconds): it may not take this test's answer.
        let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
        let (host, path) = parts(&url);
        let stray = post(&host, "/chat/completions", r#"{"from":"another test"}"#);
        let own = post(
            &host,
            &format!("{path}/chat/completions"),
            r#"{"from":"this test"}"#,
        );
        let own_answer = answer(own);
        assert!(
            own_answer.contains("polished"),
            "{own_answer}\n{}",
            seen_by_servers_of_this_thread()
        );
        assert!(!answer(stray).contains("polished"));
        assert_eq!(
            requests.recv_timeout(Duration::from_secs(1)).unwrap(),
            serde_json::json!({"from": "this test"})
        );
        assert!(requests.try_recv().is_err());
    }

    #[test]
    fn a_connection_that_says_nothing_holds_no_request_up() {
        // A stray connection that sends nothing may not keep the server
        // from the test's own request.
        let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
        let (host, path) = parts(&url);
        let _silent = TcpStream::connect(&host).expect("connects");
        std::thread::sleep(Duration::from_millis(100));
        let own = post(
            &host,
            &format!("{path}/chat/completions"),
            r#"{"from":"this test"}"#,
        );
        let own_answer = answer(own);
        assert!(
            own_answer.contains("polished"),
            "{own_answer}\n{}",
            seen_by_servers_of_this_thread()
        );
        assert_eq!(
            requests.recv_timeout(Duration::from_secs(1)).unwrap(),
            serde_json::json!({"from": "this test"})
        );
    }

    /// Whether the server at `url`, started on this thread, closed its
    /// listener. Asked of the server itself, not of its port: once closed,
    /// the port may be another test's server's.
    fn listener_closed(url: &str) -> bool {
        SERVERS.with(|servers| {
            servers
                .borrow()
                .iter()
                .find(|(own, _)| own == url)
                .expect("a server of this thread")
                .1
                .listening
                .is_closed()
        })
    }

    #[test]
    fn after_its_last_answer_the_server_takes_no_connection() {
        // As before: a request past the answers finds nobody, so a test
        // that gave too few answers sees its flow fail. The server has
        // closed its listener by the time its last answer is in.
        let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
        let (host, path) = parts(&url);
        let own_answer = answer(post(&host, &format!("{path}/chat/completions"), "{}"));
        assert!(own_answer.contains("polished"), "{own_answer}");
        requests.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(
            listener_closed(&url),
            "still listening\n{}",
            seen_by_servers_of_this_thread()
        );
    }

    #[test]
    fn before_its_last_answer_the_server_still_listens() {
        // The case that must not be caught: a server with an answer left
        // still listens after the one before.
        let (url, requests) = llm_server(vec![("200 OK", POLISHED), ("200 OK", POLISHED)]);
        let (host, path) = parts(&url);
        let own_answer = answer(post(&host, &format!("{path}/chat/completions"), "{}"));
        assert!(own_answer.contains("polished"), "{own_answer}");
        requests.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(!listener_closed(&url));
        let second = answer(post(&host, &format!("{path}/chat/completions"), "{}"));
        assert!(second.contains("polished"), "{second}");
        assert!(listener_closed(&url));
    }

    #[test]
    fn a_held_last_answer_closes_the_listener_before_it_ends() {
        // A last answer that holds the connection without a reply closes
        // the listener as well before the connection ends.
        let (url, _requests) = http_server(vec![Reply::silent_for(Duration::from_millis(50))]);
        let (host, path) = parts(&url);
        let after = answer(post(&host, &format!("{path}/x"), "{}"));
        assert!(!after.contains("200 OK"), "{after}");
        assert!(
            listener_closed(&url),
            "{}",
            seen_by_servers_of_this_thread()
        );
    }

    #[test]
    fn without_answers_the_server_takes_no_connection() {
        let (url, requests) = llm_server(vec![]);
        assert!(listener_closed(&url));
        assert!(requests.try_recv().is_err());
    }

    #[test]
    fn a_test_that_waited_in_vain_reads_what_its_server_saw() {
        let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
        let (host, path) = parts(&url);
        let _ = answer(post(
            &host,
            &format!("{path}/chat/completions"),
            r#"{"x":1}"#,
        ));
        let seen = seen_by_servers_of_this_thread();
        assert!(seen.contains(&url), "{seen}");
        assert!(seen.contains("request 1"), "{seen}");
        assert!(seen.contains("answered 1"), "{seen}");
    }

    #[test]
    fn a_server_that_answers_by_the_request_answers_only_its_own_path() {
        // It answers each request it is asked, by what it was asked, and
        // a stray request below another path reaches none of it.
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = std::sync::Arc::clone(&asked);
        let url = http_server_answering(move |request| {
            kept.lock().unwrap().push(request.line());
            Some(Reply::whole(
                "200 OK",
                "text/plain",
                &format!("you asked {}", request.target),
            ))
        });
        let (host, path) = parts(&url);
        let stray = answer(post(&host, "/key", "{}"));
        let first = answer(post(&host, &format!("{path}/key"), "{}"));
        let second = answer(post(&host, &format!("{path}/models?all"), "{}"));

        assert!(!stray.contains("you asked"), "{stray}");
        assert!(first.ends_with("you asked /key"), "{first}");
        assert!(second.ends_with("you asked /models?all"), "{second}");
        assert_eq!(
            *asked.lock().unwrap(),
            ["POST /key HTTP/1.1", "POST /models?all HTTP/1.1"]
        );
    }
}

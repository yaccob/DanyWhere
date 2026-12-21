//! The loopback side of a browser sign-in (RFC 8252, section 7.3): a
//! listener on this computer waits for the provider's callback with the
//! authorization code. PKCE (RFC 7636, S256) and a random `state` tie the
//! callback to the request.
//!
//! Plain `std::net`, since the app's tokio has only `process`: `wait` blocks
//! the calling thread, so call it from a thread of its own.
//!
//! Every try has a port of its own (none is fixed: OpenRouter, ChatGPT and a
//! Sharplight server's providers alike); once a try is over, `kept` keeps
//! its port answering the try's old tabs with a page of DanyWhere's for a
//! while, instead of the browser's "refused to connect".

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use sha2::{Digest, Sha256};
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

mod kept;
pub use kept::{Clock, KeptPorts, Leftover, OldTabTexts, TryEnded};

/// How often `wait` looks for connections, the cancel flag and the time.
const POLL_INTERVAL: Duration = Duration::from_millis(20);
/// How long one connection may take in all, from its accept to the end of
/// the answer, however slowly its bytes come.
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(5);
/// The most connections one look at a listener takes; the rest wait in the
/// system's queue for the next.
const MAX_ACCEPT_PER_PASS: usize = 16;
/// The most connections a runner's listeners answer at once (the newest
/// try's, or the kept ports'); the rest wait in the system's queue.
const MAX_OPEN: usize = 16;
/// What a late callback's wait for its page leaves of the connection's
/// time, to write the answer.
const LATE_PAGE_MARGIN: Duration = Duration::from_secs(1);
/// The most of a request the listener reads.
const MAX_REQUEST_BYTES: usize = 16 * 1024;
/// Tries at finding a port that is free on both loopback addresses.
const BIND_ATTEMPTS: usize = 10;

/// Which loopback name the redirect URI uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallbackHost {
    /// `http://localhost:<port>`; the listener binds 127.0.0.1 and, where
    /// the computer has it, ::1 on the same port (OpenRouter).
    Localhost,
    /// `http://127.0.0.1:<port>`, IPv4 only (ChatGPT).
    Ip127,
}

/// Where the loopback listener binds and which path the provider calls
/// back on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallbackSpec {
    pub host: CallbackHost,
    pub path: &'static str,
}

/// A PKCE pair with the S256 method: `challenge` is the unpadded base64url
/// SHA-256 of `verifier`. Its `Debug` hides the verifier.
#[derive(Clone)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

impl std::fmt::Debug for Pkce {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Pkce")
            .field("verifier", &"<hidden>")
            .field("challenge", &self.challenge)
            .finish()
    }
}

impl Pkce {
    /// A fresh pair from 32 random bytes (a 43 character verifier).
    pub fn new() -> Result<Pkce, String> {
        Ok(Pkce::from_verifier(random_base64url::<32>()?))
    }

    /// The pair for a given verifier (RFC 7636, 4.2: `BASE64URL(SHA256(verifier))`).
    pub fn from_verifier(verifier: String) -> Pkce {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        Pkce {
            verifier,
            challenge,
        }
    }
}

/// A random `state` for one sign-in: 16 random bytes, unpadded base64url.
pub fn random_state() -> Result<String, String> {
    random_base64url::<16>()
}

/// `N` random bytes from the operating system, unpadded base64url.
fn random_base64url<const N: usize>() -> Result<String, String> {
    let mut bytes = [0_u8; N];
    getrandom::fill(&mut bytes).map_err(|error| format!("no random bytes: {error}"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Short texts for the browser page after the callback, in the frontend's
/// language.
#[derive(Debug, Clone)]
pub struct CallbackPage {
    pub success: String,
    pub failure: String,
}

/// Why a sign-in ended without a code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInError {
    /// The caller set the cancel flag.
    Cancelled,
    /// No valid callback came in time.
    TimedOut,
    /// The provider answered with `error=` (and `error_description`).
    Denied(String),
    /// The time ran out after a callback with a code but the wrong `state`.
    StateMismatch,
    /// The listener failed.
    Io(String),
}

impl std::fmt::Display for SignInError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SignInError::Cancelled => formatter.write_str("sign-in cancelled"),
            SignInError::TimedOut => formatter.write_str("sign-in timed out"),
            SignInError::Denied(reason) => write!(formatter, "sign-in denied: {reason}"),
            SignInError::StateMismatch => {
                formatter.write_str("sign-in callback had the wrong state")
            }
            SignInError::Io(error) => write!(formatter, "sign-in listener failed: {error}"),
        }
    }
}

impl std::error::Error for SignInError {}

impl SignInError {
    /// What a log line says of it: the words of the provider's refusal
    /// (`error_description`) left out (`log_without_words`); the listener's
    /// failure is the system's.
    pub fn for_the_log(&self) -> String {
        match self {
            SignInError::Denied(reason) => {
                format!("sign-in denied: {}", denial_for_the_log(reason))
            }
            other => other.to_string(),
        }
    }
}

/// A refusal's reason as a log line says it: the provider's `error` code
/// ([`danywhere_core::log_without_words::is_code`]), its description's
/// words left out.
pub fn denial_for_the_log(reason: &str) -> String {
    use danywhere_core::log_without_words::{is_code, words_left_out};
    let (code, description) = reason.split_once(": ").unwrap_or((reason, ""));
    match (is_code(code), description.is_empty()) {
        (true, true) => code.to_string(),
        (true, false) => format!("{code} {}", words_left_out(description)),
        (false, _) => words_left_out(reason).to_string(),
    }
}

/// A bound listener waiting for exactly one callback with the right state.
pub struct PendingSignIn {
    listeners: Vec<TcpListener>,
    path: &'static str,
    state: String,
    pkce: Pkce,
    redirect_uri: String,
    auth_url: String,
    page: CallbackPage,
    language: PageLanguage,
}

/// The language of the pages after the callback: a BCP 47 tag (none is
/// left out) and whether it is written right to left.
#[derive(Debug, Clone, Default)]
struct PageLanguage {
    tag: String,
    rtl: bool,
}

impl std::fmt::Debug for PendingSignIn {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PendingSignIn")
            .field("redirect_uri", &self.redirect_uri)
            .field("pkce", &self.pkce)
            .finish()
    }
}

impl PendingSignIn {
    /// Binds the listener for `flow`, makes the state and the PKCE pair and
    /// asks `flow` for the URL the browser opens.
    pub fn start(
        flow: &dyn super::SignInFlow,
        page: CallbackPage,
    ) -> Result<PendingSignIn, String> {
        let spec = flow.callback();
        let listeners = bind(spec.host)
            .map_err(|error| format!("cannot listen for the sign-in callback: {error}"))?;
        let port = listeners[0]
            .local_addr()
            .map_err(|error| format!("cannot read the callback port: {error}"))?
            .port();
        for listener in &listeners {
            listener
                .set_nonblocking(true)
                .map_err(|error| format!("cannot set up the callback listener: {error}"))?;
        }
        let host = match spec.host {
            CallbackHost::Localhost => "localhost",
            CallbackHost::Ip127 => "127.0.0.1",
        };
        let redirect_uri = format!("http://{host}:{port}{}", spec.path);
        let state = random_state()?;
        let pkce = Pkce::new()?;
        let auth_url = flow.authorize_url(&redirect_uri, &state, &pkce);
        Ok(PendingSignIn {
            listeners,
            path: spec.path,
            state,
            pkce,
            redirect_uri,
            auth_url,
            page,
            language: PageLanguage::default(),
        })
    }

    /// The URL the browser opens (also for "open the page again"). Copy it
    /// before `wait`, which takes the sign-in.
    pub fn auth_url(&self) -> &str {
        &self.auth_url
    }

    /// The pages after the callback in `language` (a BCP 47 tag), right to
    /// left where `rtl`.
    pub fn in_language(mut self, language: &str, rtl: bool) -> PendingSignIn {
        self.language = PageLanguage {
            tag: language.to_string(),
            rtl,
        };
        self
    }

    /// The redirect URI the provider calls back on. It stays out of the
    /// log, as its port does.
    #[cfg(test)]
    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    /// Blocks until the callback, a cancel or the timeout. A request with the
    /// wrong `state`, without `code` or on another path does not end the
    /// wait (it gets 400 or 404); `error=` with the right state, or with
    /// none, ends it as `Denied`. The listener closes when this returns.
    /// The app keeps the port with [`wait_keeping`](Self::wait_keeping).
    #[cfg(test)]
    pub fn wait(
        self,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<super::SignInCode, SignInError> {
        self.wait_keeping(timeout, cancel).0
    }

    /// `wait`, but the port stays bound: the listeners come
    /// back as a [`Leftover`], which answers nobody until [`KeptPorts`]
    /// keeps it, and closes the port when dropped. A browser that asks in
    /// between waits in the system's queue for the kept page.
    pub fn wait_keeping(
        self,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> (Result<super::SignInCode, SignInError>, Leftover) {
        let PendingSignIn {
            listeners,
            path,
            state,
            pkce,
            redirect_uri,
            page,
            language,
            ..
        } = self;
        let late = Arc::new(LatePage::default());
        let expected = Expected {
            path,
            state,
            page,
            language,
            late: late.clone(),
        };
        let waited = wait_on(&listeners, expected, pkce, redirect_uri, timeout, cancel);
        (waited, Leftover::new(listeners, late))
    }
}

/// The wait of [`PendingSignIn::wait_keeping`] on its `listeners`.
fn wait_on(
    listeners: &[TcpListener],
    expected: Expected,
    pkce: Pkce,
    redirect_uri: String,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<super::SignInCode, SignInError> {
    let deadline = Instant::now() + timeout;
    let expected = Arc::new(expected);
    let open = OpenConnections::default();
    let (sender, verdicts) = mpsc::channel::<Handed>();
    let mut saw_wrong_state = false;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(SignInError::Cancelled);
        }
        for listener in listeners {
            // One thread per connection, so that a browser's idle
            // speculative connection holds up nothing.
            accept_some(listener, &open, "sign-in-callback", |stream| {
                let expected = expected.clone();
                let sender = sender.clone();
                move || answer(stream, &expected, &sender, CONNECTION_TIMEOUT)
            })
            .map_err(|error| SignInError::Io(error.to_string()))?;
        }
        while let Ok(Handed { verdict, taken }) = verdicts.try_recv() {
            // The answer tells the browser what became of its callback.
            let take = || {
                if let Some(taken) = taken {
                    let _ = taken.send(());
                }
            };
            match verdict {
                Verdict::Code { code, client_id } => {
                    take();
                    return Ok(super::SignInCode {
                        code,
                        redirect_uri,
                        verifier: pkce.verifier,
                        client_id,
                    });
                }
                Verdict::Denied(reason) => {
                    take();
                    return Err(SignInError::Denied(reason));
                }
                Verdict::BadRequest { wrong_state: true } => saw_wrong_state = true,
                Verdict::BadRequest { wrong_state: false } | Verdict::NotFound => {}
            }
        }
        if Instant::now() >= deadline {
            return Err(if saw_wrong_state {
                SignInError::StateMismatch
            } else {
                SignInError::TimedOut
            });
        }
        thread::sleep(POLL_INTERVAL);
    }
}

/// Counts the connections a runner's listeners answer, up to [`MAX_OPEN`].
#[derive(Debug, Clone, Default)]
struct OpenConnections(Arc<AtomicUsize>);

/// One connection being answered; its place frees when it is dropped.
struct OpenConnection(Arc<AtomicUsize>);

impl OpenConnections {
    /// A place for one more connection, unless [`MAX_OPEN`] are open.
    fn take(&self) -> Option<OpenConnection> {
        let mut open = self.0.load(Ordering::SeqCst);
        while open < MAX_OPEN {
            match self
                .0
                .compare_exchange(open, open + 1, Ordering::SeqCst, Ordering::SeqCst)
            {
                Ok(_) => return Some(OpenConnection(self.0.clone())),
                Err(now) => open = now,
            }
        }
        None
    }

    #[cfg(test)]
    fn count(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

impl Drop for OpenConnection {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Accepts the connections waiting on `listener` (which doesn't block), at
/// most [`MAX_ACCEPT_PER_PASS`] and only while `open` has a place, and runs
/// what `answerer` makes of each on a thread of its own called `name`. An
/// error is the listener's own failure.
fn accept_some<F, A>(
    listener: &TcpListener,
    open: &OpenConnections,
    name: &str,
    mut answerer: A,
) -> std::io::Result<()>
where
    A: FnMut(TcpStream) -> F,
    F: FnOnce() + Send + 'static,
{
    for _ in 0..MAX_ACCEPT_PER_PASS {
        let Some(place) = open.take() else {
            return Ok(());
        };
        match listener.accept() {
            Ok((stream, _)) => {
                let answer = answerer(stream);
                // A thread that can't start drops the connection.
                let _ = thread::Builder::new()
                    .name(name.to_string())
                    .spawn(move || {
                        answer();
                        drop(place);
                    });
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(()),
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::Interrupted
                        | ErrorKind::ConnectionAborted
                        | ErrorKind::ConnectionReset
                ) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// The page for a callback that came on a connection accepted while the
/// try waited and that the wait didn't take, because the try was over by
/// then: the page its kept port answers with, set by
/// [`KeptPorts::keep`], so that the tab reads how the try ended rather than
/// "done".
#[derive(Default)]
struct LatePage {
    page: Mutex<Late>,
    set: Condvar,
}

#[derive(Default)]
enum Late {
    /// The try's end isn't known yet.
    #[default]
    Waiting,
    /// The kept port's page.
    Page(Arc<str>),
    /// The port is not kept.
    Gone,
}

impl LatePage {
    /// Sets the page, once.
    fn set(&self, late: Late) {
        let mut page = self.page.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*page, Late::Waiting) {
            *page = late;
            self.set.notify_all();
        }
    }

    /// The page once it is set, waiting until `deadline` at most; `None`
    /// when the port is not kept or the time is over.
    fn by(&self, deadline: Instant) -> Option<Arc<str>> {
        let mut page = self.page.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            match &*page {
                Late::Page(text) => return Some(text.clone()),
                Late::Gone => return None,
                Late::Waiting => {}
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            page = self
                .set
                .wait_timeout(page, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// Binds the listeners for `host` on one free port: 127.0.0.1 for both, and
/// ::1 on the same port for `localhost` where the computer has IPv6
/// loopback (a browser may try either address for `localhost`).
fn bind(host: CallbackHost) -> std::io::Result<Vec<TcpListener>> {
    let ipv4 = || TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)));
    if host == CallbackHost::Ip127 {
        return Ok(vec![ipv4()?]);
    }
    let mut first = ipv4()?;
    for _ in 1..BIND_ATTEMPTS {
        let port = first.local_addr()?.port();
        match TcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, port))) {
            Ok(second) => return Ok(vec![first, second]),
            // The port is taken on ::1: try another one.
            Err(error) if error.kind() == ErrorKind::AddrInUse => first = ipv4()?,
            // No IPv6 loopback here: 127.0.0.1 alone.
            Err(_) => return Ok(vec![first]),
        }
    }
    Ok(vec![first])
}

/// What every connection's thread needs to judge and answer its request.
struct Expected {
    path: &'static str,
    state: String,
    page: CallbackPage,
    language: PageLanguage,
    late: Arc<LatePage>,
}

impl Expected {
    #[cfg(test)]
    fn new(path: &'static str, state: String, page: CallbackPage) -> Expected {
        Expected {
            path,
            state,
            page,
            language: PageLanguage::default(),
            late: Arc::default(),
        }
    }

    /// The page after the callback for `text`, in the app's language.
    fn page_for(&self, text: &str) -> String {
        page_html_in(text, &self.language.tag, self.language.rtl)
    }
}

/// A verdict handed to the wait; a code or a refusal comes with the way to
/// say that the wait took it.
struct Handed {
    verdict: Verdict,
    taken: Option<mpsc::Sender<()>>,
}

/// Reads one request, answers it and reports what it meant, all within
/// `limit` from now. A code or a refusal gets the page of what became of
/// it: the success or failure page where the wait took it, else, the try
/// being over, the page its kept port answers with.
fn answer(
    mut stream: TcpStream,
    expected: &Expected,
    verdicts: &mpsc::Sender<Handed>,
    limit: Duration,
) {
    let deadline = Instant::now() + limit;
    // A listener that does not block can hand out connections that do not
    // block either (BSD, macOS).
    let _ = stream.set_nonblocking(false);
    let Some((method, target)) = read_request_line(&mut stream, deadline) else {
        return;
    };
    if method != "GET" {
        respond(
            &mut stream,
            "405 Method Not Allowed",
            &english_page("Method not allowed"),
            deadline,
        );
        return;
    }
    let verdict = judge(&target, expected.path, &expected.state);
    let (status, page) = match &verdict {
        Verdict::NotFound => ("404 Not Found", english_page("Not found")),
        Verdict::BadRequest { .. } => {
            ("400 Bad Request", expected.page_for(&expected.page.failure))
        }
        Verdict::Code { .. } | Verdict::Denied(_) => {
            let text = match &verdict {
                Verdict::Code { .. } => &expected.page.success,
                _ => &expected.page.failure,
            };
            let mut page = expected.page_for(text);
            let (taken, took) = mpsc::channel();
            let handed = verdicts.send(Handed {
                verdict,
                taken: Some(taken),
            });
            let left = deadline.saturating_duration_since(Instant::now());
            if handed.is_err() || took.recv_timeout(left).is_err() {
                // The try was over: no "done" for a code nobody took. The
                // wait leaves time to write the failure page.
                page = match expected
                    .late
                    .by(deadline.checked_sub(LATE_PAGE_MARGIN).unwrap_or(deadline))
                {
                    Some(late) => late.to_string(),
                    None => expected.page_for(&expected.page.failure),
                };
            }
            respond(&mut stream, "200 OK", &page, deadline);
            return;
        }
    };
    respond(&mut stream, status, &page, deadline);
    let _ = verdicts.send(Handed {
        verdict,
        taken: None,
    });
}

/// The method and target of the request on `stream`, once its head is in.
fn read_request_line(stream: &mut TcpStream, deadline: Instant) -> Option<(String, String)> {
    let request = read_head(stream, deadline);
    let text = String::from_utf8_lossy(&request);
    let (line, _) = text.split_once("\r\n")?;
    let mut parts = line.split(' ');
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    Some((method, target))
}

/// The bytes of the request on `stream` up to the end of its head (or
/// [`MAX_REQUEST_BYTES`], the connection's end or `deadline`).
fn read_head(stream: &mut TcpStream, deadline: Instant) -> Vec<u8> {
    let mut request = Vec::new();
    let mut buffer = [0_u8; 2048];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        // Each read gets what is left of the connection's time, so that a
        // byte now and then doesn't keep it open.
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || stream.set_read_timeout(Some(left)).is_err() {
            break;
        }
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => request.extend_from_slice(&buffer[..n]),
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
        if request.len() > MAX_REQUEST_BYTES {
            break;
        }
    }
    request
}

/// Writes the answer by `deadline`, or nothing once it is past.
fn respond(stream: &mut TcpStream, status: &str, body: &str, deadline: Instant) {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() || stream.set_write_timeout(Some(left)).is_err() {
        return;
    }
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
    let _ = stream.flush();
    let _ = stream.shutdown(std::net::Shutdown::Write);
}

/// The most of a refusal's reason that is kept.
const MAX_DENIED_CHARS: usize = 300;

/// What one request to the listener means.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// Another path: 404, keep waiting.
    NotFound,
    /// The right path but no usable callback: 400, keep waiting.
    /// `wrong_state`: it carried a code or an error with another state.
    BadRequest { wrong_state: bool },
    /// The callback with the code.
    Code {
        code: String,
        client_id: Option<String>,
    },
    /// The provider refused.
    Denied(String),
}

/// Judges a request target (`/callback?code=…`) against the expected path
/// and state.
fn judge(target: &str, path: &str, state: &str) -> Verdict {
    if !target.starts_with('/') {
        return Verdict::NotFound;
    }
    let Ok(url) = reqwest::Url::parse(&format!("http://loopback{target}")) else {
        return Verdict::NotFound;
    };
    if url.path() != path {
        return Verdict::NotFound;
    }
    let (mut code, mut got_state, mut error, mut description, mut client_id) =
        (None, None, None, None, None);
    for (name, value) in url.query_pairs() {
        let value = Some(value.into_owned()).filter(|value| !value.is_empty());
        match name.as_ref() {
            "code" => code = value,
            "state" => got_state = value,
            "error" => error = value,
            "error_description" => description = value,
            "client_id" => client_id = value,
            _ => {}
        }
    }
    let denied = |error: String| {
        let reason = match &description {
            Some(description) => format!("{error}: {description}"),
            None => error,
        };
        Verdict::Denied(reason.chars().take(MAX_DENIED_CHARS).collect())
    };
    match got_state {
        Some(got) if got != state => Verdict::BadRequest {
            wrong_state: code.is_some() || error.is_some(),
        },
        Some(_) => match (error, code) {
            (Some(error), _) => denied(error),
            (None, Some(code)) => Verdict::Code { code, client_id },
            (None, None) => Verdict::BadRequest { wrong_state: false },
        },
        // OpenRouter leaves the state out when the user denies access.
        None => match error {
            Some(error) => denied(error),
            None => Verdict::BadRequest { wrong_state: false },
        },
    }
}

/// A page whose words are English whatever the app's language is (a path
/// or a method no browser of a sign-in asks for), so it says so.
fn english_page(text: &str) -> String {
    page_html_in(text, "en", false)
}

/// The HTML page for `text` in `language` (a BCP 47 tag; left out when it
/// is empty or not one), right to left where `rtl`.
fn page_html_in(text: &str, language: &str, rtl: bool) -> String {
    let well_formed = !language.is_empty()
        && language.len() <= 35
        && language
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-');
    let lang = if well_formed {
        format!(" lang=\"{language}\"")
    } else {
        String::new()
    };
    let dir = if rtl { " dir=\"rtl\"" } else { "" };
    format!(
        "<!doctype html>\n<html{lang}{dir}><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>DanyWhere</title></head>\
         <body style=\"font-family:-apple-system,system-ui,sans-serif;margin:3em;font-size:1.1em\"><p>{}</p></body></html>\n",
        escape_html(text)
    )
}

fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(c),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::super::{SignInCode, SignInFlow};
    use super::*;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    use std::thread;
    use std::time::Instant;

    const STATE: &str = "state-abc_123";

    struct TestFlow {
        host: CallbackHost,
        path: &'static str,
    }

    impl SignInFlow for TestFlow {
        fn callback(&self) -> CallbackSpec {
            CallbackSpec {
                host: self.host,
                path: self.path,
            }
        }

        fn authorize_url(&self, redirect_uri: &str, state: &str, pkce: &Pkce) -> String {
            format!(
                "https://provider.example/authorize?redirect_uri={redirect_uri}&state={state}&challenge={}",
                pkce.challenge
            )
        }
    }

    fn page() -> CallbackPage {
        CallbackPage {
            success: "Connected <DanyWhere> & ready".to_string(),
            failure: "Sign-in failed".to_string(),
        }
    }

    fn start(host: CallbackHost, path: &'static str) -> PendingSignIn {
        PendingSignIn::start(&TestFlow { host, path }, page()).expect("listener starts")
    }

    fn port_of(redirect_uri: &str) -> u16 {
        reqwest::Url::parse(redirect_uri)
            .expect("redirect uri parses")
            .port()
            .expect("redirect uri has a port")
    }

    /// The `state` the sign-in put into its authorization URL.
    fn state_of(pending: &PendingSignIn) -> String {
        let url = reqwest::Url::parse(pending.auth_url()).expect("auth url parses");
        url.query_pairs()
            .find(|(name, _)| name == "state")
            .map(|(_, value)| value.into_owned())
            .expect("auth url has a state")
    }

    /// Sends one GET as a browser would and returns the status and the body.
    fn browser_get(address: SocketAddr, target: &str) -> std::io::Result<(u16, String)> {
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        write!(
            stream,
            "GET {target} HTTP/1.1\r\nHost: {address}\r\nAccept: text/html\r\n\r\n"
        )?;
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer)?;
        let answer = String::from_utf8_lossy(&answer).into_owned();
        let status = answer
            .split(' ')
            .nth(1)
            .and_then(|code| code.parse().ok())
            .unwrap_or(0);
        let body = answer
            .split_once("\r\n\r\n")
            .map(|(_, body)| body.to_string())
            .unwrap_or_default();
        Ok((status, body))
    }

    fn v4(port: u16) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], port))
    }

    fn v6(port: u16) -> SocketAddr {
        SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, port))
    }

    fn ipv6_loopback_available() -> bool {
        TcpListener::bind(v6(0)).is_ok()
    }

    /// Runs `wait` in a thread of its own, as the app does.
    fn wait_in_thread(
        pending: PendingSignIn,
        timeout: Duration,
    ) -> (
        Arc<AtomicBool>,
        thread::JoinHandle<Result<SignInCode, SignInError>>,
    ) {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let handle = thread::spawn(move || pending.wait(timeout, &flag));
        (cancel, handle)
    }

    // RFC 7636, appendix B.
    #[test]
    fn the_challenge_of_the_rfc_example_verifier_is_the_rfc_example_challenge() {
        let pkce = Pkce::from_verifier("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".to_string());
        assert_eq!(
            pkce.challenge,
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(pkce.verifier, "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
    }

    #[test]
    fn a_new_pair_has_a_valid_verifier_and_its_s256_challenge() {
        let first = Pkce::new().unwrap();
        let second = Pkce::new().unwrap();
        // RFC 7636, 4.1: 43 to 128 unreserved characters.
        assert!(
            (43..=128).contains(&first.verifier.len()),
            "{}",
            first.verifier.len()
        );
        assert!(first
            .verifier
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._~".contains(c)));
        assert_eq!(
            first.challenge,
            Pkce::from_verifier(first.verifier.clone()).challenge
        );
        assert_eq!(first.challenge.len(), 43);
        assert_ne!(first.verifier, second.verifier);
    }

    #[test]
    fn a_state_is_random_and_url_safe() {
        let first = random_state().unwrap();
        let second = random_state().unwrap();
        assert!(first.len() >= 22, "{first}");
        assert!(first
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        assert_ne!(first, second);
    }

    #[test]
    fn the_debug_text_of_a_pair_hides_the_verifier() {
        let pkce = Pkce::from_verifier("verifier-that-must-not-show".to_string());
        assert!(!format!("{pkce:?}").contains("verifier-that-must-not-show"));
    }

    #[test]
    fn a_callback_with_the_right_state_and_a_code_is_the_code() {
        assert_eq!(
            judge("/callback?code=abc&state=state-abc_123", "/callback", STATE),
            Verdict::Code {
                code: "abc".to_string(),
                client_id: None
            }
        );
    }

    #[test]
    fn the_code_is_percent_decoded() {
        assert_eq!(
            judge(
                "/callback?state=state-abc_123&code=a%2Bb%2Fc%3D",
                "/callback",
                STATE
            ),
            Verdict::Code {
                code: "a+b/c=".to_string(),
                client_id: None
            }
        );
    }

    #[test]
    fn a_client_id_in_the_callback_comes_along() {
        assert_eq!(
            judge(
                "/auth/callback?code=abc&scope=openid&state=state-abc_123&client_id=app_new42",
                "/auth/callback",
                STATE
            ),
            Verdict::Code {
                code: "abc".to_string(),
                client_id: Some("app_new42".to_string())
            }
        );
    }

    #[test]
    fn a_callback_with_another_state_is_refused_and_marked() {
        assert_eq!(
            judge("/callback?code=abc&state=other", "/callback", STATE),
            Verdict::BadRequest { wrong_state: true }
        );
    }

    #[test]
    fn a_callback_without_a_code_is_refused() {
        assert_eq!(
            judge("/callback?state=state-abc_123", "/callback", STATE),
            Verdict::BadRequest { wrong_state: false }
        );
        assert_eq!(
            judge("/callback?state=state-abc_123&code=", "/callback", STATE),
            Verdict::BadRequest { wrong_state: false }
        );
    }

    #[test]
    fn a_code_without_a_state_is_refused() {
        assert_eq!(
            judge("/callback?code=abc", "/callback", STATE),
            Verdict::BadRequest { wrong_state: false }
        );
    }

    #[test]
    fn an_error_with_the_right_state_is_a_refusal_with_its_description() {
        assert_eq!(
            judge(
                "/callback?error=access_denied&error_description=The+user+said+no&state=state-abc_123",
                "/callback",
                STATE
            ),
            Verdict::Denied("access_denied: The user said no".to_string())
        );
    }

    // OpenRouter: "It is not returned if the user denies access."
    #[test]
    fn an_error_without_a_state_is_a_refusal() {
        assert_eq!(
            judge("/callback?error=access_denied", "/callback", STATE),
            Verdict::Denied("access_denied".to_string())
        );
    }

    #[test]
    fn an_error_with_another_state_is_refused_and_marked() {
        assert_eq!(
            judge(
                "/callback?error=access_denied&state=other",
                "/callback",
                STATE
            ),
            Verdict::BadRequest { wrong_state: true }
        );
    }

    #[test]
    fn another_path_is_not_found() {
        assert_eq!(judge("/favicon.ico", "/callback", STATE), Verdict::NotFound);
        assert_eq!(
            judge("/other?code=abc&state=state-abc_123", "/callback", STATE),
            Verdict::NotFound
        );
        assert_eq!(
            judge("/?code=abc&state=state-abc_123", "/callback", STATE),
            Verdict::NotFound
        );
    }

    #[test]
    fn the_page_escapes_its_text_and_declares_utf8() {
        let html = page_html_in("Verbunden <script>&\"'", "", false);
        assert!(
            html.contains("Verbunden &lt;script&gt;&amp;&quot;&#39;"),
            "{html}"
        );
        assert!(!html.contains("<script>"), "{html}");
        assert!(
            html.to_ascii_lowercase().contains("charset=\"utf-8\""),
            "{html}"
        );
    }

    #[test]
    fn the_error_texts_say_what_happened() {
        assert_eq!(SignInError::Cancelled.to_string(), "sign-in cancelled");
        assert_eq!(SignInError::TimedOut.to_string(), "sign-in timed out");
        assert_eq!(
            SignInError::Denied("access_denied".to_string()).to_string(),
            "sign-in denied: access_denied"
        );
        assert_eq!(
            SignInError::StateMismatch.to_string(),
            "sign-in callback had the wrong state"
        );
        assert_eq!(
            SignInError::Io("boom".to_string()).to_string(),
            "sign-in listener failed: boom"
        );
    }

    #[test]
    fn the_authorization_url_comes_from_the_flow_with_the_listener_state_and_challenge() {
        let pending = start(CallbackHost::Ip127, "/auth/callback");
        let url = reqwest::Url::parse(pending.auth_url()).unwrap();
        let pairs: std::collections::HashMap<String, String> = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        assert_eq!(pairs["redirect_uri"], pending.redirect_uri());
        assert_eq!(pairs["state"].len(), random_state().unwrap().len());
        assert_eq!(pairs["challenge"].len(), 43);
        assert_eq!(
            pairs["challenge"],
            Pkce::from_verifier(pending.pkce.verifier.clone()).challenge
        );
    }

    #[test]
    fn localhost_names_localhost_and_answers_on_both_loopback_addresses() {
        let pending = start(CallbackHost::Localhost, "/callback");
        let redirect = pending.redirect_uri().to_string();
        let port = port_of(&redirect);
        assert_eq!(redirect, format!("http://localhost:{port}/callback"));
        let (cancel, handle) = wait_in_thread(pending, Duration::from_secs(10));
        let (status, _) = browser_get(v4(port), "/favicon.ico").expect("127.0.0.1 answers");
        assert_eq!(status, 404);
        if ipv6_loopback_available() {
            let (status, _) = browser_get(v6(port), "/favicon.ico").expect("::1 answers");
            assert_eq!(status, 404);
        }
        cancel.store(true, Ordering::SeqCst);
        assert_eq!(handle.join().unwrap().unwrap_err(), SignInError::Cancelled);
    }

    #[test]
    fn ip127_names_127_0_0_1_and_binds_only_ipv4() {
        let pending = start(CallbackHost::Ip127, "/auth/callback");
        let redirect = pending.redirect_uri().to_string();
        let port = port_of(&redirect);
        assert_eq!(redirect, format!("http://127.0.0.1:{port}/auth/callback"));
        assert!(TcpStream::connect_timeout(&v4(port), Duration::from_secs(2)).is_ok());
        if ipv6_loopback_available() {
            assert!(
                TcpStream::connect_timeout(&v6(port), Duration::from_secs(2)).is_err(),
                "::1 must not answer"
            );
        }
    }

    #[test]
    fn the_right_callback_ends_the_wait_with_the_code_and_shows_the_success_page() {
        let pending = start(CallbackHost::Localhost, "/callback");
        let port = port_of(pending.redirect_uri());
        let redirect = pending.redirect_uri().to_string();
        let verifier = pending.pkce.verifier.clone();
        let state = state_of(&pending);
        let (_cancel, handle) = wait_in_thread(pending, Duration::from_secs(10));

        let (status, body) =
            browser_get(v4(port), &format!("/callback?code=the-code&state={state}")).unwrap();
        assert_eq!(status, 200);
        assert!(
            body.contains("Connected &lt;DanyWhere&gt; &amp; ready"),
            "{body}"
        );

        let code = handle.join().unwrap().expect("a code");
        assert_eq!(code.code, "the-code");
        assert_eq!(code.redirect_uri, redirect);
        assert_eq!(code.verifier, verifier);
        assert_eq!(code.client_id, None);
    }

    #[test]
    fn a_client_id_of_the_callback_reaches_the_code() {
        let pending = start(CallbackHost::Ip127, "/auth/callback");
        let port = port_of(pending.redirect_uri());
        let state = state_of(&pending);
        let (_cancel, handle) = wait_in_thread(pending, Duration::from_secs(10));
        let (status, _) = browser_get(
            v4(port),
            &format!("/auth/callback?code=c1&scope=openid+email&state={state}&client_id=app_X1"),
        )
        .unwrap();
        assert_eq!(status, 200);
        let code = handle.join().unwrap().expect("a code");
        assert_eq!(code.client_id.as_deref(), Some("app_X1"));
    }

    #[test]
    fn the_english_pages_for_a_missing_path_and_a_wrong_method_say_they_are_english() {
        // Their words are English whatever the app's language is, written
        // right to left or not.
        let pending = start(CallbackHost::Localhost, "/callback").in_language("ar", true);
        let port = port_of(pending.redirect_uri());
        let (_cancel, handle) = wait_in_thread(pending, Duration::from_secs(10));

        let (status, body) = browser_get(v4(port), "/elsewhere").unwrap();
        assert_eq!(status, 404);
        assert!(body.contains("<html lang=\"en\">"), "{body}");

        let mut stream = TcpStream::connect(v4(port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        write!(stream, "POST /callback HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.contains("405"), "{answer}");
        assert!(answer.contains("<html lang=\"en\">"), "{answer}");
        assert!(!handle.is_finished());
    }

    #[test]
    fn wrong_requests_are_answered_and_do_not_end_the_wait() {
        let pending = start(CallbackHost::Localhost, "/callback");
        let port = port_of(pending.redirect_uri());
        let state = state_of(&pending);
        let (_cancel, handle) = wait_in_thread(pending, Duration::from_secs(10));

        let (status, body) = browser_get(v4(port), "/callback?code=x&state=wrong").unwrap();
        assert_eq!(status, 400);
        assert!(body.contains("Sign-in failed"), "{body}");
        let (status, _) = browser_get(v4(port), &format!("/callback?state={state}")).unwrap();
        assert_eq!(status, 400);
        let (status, _) =
            browser_get(v4(port), &format!("/elsewhere?code=x&state={state}")).unwrap();
        assert_eq!(status, 404);
        assert!(!handle.is_finished(), "the wait must go on");

        let (status, _) =
            browser_get(v4(port), &format!("/callback?code=real&state={state}")).unwrap();
        assert_eq!(status, 200);
        assert_eq!(handle.join().unwrap().unwrap().code, "real");
    }

    #[test]
    fn an_error_with_the_right_state_ends_the_wait_as_denied() {
        let pending = start(CallbackHost::Localhost, "/callback");
        let port = port_of(pending.redirect_uri());
        let state = state_of(&pending);
        let (_cancel, handle) = wait_in_thread(pending, Duration::from_secs(10));
        let (status, body) = browser_get(
            v4(port),
            &format!("/callback?error=access_denied&state={state}"),
        )
        .unwrap();
        assert_eq!(status, 200);
        assert!(body.contains("Sign-in failed"), "{body}");
        assert_eq!(
            handle.join().unwrap().unwrap_err(),
            SignInError::Denied("access_denied".to_string())
        );
    }

    #[test]
    fn the_listener_closes_after_the_first_valid_callback() {
        let pending = start(CallbackHost::Localhost, "/callback");
        let port = port_of(pending.redirect_uri());
        let state = state_of(&pending);
        let (_cancel, handle) = wait_in_thread(pending, Duration::from_secs(10));
        let target = format!("/callback?code=first&state={state}");
        assert_eq!(browser_get(v4(port), &target).unwrap().0, 200);
        assert_eq!(handle.join().unwrap().unwrap().code, "first");
        assert!(
            browser_get(v4(port), &format!("/callback?code=second&state={state}")).is_err(),
            "a second callback must find nobody listening"
        );
    }

    #[test]
    fn an_idle_connection_does_not_hold_up_the_callback() {
        let pending = start(CallbackHost::Localhost, "/callback");
        let port = port_of(pending.redirect_uri());
        let state = state_of(&pending);
        let (_cancel, handle) = wait_in_thread(pending, Duration::from_secs(10));
        // A browser's speculative connection that never sends a request.
        let _idle = TcpStream::connect(v4(port)).unwrap();
        let started = Instant::now();
        let (status, _) =
            browser_get(v4(port), &format!("/callback?code=c&state={state}")).unwrap();
        assert_eq!(status, 200);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(handle.join().unwrap().unwrap().code, "c");
    }

    #[test]
    fn cancelling_ends_the_wait() {
        let pending = start(CallbackHost::Localhost, "/callback");
        let (cancel, handle) = wait_in_thread(pending, Duration::from_secs(30));
        thread::sleep(Duration::from_millis(100));
        let started = Instant::now();
        cancel.store(true, Ordering::SeqCst);
        assert_eq!(handle.join().unwrap().unwrap_err(), SignInError::Cancelled);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn the_wait_ends_at_its_time_limit() {
        let pending = start(CallbackHost::Localhost, "/callback");
        let started = Instant::now();
        let (_cancel, handle) = wait_in_thread(pending, Duration::from_millis(300));
        assert_eq!(handle.join().unwrap().unwrap_err(), SignInError::TimedOut);
        let elapsed = started.elapsed();
        assert!(elapsed >= Duration::from_millis(300), "{elapsed:?}");
        assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
    }

    #[test]
    fn a_wrong_state_before_the_time_limit_is_reported_as_such() {
        let pending = start(CallbackHost::Localhost, "/callback");
        let port = port_of(pending.redirect_uri());
        let (_cancel, handle) = wait_in_thread(pending, Duration::from_millis(800));
        assert_eq!(
            browser_get(v4(port), "/callback?code=x&state=stale")
                .unwrap()
                .0,
            400
        );
        assert_eq!(
            handle.join().unwrap().unwrap_err(),
            SignInError::StateMismatch
        );
    }

    #[test]
    fn the_debug_text_of_a_pending_sign_in_hides_the_verifier_and_the_state() {
        let pending = start(CallbackHost::Localhost, "/callback");
        let text = format!("{pending:?}");
        assert!(!text.contains(&pending.pkce.verifier), "{text}");
        assert!(!text.contains(&pending.state), "{text}");
    }
}

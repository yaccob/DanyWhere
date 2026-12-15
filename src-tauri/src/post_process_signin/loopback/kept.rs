//! The ports of sign-in tries that are over. A browser tab of an earlier
//! try, or one reloaded after the sign-in, still calls back on its try's
//! port; without a listener there it shows the browser's own "refused to
//! connect", which reads as if DanyWhere were broken. [`KeptPorts`] keeps
//! such a port bound for [`KEPT_FOR`] and answers every request on it with
//! one page that says what holds ([`TryEnded`]).
//!
//! A kept port reads only the request's head, to answer it, and never looks
//! into it: it takes no code, hands nothing on and changes nothing; only the
//! newest try's own wait does. The page carries no code, state or address,
//! and the log only says that an old page was answered.

use super::{page_html_in, read_head, respond, CONNECTION_TIMEOUT, POLL_INTERVAL};
use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

/// How long the port of a try that is over keeps answering: about as long
/// as a person comes back to a tab they left, and OpenRouter's codes last.
pub const KEPT_FOR: Duration = Duration::from_secs(10 * 60);

/// The most ports kept at once, per runner of sign-ins; the oldest goes
/// first. A person tries a sign-in a few times at most.
pub const MAX_KEPT: usize = 4;

/// Where the time of the kept ports comes from: the system's in the app, a
/// test's own in tests.
pub trait Clock: Send + Sync + 'static {
    fn now(&self) -> Instant;
}

/// The system's monotonic clock.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// How a try ended, as a tab of it hears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TryEnded {
    /// A newer try took its place.
    Replaced,
    /// It signed the person in.
    SignedIn,
    /// It was cancelled, ran out of time or failed.
    Ended,
}

/// What a tab of a try that is over is told, in the app's language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OldTabTexts {
    /// "This page belongs to an earlier try. Go on in the newer tab."
    pub replaced: String,
    /// "You are signed in already. You can close this window."
    pub signed_in: String,
    /// "This sign-in has ended. Start it again in DanyWhere."
    pub ended: String,
    /// The app's language, a BCP 47 tag (`de`, `zh-TW`).
    pub language: String,
    /// Whether the language is written right to left.
    pub rtl: bool,
}

impl OldTabTexts {
    fn page(&self, ended: TryEnded) -> String {
        let text = match ended {
            TryEnded::Replaced => &self.replaced,
            TryEnded::SignedIn => &self.signed_in,
            TryEnded::Ended => &self.ended,
        };
        page_html_in(text, &self.language, self.rtl)
    }
}

/// A try's listeners after its wait: still bound to the try's port, and
/// answering nobody until [`KeptPorts::keep`] takes them. Dropping it closes
/// the port.
pub struct Leftover {
    listeners: Vec<TcpListener>,
}

impl Leftover {
    pub(super) fn new(listeners: Vec<TcpListener>) -> Leftover {
        Leftover { listeners }
    }

    /// The addresses the port is bound to.
    #[cfg(test)]
    pub fn addresses(&self) -> Vec<std::net::SocketAddr> {
        self.listeners
            .iter()
            .filter_map(|listener| listener.local_addr().ok())
            .collect()
    }
}

/// The kept ports of one runner of sign-ins, at most [`MAX_KEPT`], each for
/// [`KEPT_FOR`]. One thread answers them while there are any; dropping the
/// last clone closes them all.
#[derive(Clone)]
pub struct KeptPorts {
    shared: Arc<Shared>,
}

struct Shared {
    clock: Arc<dyn Clock>,
    list: Mutex<List>,
}

#[derive(Default)]
struct List {
    kept: VecDeque<Kept>,
    /// The thread that answers is running.
    serving: bool,
}

struct Kept {
    listeners: Vec<TcpListener>,
    until: Instant,
    page: Arc<str>,
}

impl Default for KeptPorts {
    fn default() -> Self {
        KeptPorts::with_clock(Arc::new(SystemClock))
    }
}

impl std::fmt::Debug for KeptPorts {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("KeptPorts")
            .field("kept", &self.shared.lock().kept.len())
            .finish()
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, List> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl List {
    /// Closes the ports whose time is over.
    fn close_ended(&mut self, now: Instant) {
        self.kept.retain(|kept| now < kept.until);
    }
}

impl KeptPorts {
    /// Kept ports on `clock`'s time.
    pub fn with_clock(clock: Arc<dyn Clock>) -> KeptPorts {
        KeptPorts {
            shared: Arc::new(Shared {
                clock,
                list: Mutex::new(List::default()),
            }),
        }
    }

    /// Keeps `leftover`'s port for [`KEPT_FOR`], answering every request on
    /// it with `texts`' page for `ended`. Past [`MAX_KEPT`] the oldest port
    /// closes. Where the port can't be answered, it closes as before.
    pub fn keep(&self, leftover: Leftover, ended: TryEnded, texts: &OldTabTexts) {
        if leftover.listeners.is_empty() {
            return;
        }
        for listener in &leftover.listeners {
            if let Err(error) = listener.set_nonblocking(true) {
                log::warn!("Cannot keep the port of an earlier sign-in: {error}");
                return;
            }
        }
        let now = self.shared.clock.now();
        let mut list = self.shared.lock();
        list.close_ended(now);
        list.kept.push_back(Kept {
            listeners: leftover.listeners,
            until: now + KEPT_FOR,
            page: Arc::from(texts.page(ended)),
        });
        while list.kept.len() > MAX_KEPT {
            list.kept.pop_front();
        }
        if list.serving {
            return;
        }
        let shared = Arc::downgrade(&self.shared);
        let spawned = thread::Builder::new()
            .name("sign-in-old-tabs".to_string())
            .spawn(move || serve(shared));
        match spawned {
            Ok(_) => list.serving = true,
            Err(error) => {
                log::warn!("Cannot answer the pages of earlier sign-ins: {error}");
                list.kept.clear();
            }
        }
    }

    /// Closes the ports whose time is over now; the thread that answers
    /// does so on its own as well.
    #[cfg(test)]
    pub fn close_ended(&self) {
        let now = self.shared.clock.now();
        self.shared.lock().close_ended(now);
    }

    /// How many ports are kept.
    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.shared.lock().kept.len()
    }
}

/// Answers the kept ports until none is left or the [`KeptPorts`] are gone.
fn serve(shared: Weak<Shared>) {
    loop {
        {
            let Some(shared) = shared.upgrade() else {
                return;
            };
            let now = shared.clock.now();
            let mut list = shared.lock();
            list.close_ended(now);
            if list.kept.is_empty() {
                list.serving = false;
                return;
            }
            for kept in &list.kept {
                for listener in &kept.listeners {
                    accept_all(listener, &kept.page);
                }
            }
        }
        thread::sleep(POLL_INTERVAL);
    }
}

/// Answers every connection waiting on `listener` with `page`, each in a
/// thread of its own.
fn accept_all(listener: &TcpListener, page: &Arc<str>) {
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                let page = page.clone();
                let _ = thread::Builder::new()
                    .name("sign-in-old-tab".to_string())
                    .spawn(move || answer(stream, &page));
            }
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::Interrupted
                        | ErrorKind::ConnectionAborted
                        | ErrorKind::ConnectionReset
                ) => {}
            // WouldBlock: nobody waits. Anything else: tried again next time.
            Err(_) => return,
        }
    }
}

/// Reads the request's head without looking into it and answers with
/// `page`.
fn answer(mut stream: TcpStream, page: &str) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(CONNECTION_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CONNECTION_TIMEOUT));
    let head = read_head(&mut stream);
    if head.is_empty() {
        // A browser's speculative connection that sent nothing.
        return;
    }
    drop(head);
    respond(&mut stream, "200 OK", page);
    log::info!("Answered the page of an earlier sign-in");
}

#[cfg(test)]
mod tests;

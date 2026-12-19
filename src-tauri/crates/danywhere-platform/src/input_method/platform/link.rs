//! DanyWhere: the link to the input method (PROTOCOL.md, "The link"): a Unix
//! domain stream socket the app listens on and the input method connects
//! to. Every connection's peer is checked before anything is read or
//! written; one connection at a time, a new verified one replaces the old.

use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::net::Shutdown;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::messages::{parse_line, to_line, CatchKey, FromInputMethod, ToInputMethod};

/// How long one message to the input method may take to go out, in all.
const WRITE_TIMEOUT: Duration = Duration::from_secs(1);
/// How often the listening thread looks up from waiting for a connection.
const POLL: Duration = Duration::from_millis(250);

/// Checks the process at the other end of a new connection.
pub trait PeerCheck: Send + Sync {
    /// `Ok` lets the connection in; `Err` says why not (for the log).
    fn verify(&self, stream: &UnixStream) -> Result<(), String>;
}

/// What the input method said in its `hello`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
    pub version: String,
    pub pid: Option<i32>,
}

/// The input method's answer to an `insert`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertAnswer {
    /// Inserted into `client`'s text field.
    Inserted { client: Option<String> },
    /// No text field has the input method.
    NoClient,
    /// Another failure, with the input method's reason.
    Error(String),
}

/// How the hold of a caught key ended (`held`, PROTOCOL.md stage 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeldAnswer {
    /// The text went into `client`'s field and the key went through.
    Released { client: Option<String> },
    /// The text didn't go in; the key was swallowed.
    InsertFailed(String),
    /// The hold ran out before the text came; the key was swallowed.
    TimedOut,
    /// No key was held for the release (too late, or unknown).
    NotHeld,
}

impl HeldAnswer {
    fn of(outcome: &str, client: Option<String>, reason: Option<String>) -> Self {
        match outcome {
            "released" => HeldAnswer::Released { client },
            "insert_failed" => HeldAnswer::InsertFailed(reason.unwrap_or_else(|| "error".into())),
            "timed_out" => HeldAnswer::TimedOut,
            _ => HeldAnswer::NotHeld,
        }
    }
}

/// Whom the link tells of a caught key and of a text field that came or
/// went ([`ImLink::when_keys_come`]).
pub struct Listeners {
    pub caught: Box<dyn Fn(CatchKey) + Send + Sync>,
    pub field: Box<dyn Fn() + Send + Sync>,
}

/// What a message from the input method has the link tell its listeners.
enum Told {
    Caught(CatchKey),
    Field,
}

/// Why a message could not go over the link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkError {
    /// No input method is connected.
    NotConnected,
    /// No answer in time.
    Timeout,
    /// The connection broke or was replaced before the answer came.
    Disconnected,
    /// Writing failed.
    Io(String),
}

/// The link as [`super::app::AppInputMethod`] uses it (a fake in its tests).
pub trait ImLink: Send + Sync {
    /// A verified input method is connected.
    fn connected(&self) -> bool;
    /// Waits up to `timeout` for a connection; whether there is one.
    fn wait_connected(&self, timeout: Duration) -> bool;
    /// Waits up to `timeout` for the connection to end; whether it did.
    fn wait_disconnected(&self, timeout: Duration) -> bool;
    /// The application whose text field has the input method, if any.
    fn active_client(&self) -> Option<String>;
    /// Waits up to `timeout` for a text field to have the input method.
    fn wait_active(&self, timeout: Duration) -> bool;
    /// Waits up to `timeout` for a text field of an application other than
    /// `own` (DanyWhere itself) to have the input method.
    fn wait_active_other_than(&self, own: &str, timeout: Duration) -> bool;
    /// The keyboard layout for typing (`layout`), sent now and to every
    /// later connection.
    fn set_layout(&self, source: Option<String>);
    /// The source to go back to if the link breaks (`restore`), sent now and
    /// to every later connection.
    fn set_restore(&self, source: Option<String>);
    /// Sends `insert` and waits up to `timeout` for its `inserted`.
    fn insert(&self, text: &str, timeout: Duration) -> Result<InsertAnswer, LinkError>;
    /// Asks the input method to quit; whether the message went out.
    fn quit(&self) -> bool;
    /// Stage 2: sends `catch` for `keys` (an empty list disarms); nothing
    /// while the same keys are armed. A key caught before stays caught
    /// for its text.
    fn catch(&self, keys: &[CatchKey], hold_ms: u64) {
        let _ = (keys, hold_ms);
    }
    /// Stage 2: whether a key is caught and not yet released.
    fn holds_a_key(&self) -> bool {
        false
    }
    /// Stage 2: the id of the `catch` armed now, if any.
    fn armed(&self) -> Option<u64> {
        None
    }
    /// Stage 2: the id of the `catch` whose key is caught and not yet
    /// released, if any.
    fn caught(&self) -> Option<u64> {
        None
    }
    /// Stage 2: for the key of `catch`, caught and not yet released, sends
    /// `release` with `text` and waits up to `timeout` for its `held`; an
    /// answer that came before (the hold ran out) without sending. `None`
    /// when no key of that catch is caught (none, or another catch's): the
    /// text goes in with `insert`, and another catch's key stays caught.
    fn release(
        &self,
        catch: u64,
        text: &str,
        timeout: Duration,
    ) -> Option<Result<HeldAnswer, LinkError>> {
        let _ = (catch, text, timeout);
        None
    }
    /// Whom to tell of caught keys and text fields; set once.
    fn when_keys_come(&self, listeners: Listeners) {
        let _ = listeners;
    }
}

/// Writes all of `bytes` within `limit`, counted for the whole message.
/// A socket's own write timeout bounds only each wait for room inside one
/// call, so a reader that takes a little now and then keeps a blocking call
/// of a large message going until it is through, and the link's lock with
/// it; and macOS doesn't honour `MSG_DONTWAIT` on a Unix stream socket's
/// send (measured, 2026-12-19: the call blocked 79 s for 4 MiB). So each
/// call waits for room with `poll`, for the time that is left, and then
/// writes at most the socket's low-water mark: `poll` says room only where
/// that much fits, so the call goes through without waiting. The write
/// timeout stays a backstop for the time that is left.
fn write_within(stream: &UnixStream, mut bytes: &[u8], limit: Duration) -> io::Result<()> {
    let deadline = Instant::now() + limit;
    let piece = low_water_mark(stream);
    let timed_out = || io::Error::new(io::ErrorKind::TimedOut, "the message didn't go out in time");
    while !bytes.is_empty() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || !writable(stream, left)? {
            return Err(timed_out());
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(timed_out());
        }
        stream.set_write_timeout(Some(left))?;
        match io::Write::write(&mut &*stream, &bytes[..bytes.len().min(piece)]) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => bytes = &bytes[n..],
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::Interrupted
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                ) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// How many bytes `poll`'s room on `stream` guarantees to fit
/// (`SO_SNDLOWAT`; 2048 on macOS), at least one; 2048 where it can't be read.
fn low_water_mark(stream: &UnixStream) -> usize {
    let mut value: libc::c_int = 0;
    let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: a valid socket, and a c_int with its length for the answer.
    let read = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_SNDLOWAT,
            (&mut value as *mut libc::c_int).cast(),
            &mut len,
        )
    };
    if read != 0 {
        return 2048;
    }
    usize::try_from(value).unwrap_or(1).max(1)
}

/// Waits up to `timeout` for room to write on `stream`; whether there is
/// some (an error or a hang-up counts, so that the next send says which).
fn writable(stream: &UnixStream, timeout: Duration) -> io::Result<bool> {
    let mut poll = libc::pollfd {
        fd: stream.as_raw_fd(),
        events: libc::POLLOUT,
        revents: 0,
    };
    // Rounded up, so a wait under a millisecond isn't no wait at all.
    let millis = timeout.as_nanos().div_ceil(1_000_000);
    let millis = libc::c_int::try_from(millis).unwrap_or(libc::c_int::MAX);
    // SAFETY: one valid pollfd for the duration of the call.
    match unsafe { libc::poll(&mut poll, 1, millis) } {
        ready if ready > 0 => Ok(true),
        0 => Ok(false),
        _ => {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                Ok(true)
            } else {
                Err(e)
            }
        }
    }
}

/// What the link knows, shared by its threads.
#[derive(Default)]
struct State {
    /// The verified connection, if any.
    connection: Option<UnixStream>,
    /// Counts connections, so a replaced one's reader leaves the state alone.
    generation: u64,
    hello: Option<Hello>,
    active: Option<String>,
    /// Inserts waiting for their answer, by request id.
    pending: HashMap<u64, Option<InsertAnswer>>,
    next_id: u64,
    /// The standing `layout` and `restore`, sent to every new connection.
    layout: Option<String>,
    restore: Option<String>,
    /// Stage 2: the id and keys of the `catch` sent last, while it is
    /// armed.
    armed: Option<(u64, Vec<CatchKey>)>,
    /// Stage 2: the id of a key the input method caught, until its text is
    /// released ([`ImLink::release`]) or a new `catch` goes out.
    caught: Option<u64>,
    /// Stage 2: how the holds ended, by id, until a release takes it.
    held: HashMap<u64, HeldAnswer>,
    /// How long one message may take to go out ([`WRITE_TIMEOUT`]).
    write_limit: Duration,
}

impl State {
    /// Sends one message. A write that fails or doesn't go out within
    /// [`WRITE_TIMEOUT`], counted for the whole message ([`write_within`]),
    /// may have left part of a line on the socket, which would run into
    /// the next message: the connection is closed then (the
    /// input method connects again). Callers wake the waiters
    /// ([`Shared::changed`]) after a failure.
    fn write(&mut self, message: &ToInputMethod) -> Result<(), LinkError> {
        let Some(stream) = self.connection.as_ref() else {
            return Err(LinkError::NotConnected);
        };
        if let Err(e) = write_within(stream, to_line(message).as_bytes(), self.write_limit) {
            log::warn!("Input method link: sending failed ({e}); closing the connection");
            self.disconnect();
            return Err(LinkError::Io(e.to_string()));
        }
        Ok(())
    }

    /// Sends a standing message if connected; whether a failed write closed
    /// the connection.
    fn write_if_connected(&mut self, message: &ToInputMethod) -> bool {
        self.connection.is_some() && matches!(self.write(message), Err(LinkError::Io(_)))
    }

    fn apply(&mut self, message: FromInputMethod) -> Option<Told> {
        match message {
            FromInputMethod::Hello { version, pid } => {
                log::info!("Input method link: hello from version {version}, pid {pid:?}");
                self.hello = Some(Hello { version, pid });
            }
            FromInputMethod::Active { client } => {
                let client = client.unwrap_or_default();
                log::debug!("Input method link: active in {client}");
                self.active = Some(client);
                return Some(Told::Field);
            }
            FromInputMethod::Inactive { client } => {
                let client = client.unwrap_or_default();
                log::debug!("Input method link: inactive in {client}");
                if self.active.as_deref() == Some(client.as_str()) {
                    self.active = None;
                    return Some(Told::Field);
                }
            }
            FromInputMethod::Inserted {
                id,
                ok,
                client,
                reason,
            } => {
                let answer = if ok {
                    InsertAnswer::Inserted { client }
                } else if reason.as_deref() == Some("no_client") {
                    InsertAnswer::NoClient
                } else {
                    InsertAnswer::Error(reason.unwrap_or_else(|| "error".into()))
                };
                match self.pending.get_mut(&id) {
                    Some(slot) => *slot = Some(answer),
                    None => log::debug!("Input method link: a late answer to #{id}"),
                }
            }
            FromInputMethod::Caught { id, code, mods } => {
                let key = CatchKey { code, mods };
                // Caught for an older catch while the key is still armed:
                // the shortcuts passed and armed anew meanwhile, and the
                // press is the end's all the same.
                let taken = self
                    .armed
                    .as_ref()
                    .is_some_and(|(armed, keys)| *armed == id || keys.contains(&key));
                if !taken {
                    // Disarmed meanwhile (the recording ended): the input
                    // method holds the key until it hears back, so it hears
                    // at once that the key goes through, without a text.
                    log::debug!(
                        "Input method link: caught #{id}, which is no longer armed; letting it through"
                    );
                    let _ = self.write(&ToInputMethod::Release {
                        id,
                        text: String::new(),
                    });
                    return None;
                }
                log::debug!("Input method link: caught #{id} (key {code}, modifiers {mods})");
                self.armed = None;
                // A key caught before and never released was swallowed
                // when its hold ran out.
                self.held.clear();
                self.caught = Some(id);
                return Some(Told::Caught(key));
            }
            FromInputMethod::Held {
                id,
                outcome,
                client,
                reason,
            } => {
                let answer = HeldAnswer::of(&outcome, client, reason);
                log::debug!("Input method link: hold #{id} ended: {answer:?}");
                self.held.insert(id, answer);
            }
            FromInputMethod::Unknown => {
                log::debug!("Input method link: ignored a message of an unknown type");
            }
        }
        None
    }

    /// The connection ended: forget what belonged to it.
    fn disconnect(&mut self) {
        if let Some(stream) = self.connection.take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        self.hello = None;
        self.active = None;
        // The input method disarms with the link; a key it still holds is
        // swallowed when its hold runs out, and the text goes in with
        // `insert`.
        self.armed = None;
        self.caught = None;
        self.held.clear();
    }
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    stop: AtomicBool,
    listeners: Mutex<Option<Arc<Listeners>>>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells the listeners, with no lock of the link held.
    fn tell(&self, told: Told) {
        let listeners = self
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let Some(listeners) = listeners else {
            return;
        };
        match told {
            Told::Caught(key) => (listeners.caught)(key),
            Told::Field => (listeners.field)(),
        }
    }

    /// Waits up to `timeout` until `done`; the state and whether it came.
    fn wait_until(
        &self,
        timeout: Duration,
        mut done: impl FnMut(&State) -> bool,
    ) -> (MutexGuard<'_, State>, bool) {
        let deadline = Instant::now() + timeout;
        let mut state = self.lock();
        loop {
            if done(&state) {
                return (state, true);
            }
            let now = Instant::now();
            if now >= deadline {
                return (state, false);
            }
            state = self
                .changed
                .wait_timeout(state, deadline - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// The app's end of the link: the listening socket and the one connection.
pub struct Link {
    #[cfg_attr(not(test), allow(dead_code))]
    path: PathBuf,
    shared: Arc<Shared>,
}

impl Link {
    /// Listens on `path` on threads of its own, checking every `recheck`
    /// that the socket file is still there (binding again if not). A failed
    /// bind is logged and tried again at the next check.
    pub fn start(path: PathBuf, peer_check: Arc<dyn PeerCheck>, recheck: Duration) -> Arc<Link> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                next_id: 1,
                write_limit: WRITE_TIMEOUT,
                ..State::default()
            }),
            changed: Condvar::new(),
            stop: AtomicBool::new(false),
            listeners: Mutex::new(None),
        });
        let bound = match bind(&path) {
            Ok(bound) => {
                log::info!("Input method link: listening at {}", path.display());
                Some(bound)
            }
            Err(e) => {
                log::warn!(
                    "Input method link: can't listen at {}: {e}; trying again later",
                    path.display()
                );
                None
            }
        };
        let server = Server {
            path: path.clone(),
            shared: shared.clone(),
            peer_check,
            recheck,
            last_refusal: None,
        };
        if let Err(e) = std::thread::Builder::new()
            .name("input-method-link".into())
            .spawn(move || server.run(bound))
        {
            log::error!("Input method link: no thread to listen on: {e}");
        }
        Arc::new(Link { path, shared })
    }

    /// The socket's path.
    #[cfg(test)]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What the connected input method said in its `hello`.
    #[cfg(test)]
    pub fn hello(&self) -> Option<Hello> {
        self.shared.lock().hello.clone()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.lock().disconnect();
        self.shared.changed.notify_all();
    }
}

impl ImLink for Link {
    fn connected(&self) -> bool {
        self.shared.lock().connection.is_some()
    }

    fn wait_connected(&self, timeout: Duration) -> bool {
        self.shared
            .wait_until(timeout, |state| state.connection.is_some())
            .1
    }

    fn wait_disconnected(&self, timeout: Duration) -> bool {
        self.shared
            .wait_until(timeout, |state| state.connection.is_none())
            .1
    }

    fn active_client(&self) -> Option<String> {
        self.shared.lock().active.clone()
    }

    fn wait_active(&self, timeout: Duration) -> bool {
        self.shared
            .wait_until(timeout, |state| {
                state.connection.is_some() && state.active.is_some()
            })
            .1
    }

    fn wait_active_other_than(&self, own: &str, timeout: Duration) -> bool {
        self.shared
            .wait_until(timeout, |state| {
                state.connection.is_some()
                    && state.active.as_deref().is_some_and(|client| client != own)
            })
            .1
    }

    fn set_layout(&self, source: Option<String>) {
        let mut state = self.shared.lock();
        state.layout = source.clone();
        if state.write_if_connected(&ToInputMethod::Layout { source }) {
            self.shared.changed.notify_all();
        }
    }

    fn set_restore(&self, source: Option<String>) {
        let mut state = self.shared.lock();
        state.restore = source.clone();
        if state.write_if_connected(&ToInputMethod::Restore { source }) {
            self.shared.changed.notify_all();
        }
    }

    fn insert(&self, text: &str, timeout: Duration) -> Result<InsertAnswer, LinkError> {
        let (id, generation) = {
            let mut state = self.shared.lock();
            if state.connection.is_none() {
                return Err(LinkError::NotConnected);
            }
            let id = state.next_id;
            state.next_id += 1;
            if let Err(e) = state.write(&ToInputMethod::Insert {
                id,
                text: text.to_string(),
            }) {
                self.shared.changed.notify_all();
                return Err(e);
            }
            state.pending.insert(id, None);
            (id, state.generation)
        };
        log::debug!(
            "Input method link: insert #{id} ({} characters)",
            text.chars().count()
        );
        let (mut state, _) = self.shared.wait_until(timeout, |state| {
            state.generation != generation
                || state.connection.is_none()
                || matches!(state.pending.get(&id), Some(Some(_)))
        });
        match state.pending.remove(&id).flatten() {
            Some(answer) => Ok(answer),
            None if state.generation != generation || state.connection.is_none() => {
                Err(LinkError::Disconnected)
            }
            None => Err(LinkError::Timeout),
        }
    }

    fn quit(&self) -> bool {
        let mut state = self.shared.lock();
        if state.connection.is_none() {
            return false;
        }
        let sent = state.write(&ToInputMethod::Quit).is_ok();
        if !sent {
            self.shared.changed.notify_all();
        }
        sent
    }

    fn catch(&self, keys: &[CatchKey], hold_ms: u64) {
        let mut state = self.shared.lock();
        if state.connection.is_none() {
            state.armed = None;
            return;
        }
        let id = match (keys.is_empty(), &state.armed) {
            (false, Some((_, armed))) if armed.as_slice() == keys => return,
            // Disarms the catch that is armed; nothing when none is.
            (true, Some((id, _))) => *id,
            (true, None) => return,
            (false, _) => {
                let id = state.next_id;
                state.next_id += 1;
                id
            }
        };
        let message = ToInputMethod::Catch {
            id,
            keys: keys.to_vec(),
            hold_ms: (!keys.is_empty()).then_some(hold_ms),
        };
        state.armed = (!keys.is_empty()).then(|| (id, keys.to_vec()));
        if state.write(&message).is_err() {
            state.armed = None;
            self.shared.changed.notify_all();
            return;
        }
        log::debug!("Input method link: catch #{id} for {} key(s)", keys.len());
    }

    fn holds_a_key(&self) -> bool {
        self.shared.lock().caught.is_some()
    }

    fn armed(&self) -> Option<u64> {
        self.shared.lock().armed.as_ref().map(|(id, _)| *id)
    }

    fn caught(&self) -> Option<u64> {
        self.shared.lock().caught
    }

    fn release(
        &self,
        catch: u64,
        text: &str,
        timeout: Duration,
    ) -> Option<Result<HeldAnswer, LinkError>> {
        let (id, generation) = {
            let mut state = self.shared.lock();
            if state.caught != Some(catch) {
                return None;
            }
            let id = state.caught.take()?;
            // The hold ran out before the text came: nothing to send.
            if let Some(answer) = state.held.remove(&id) {
                return Some(Ok(answer));
            }
            if state.connection.is_none() {
                return Some(Err(LinkError::NotConnected));
            }
            if let Err(e) = state.write(&ToInputMethod::Release {
                id,
                text: text.to_string(),
            }) {
                self.shared.changed.notify_all();
                return Some(Err(e));
            }
            (id, state.generation)
        };
        log::debug!(
            "Input method link: release #{id} ({} characters)",
            text.chars().count()
        );
        let (mut state, _) = self.shared.wait_until(timeout, |state| {
            state.generation != generation
                || state.connection.is_none()
                || state.held.contains_key(&id)
        });
        Some(match state.held.remove(&id) {
            Some(answer) => Ok(answer),
            None if state.generation != generation || state.connection.is_none() => {
                Err(LinkError::Disconnected)
            }
            None => Err(LinkError::Timeout),
        })
    }

    fn when_keys_come(&self, listeners: Listeners) {
        *self
            .shared
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(listeners));
    }
}

/// Binds a fresh socket at `path`: its folder `0700`, a stale file removed,
/// the socket `0600`. The listener and the socket file's inode.
fn bind(path: &Path) -> io::Result<(UnixListener, u64)> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("the socket path has no folder"))?;
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    match fs::remove_file(path) {
        Ok(()) => log::debug!("Input method link: removed a stale socket file"),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let listener = UnixListener::bind(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    let inode = fs::symlink_metadata(path)?.ino();
    Ok((listener, inode))
}

/// The socket file this link bound is still at `path`.
fn still_bound(path: &Path, inode: u64) -> bool {
    fs::symlink_metadata(path)
        .map(|meta| meta.file_type().is_socket() && meta.ino() == inode)
        .unwrap_or(false)
}

/// Waits up to `timeout` for a connection to accept.
fn readable(listener: &UnixListener, timeout: Duration) -> bool {
    let mut poll = libc::pollfd {
        fd: listener.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let millis = libc::c_int::try_from(timeout.as_millis()).unwrap_or(libc::c_int::MAX);
    // SAFETY: one valid pollfd for the duration of the call.
    let ready = unsafe { libc::poll(&mut poll, 1, millis) };
    ready > 0 && poll.revents & libc::POLLIN != 0
}

/// The listening thread.
struct Server {
    path: PathBuf,
    shared: Arc<Shared>,
    peer_check: Arc<dyn PeerCheck>,
    recheck: Duration,
    /// Why the last connection was refused: the same reason again (the
    /// input method retries every 2 s) is logged only once.
    last_refusal: Option<String>,
}

impl Server {
    fn run(mut self, mut bound: Option<(UnixListener, u64)>) {
        let mut last_check = Instant::now();
        let mut bind_failing = bound.is_none();
        while !self.shared.stop.load(Ordering::SeqCst) {
            match &bound {
                Some((listener, _)) => {
                    if readable(listener, POLL.min(self.recheck)) {
                        match listener.accept() {
                            Ok((stream, _)) => self.take(stream),
                            Err(e) => log::debug!("Input method link: accept failed: {e}"),
                        }
                    }
                }
                None => std::thread::sleep(POLL.min(self.recheck)),
            }
            if last_check.elapsed() < self.recheck {
                continue;
            }
            last_check = Instant::now();
            if bound
                .as_ref()
                .is_some_and(|(_, inode)| still_bound(&self.path, *inode))
            {
                continue;
            }
            if bound.take().is_some() {
                log::info!("Input method link: the socket file is gone; binding again");
            }
            match bind(&self.path) {
                Ok(fresh) => {
                    log::info!("Input method link: listening at {}", self.path.display());
                    bound = Some(fresh);
                    bind_failing = false;
                }
                Err(e) => {
                    if !bind_failing {
                        log::warn!(
                            "Input method link: can't listen at {}: {e}",
                            self.path.display()
                        );
                    }
                    bind_failing = true;
                }
            }
        }
    }

    /// A new connection: checked, then it replaces the old one.
    fn take(&mut self, stream: UnixStream) {
        let _ = stream.set_nonblocking(false);
        if let Err(reason) = self.peer_check.verify(&stream) {
            if self.last_refusal.as_ref() == Some(&reason) {
                log::debug!("Input method link: refused a connection: {reason}");
            } else {
                log::warn!("Input method link: refused a connection: {reason}");
                self.last_refusal = Some(reason);
            }
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
        self.last_refusal = None;
        let reader = match stream.try_clone() {
            Ok(reader) => reader,
            Err(e) => {
                log::warn!("Input method link: connection not usable: {e}");
                return;
            }
        };
        let generation = {
            let mut state = self.shared.lock();
            if state.connection.is_some() {
                log::info!("Input method link: a new connection replaces the old one");
            }
            state.disconnect();
            state.generation += 1;
            state.connection = Some(stream);
            let layout = ToInputMethod::Layout {
                source: state.layout.clone(),
            };
            let restore = ToInputMethod::Restore {
                source: state.restore.clone(),
            };
            let closed = state.write_if_connected(&layout) || state.write_if_connected(&restore);
            self.shared.changed.notify_all();
            if closed {
                return;
            }
            state.generation
        };
        log::info!("Input method link: the input method connected");
        let shared = self.shared.clone();
        if let Err(e) = std::thread::Builder::new()
            .name("input-method-link-reader".into())
            .spawn(move || read_loop(shared, reader, generation))
        {
            log::error!("Input method link: no thread to read on: {e}");
            self.shared.lock().disconnect();
        }
    }
}

/// Reads the input method's messages until its connection ends.
fn read_loop(shared: Arc<Shared>, stream: UnixStream, generation: u64) {
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let text = String::from_utf8_lossy(&line);
        let Some(message) = parse_line(&text) else {
            if !text.trim().is_empty() {
                log::debug!("Input method link: ignored a line that is no message");
            }
            continue;
        };
        let told = {
            let mut state = shared.lock();
            if state.generation != generation {
                return;
            }
            let told = state.apply(message);
            shared.changed.notify_all();
            told
        };
        if let Some(told) = told {
            shared.tell(told);
        }
    }
    let gone = {
        let mut state = shared.lock();
        let gone = state.generation == generation && state.connection.is_some();
        if gone {
            state.disconnect();
            shared.changed.notify_all();
            log::info!("Input method link: the input method disconnected");
        }
        gone
    };
    if gone {
        // No text field has the input method any more.
        shared.tell(Told::Field);
    }
}

#[cfg(test)]
pub mod testing {
    use super::PeerCheck;
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Lets every peer in.
    pub struct AllowAll;

    impl PeerCheck for AllowAll {
        fn verify(&self, _stream: &UnixStream) -> Result<(), String> {
            Ok(())
        }
    }

    /// Lets the first `n` peers in, refuses the rest.
    pub struct AllowFirst(pub usize, pub AtomicUsize);

    impl AllowFirst {
        pub fn new(n: usize) -> Self {
            AllowFirst(n, AtomicUsize::new(0))
        }
    }

    impl PeerCheck for AllowFirst {
        fn verify(&self, _stream: &UnixStream) -> Result<(), String> {
            if self.1.fetch_add(1, Ordering::SeqCst) < self.0 {
                Ok(())
            } else {
                Err("not the expected input method".into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{AllowAll, AllowFirst};
    use super::*;
    use serde_json::{json, Value};
    use std::fs;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::fs::{FileTypeExt, PermissionsExt};
    use std::sync::atomic::AtomicUsize;
    use std::time::Instant;

    const WAIT: Duration = Duration::from_secs(3);

    fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + WAIT;
        while Instant::now() < deadline {
            if condition() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        condition()
    }

    /// The input method's end, played by the test.
    struct FakeIm {
        reader: BufReader<UnixStream>,
        writer: UnixStream,
    }

    impl FakeIm {
        fn connect(path: &Path) -> FakeIm {
            let mut stream = None;
            assert!(
                wait_until(|| {
                    stream = FakeIm::dial(path).ok();
                    stream.is_some()
                }),
                "could not connect to {path:?}"
            );
            FakeIm::of(stream.unwrap())
        }

        /// A connection to the link at `path`, its reads bounded by `WAIT`
        /// from before it connects: the link may close it at once, and macOS
        /// refuses to set the timeout of a socket whose other end is closed
        /// (EINVAL).
        fn dial(path: &Path) -> io::Result<UnixStream> {
            use std::os::fd::{FromRawFd, OwnedFd};
            use std::os::unix::ffi::OsStrExt;
            // SAFETY: a new socket, owned at once.
            let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: `fd` is a socket nothing else owns.
            let stream = UnixStream::from(unsafe { OwnedFd::from_raw_fd(fd) });
            stream.set_read_timeout(Some(WAIT))?;
            // SAFETY: an all-zero sockaddr_un is a valid empty address.
            let mut address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
            let bytes = path.as_os_str().as_bytes();
            if bytes.len() >= address.sun_path.len() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            for (to, from) in address.sun_path.iter_mut().zip(bytes) {
                *to = *from as libc::c_char;
            }
            let len = std::mem::size_of::<libc::sockaddr_un>();
            address.sun_family = libc::AF_UNIX as libc::sa_family_t;
            address.sun_len = len as u8;
            // SAFETY: a valid address of `len` bytes for the duration of the call.
            let connected = unsafe {
                libc::connect(
                    fd,
                    (&address as *const libc::sockaddr_un).cast(),
                    len as libc::socklen_t,
                )
            };
            if connected != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(stream)
        }

        /// The fake on a stream from [`FakeIm::dial`].
        fn of(stream: UnixStream) -> FakeIm {
            FakeIm {
                reader: BufReader::new(stream.try_clone().unwrap()),
                writer: stream,
            }
        }

        /// Connects, reads the standing `layout` and `restore` and says hello.
        fn greet(link: &Link, version: &str, pid: i32) -> FakeIm {
            let mut im = FakeIm::connect(link.path());
            assert_eq!(im.read()["type"], "layout");
            assert_eq!(im.read()["type"], "restore");
            im.send(&json!({"type": "hello", "version": version, "pid": pid}).to_string());
            let expected = Hello {
                version: version.into(),
                pid: Some(pid),
            };
            assert!(wait_until(|| link.hello().as_ref() == Some(&expected)));
            im
        }

        fn send(&mut self, line: &str) {
            self.writer.write_all(line.as_bytes()).unwrap();
            self.writer.write_all(b"\n").unwrap();
        }

        fn read(&mut self) -> Value {
            let mut line = String::new();
            let n = self.reader.read_line(&mut line).expect("a message in time");
            assert!(n > 0, "the link closed");
            serde_json::from_str(line.trim_end()).expect("JSON")
        }

        /// What came until the app closed this connection; `None` if it
        /// didn't close it in time.
        fn closed(&mut self) -> Option<Vec<u8>> {
            let mut rest = Vec::new();
            self.reader.read_to_end(&mut rest).ok().map(|_| rest)
        }
    }

    fn start(dir: &Path) -> Arc<Link> {
        Link::start(
            dir.join("app/input-method.sock"),
            Arc::new(AllowAll),
            Duration::from_secs(60),
        )
    }

    #[test]
    fn it_listens_in_a_private_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app/input-method.sock");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"stale").unwrap();

        let link = Link::start(path.clone(), Arc::new(AllowAll), Duration::from_secs(60));

        assert!(wait_until(|| fs::symlink_metadata(&path)
            .map(|meta| meta.file_type().is_socket())
            .unwrap_or(false)));
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        assert_eq!(mode(&path), 0o600);
        assert!(!link.connected());
    }

    #[test]
    fn hello_is_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let _im = FakeIm::greet(&link, "0.3.3", 123);
        assert!(link.connected());
        assert!(link.wait_connected(Duration::ZERO));
    }

    #[test]
    fn active_and_inactive_track_the_client() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let mut im = FakeIm::greet(&link, "0.3.3", 1);
        assert_eq!(link.active_client(), None);
        assert!(!link.wait_active(Duration::from_millis(50)));

        im.send(r#"{"type":"active","client":"com.apple.TextEdit"}"#);
        assert!(link.wait_active(WAIT));
        assert_eq!(link.active_client().as_deref(), Some("com.apple.TextEdit"));

        im.send(r#"{"type":"inactive","client":"com.apple.Safari"}"#);
        im.send(r#"{"type":"active","client":"com.apple.Notes"}"#);
        assert!(wait_until(
            || link.active_client().as_deref() == Some("com.apple.Notes")
        ));
        im.send(r#"{"type":"inactive","client":"com.apple.TextEdit"}"#);
        im.send(r#"{"type":"hello","version":"0.3.3","pid":2}"#);
        assert!(wait_until(|| link.hello().and_then(|h| h.pid) == Some(2)));
        assert_eq!(
            link.active_client().as_deref(),
            Some("com.apple.Notes"),
            "another app's inactive leaves the active one"
        );
        im.send(r#"{"type":"inactive","client":"com.apple.Notes"}"#);
        assert!(wait_until(|| link.active_client().is_none()));
    }

    #[test]
    fn waiting_for_another_app_s_field_passes_over_danywhere_s_own() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let mut im = FakeIm::greet(&link, "0.3.3", 1);
        im.send(r#"{"type":"active","client":"com.yaccob.danywhere"}"#);
        assert!(link.wait_active(WAIT));
        assert!(
            !link.wait_active_other_than("com.yaccob.danywhere", Duration::from_millis(50)),
            "DanyWhere's own field is not the one waited for"
        );
        im.send(r#"{"type":"active","client":"com.apple.TextEdit"}"#);
        assert!(link.wait_active_other_than("com.yaccob.danywhere", WAIT));
        assert_eq!(link.active_client().as_deref(), Some("com.apple.TextEdit"));
    }

    /// The fake input method answers the next `insert` with `answer`
    /// (its `id` filled in) and hands back what it received.
    fn answer_next_insert(mut im: FakeIm, answer: Value) -> std::thread::JoinHandle<Value> {
        std::thread::spawn(move || {
            let request = im.read();
            let mut answer = answer;
            answer["id"] = request["id"].clone();
            im.send(&answer.to_string());
            // Keep the connection until the test has its answer.
            let _ = im.read_line_or_eof();
            request
        })
    }

    impl FakeIm {
        fn read_line_or_eof(&mut self) -> Option<String> {
            let mut line = String::new();
            match self.reader.read_line(&mut line) {
                Ok(0) | Err(_) => None,
                Ok(_) => Some(line),
            }
        }
    }

    #[test]
    fn an_insert_gets_its_answer() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let im = FakeIm::greet(&link, "0.3.3", 1);
        let fake = answer_next_insert(
            im,
            json!({"type": "inserted", "ok": true, "client": "com.apple.TextEdit"}),
        );

        let answer = link.insert("Hallo Welt", WAIT);

        assert_eq!(
            answer,
            Ok(InsertAnswer::Inserted {
                client: Some("com.apple.TextEdit".into())
            })
        );
        drop(link);
        let request = fake.join().unwrap();
        assert_eq!(request["type"], "insert");
        assert_eq!(request["text"], "Hallo Welt");
        assert!(request["id"].as_u64().is_some());
        // The text goes where the cursor is, replacing what is selected,
        // as typing does: the request says nothing of a selection.
        assert_eq!(request.as_object().map(|fields| fields.len()), Some(3));
    }

    // --- stage 2 ---

    /// Listeners that note what they hear.
    fn listening(link: &Link) -> (Arc<Mutex<Vec<CatchKey>>>, Arc<AtomicUsize>) {
        let caught = Arc::new(Mutex::new(Vec::new()));
        let fields = Arc::new(AtomicUsize::new(0));
        let (heard, counted) = (caught.clone(), fields.clone());
        link.when_keys_come(Listeners {
            caught: Box::new(move |key| heard.lock().unwrap().push(key)),
            field: Box::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
            }),
        });
        (caught, fields)
    }

    const RETURN: CatchKey = CatchKey { code: 36, mods: 0 };

    /// Releases the key caught now, whichever catch's it is.
    fn release_caught(
        link: &Link,
        text: &str,
        timeout: Duration,
    ) -> Option<Result<HeldAnswer, LinkError>> {
        link.release(link.caught().unwrap_or(u64::MAX), text, timeout)
    }

    #[test]
    fn a_release_for_another_catch_leaves_the_key_caught() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let (caught, _) = listening(&link);
        let mut im = FakeIm::greet(&link, "0.3.3", 1);
        link.catch(&[RETURN], 4000);
        let id = im.read()["id"].as_u64().unwrap();
        im.send(&json!({"type": "caught", "id": id, "code": 36, "mods": 0}).to_string());
        assert!(wait_until(|| caught.lock().unwrap().len() == 1));
        assert_eq!(link.caught(), Some(id));
        assert_eq!(link.release(id + 1, "Hallo", WAIT), None);
        assert_eq!(link.caught(), Some(id), "still caught for its own text");
        // Nothing went out: the next line the input method reads is the
        // insert after it.
        let fake = answer_next_insert(im, json!({"type": "inserted", "ok": true}));
        assert!(link.insert("Hallo", WAIT).is_ok());
        drop(link);
        assert_eq!(fake.join().unwrap()["type"], "insert");
    }

    #[test]
    fn a_caught_key_is_told_and_its_text_released_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let (caught, _) = listening(&link);
        let mut im = FakeIm::greet(&link, "0.3.3", 1);
        link.catch(&[RETURN], 4000);
        let catch = im.read();
        assert_eq!(catch["type"], "catch");
        assert_eq!(catch["keys"], json!([{"code": 36, "mods": 0}]));
        assert_eq!(catch["hold_ms"], 4000);
        let id = catch["id"].as_u64().unwrap();
        im.send(&json!({"type": "caught", "id": id, "code": 36, "mods": 0}).to_string());
        assert!(wait_until(|| caught.lock().unwrap().as_slice() == [RETURN]));

        let fake = std::thread::spawn(move || {
            let release = im.read();
            im.send(
                &json!({"type": "held", "id": release["id"], "outcome": "released", "client": "com.apple.TextEdit"})
                    .to_string(),
            );
            let _ = im.read_line_or_eof();
            release
        });
        let answer = release_caught(&link, "Hallo", WAIT);
        assert_eq!(
            answer,
            Some(Ok(HeldAnswer::Released {
                client: Some("com.apple.TextEdit".into())
            }))
        );
        // The next text has no key left to go with.
        assert_eq!(
            release_caught(&link, "Noch was", Duration::from_millis(50)),
            None
        );
        drop(link);
        let release = fake.join().unwrap();
        assert_eq!(release["type"], "release");
        assert_eq!(release["id"], id);
        assert_eq!(release["text"], "Hallo");
    }

    #[test]
    fn a_hold_that_ran_out_is_known_without_sending_the_text() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let (caught, _) = listening(&link);
        let mut im = FakeIm::greet(&link, "0.3.3", 1);
        link.catch(&[RETURN], 100);
        let id = im.read()["id"].as_u64().unwrap();
        im.send(&json!({"type": "caught", "id": id, "code": 36, "mods": 0}).to_string());
        im.send(&json!({"type": "held", "id": id, "outcome": "timed_out"}).to_string());
        assert!(wait_until(|| caught.lock().unwrap().len() == 1));
        assert!(wait_until(|| link.shared.lock().held.contains_key(&id)));
        assert_eq!(
            release_caught(&link, "Hallo", WAIT),
            Some(Ok(HeldAnswer::TimedOut))
        );
        // Nothing went out: the next line the input method reads is the
        // insert after it.
        let fake = answer_next_insert(im, json!({"type": "inserted", "ok": true}));
        assert!(link.insert("Hallo", WAIT).is_ok());
        drop(link);
        assert_eq!(fake.join().unwrap()["type"], "insert");
    }

    /// The next line the input method reads within [`WAIT`]; `None` where
    /// nothing came.
    fn next_line(im: &mut FakeIm) -> Option<Value> {
        im.read_line_or_eof()
            .and_then(|line| serde_json::from_str(&line).ok())
    }

    #[test]
    fn a_key_caught_after_the_catch_was_disarmed_goes_through_at_once() {
        // The recording ended between the press and the app reading it:
        // the input method holds the key until it hears back, so it hears
        // at once that the key goes through, without a text.
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let (caught, _) = listening(&link);
        let mut im = FakeIm::greet(&link, "0.3.3", 1);
        link.catch(&[RETURN], 4000);
        let id = im.read()["id"].as_u64().unwrap();
        link.catch(&[], 4000);
        assert_eq!(im.read()["keys"], json!([]));
        im.send(&json!({"type": "caught", "id": id, "code": 36, "mods": 0}).to_string());
        assert_eq!(
            next_line(&mut im),
            Some(json!({"type": "release", "id": id, "text": ""}))
        );
        assert!(caught.lock().unwrap().is_empty(), "no end for the key");
        assert_eq!(
            release_caught(&link, "Hallo", Duration::from_millis(50)),
            None
        );
    }

    #[test]
    fn a_key_caught_for_an_older_catch_whose_key_is_still_armed_is_taken() {
        // The shortcuts passed and armed anew between the press and the
        // app reading it: the press is the end's all the same, and its text
        // is released under the id the input method holds it for.
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let (caught, _) = listening(&link);
        let mut im = FakeIm::greet(&link, "0.3.3", 1);
        let shift_return = CatchKey {
            code: 36,
            mods: 1 << 17,
        };
        link.catch(&[RETURN], 4000);
        let old = im.read()["id"].as_u64().unwrap();
        link.catch(&[RETURN, shift_return], 4000);
        let new = im.read()["id"].as_u64().unwrap();
        assert_ne!(old, new);
        im.send(&json!({"type": "caught", "id": old, "code": 36, "mods": 0}).to_string());
        assert!(wait_until(|| caught.lock().unwrap().as_slice() == [RETURN]));
        let fake = std::thread::spawn(move || {
            let release = im.read();
            im.send(
                &json!({"type": "held", "id": release["id"], "outcome": "released"}).to_string(),
            );
            let _ = im.read_line_or_eof();
            release
        });
        assert_eq!(
            release_caught(&link, "Hallo", WAIT),
            Some(Ok(HeldAnswer::Released { client: None }))
        );
        drop(link);
        assert_eq!(fake.join().unwrap()["id"], old);
    }

    #[test]
    fn a_key_caught_for_an_older_catch_whose_key_is_no_longer_armed_goes_through() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let (caught, _) = listening(&link);
        let mut im = FakeIm::greet(&link, "0.3.3", 1);
        let shift_return = CatchKey {
            code: 36,
            mods: 1 << 17,
        };
        link.catch(&[RETURN], 4000);
        let old = im.read()["id"].as_u64().unwrap();
        link.catch(&[shift_return], 4000);
        im.read();
        im.send(&json!({"type": "caught", "id": old, "code": 36, "mods": 0}).to_string());
        assert_eq!(
            next_line(&mut im),
            Some(json!({"type": "release", "id": old, "text": ""}))
        );
        assert!(caught.lock().unwrap().is_empty());
        assert_eq!(
            release_caught(&link, "Hallo", Duration::from_millis(50)),
            None
        );
    }

    #[test]
    fn arming_again_keeps_the_key_caught_for_its_text() {
        // The shortcuts may pass between the press and the end of the
        // recording, and arm again.
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let (caught, _) = listening(&link);
        let mut im = FakeIm::greet(&link, "0.3.3", 1);
        link.catch(&[RETURN], 4000);
        let id = im.read()["id"].as_u64().unwrap();
        im.send(&json!({"type": "caught", "id": id, "code": 36, "mods": 0}).to_string());
        assert!(wait_until(|| caught.lock().unwrap().len() == 1));
        link.catch(&[RETURN], 4000);
        assert_ne!(im.read()["id"].as_u64(), Some(id), "armed anew");
        link.catch(&[], 4000);
        assert_eq!(im.read()["keys"], json!([]));
        let fake = std::thread::spawn(move || {
            let release = im.read();
            im.send(
                &json!({"type": "held", "id": release["id"], "outcome": "released"}).to_string(),
            );
            let _ = im.read_line_or_eof();
            release
        });
        assert_eq!(
            release_caught(&link, "Hallo", WAIT),
            Some(Ok(HeldAnswer::Released { client: None }))
        );
        drop(link);
        assert_eq!(fake.join().unwrap()["id"], id);
    }

    #[test]
    fn disarming_names_the_armed_catch_and_nothing_without_one() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let mut im = FakeIm::greet(&link, "0.3.3", 1);
        link.catch(&[], 4000); // nothing armed: nothing sent
        link.catch(&[RETURN], 4000);
        let id = im.read()["id"].clone();
        link.catch(&[RETURN], 4000); // armed for these already: nothing sent
        link.catch(&[], 4000);
        let disarm = im.read();
        assert_eq!(disarm, json!({"type": "catch", "id": id, "keys": []}));
    }

    #[test]
    fn a_text_field_that_comes_or_goes_is_told() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let (_, fields) = listening(&link);
        let mut im = FakeIm::greet(&link, "0.3.3", 1);
        im.send(r#"{"type":"active","client":"com.apple.TextEdit"}"#);
        assert!(wait_until(|| fields.load(Ordering::SeqCst) == 1));
        im.send(r#"{"type":"inactive","client":"com.apple.TextEdit"}"#);
        assert!(wait_until(|| fields.load(Ordering::SeqCst) == 2));
        im.send(r#"{"type":"active","client":"com.apple.Notes"}"#);
        assert!(wait_until(|| fields.load(Ordering::SeqCst) == 3));
        drop(im); // the link breaks: no field any more
        assert!(wait_until(|| fields.load(Ordering::SeqCst) == 4));
    }

    #[test]
    fn requests_get_new_ids() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let im = FakeIm::greet(&link, "0.3.3", 1);
        let first = answer_next_insert(im, json!({"type": "inserted", "ok": true}));
        assert!(link.insert("a", WAIT).is_ok());
        // The fake still holds the connection; a new one replaces it.
        let im = FakeIm::greet(&link, "0.3.3", 2);
        let second = answer_next_insert(im, json!({"type": "inserted", "ok": true}));
        assert!(link.insert("b", WAIT).is_ok());
        drop(link);
        let (a, b) = (first.join().unwrap(), second.join().unwrap());
        assert_ne!(a["id"], b["id"]);
    }

    #[test]
    fn no_text_field_is_no_client() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let im = FakeIm::greet(&link, "0.3.3", 1);
        let _fake = answer_next_insert(
            im,
            json!({"type": "inserted", "ok": false, "reason": "no_client"}),
        );
        assert_eq!(link.insert("x", WAIT), Ok(InsertAnswer::NoClient));
    }

    #[test]
    fn another_failure_keeps_its_reason() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let im = FakeIm::greet(&link, "0.3.3", 1);
        let _fake = answer_next_insert(
            im,
            json!({"type": "inserted", "ok": false, "reason": "error"}),
        );
        assert_eq!(
            link.insert("x", WAIT),
            Ok(InsertAnswer::Error("error".into()))
        );
    }

    #[test]
    fn an_insert_without_an_answer_times_out() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let mut im = FakeIm::greet(&link, "0.3.3", 1);
        let started = Instant::now();
        assert_eq!(
            link.insert("x", Duration::from_millis(300)),
            Err(LinkError::Timeout)
        );
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(300), "{took:?}");
        assert!(took < Duration::from_millis(1500), "{took:?}");
        assert_eq!(im.read()["type"], "insert");
        // A late answer changes nothing.
        im.send(r#"{"type":"inserted","id":1,"ok":true}"#);
        assert!(link.connected());
    }

    #[test]
    fn an_insert_without_a_connection_fails_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let started = Instant::now();
        assert_eq!(link.insert("x", WAIT), Err(LinkError::NotConnected));
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn a_pending_insert_ends_when_the_link_breaks() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let mut im = FakeIm::greet(&link, "0.3.3", 1);
        let breaker = std::thread::spawn(move || {
            assert_eq!(im.read()["type"], "insert");
            drop(im);
        });
        let started = Instant::now();
        assert_eq!(link.insert("x", WAIT), Err(LinkError::Disconnected));
        assert!(started.elapsed() < Duration::from_secs(2));
        breaker.join().unwrap();
    }

    #[test]
    fn a_closed_connection_is_noticed_and_a_new_one_taken() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let im = FakeIm::greet(&link, "0.3.3", 1);
        drop(im);
        assert!(link.wait_disconnected(WAIT));
        assert!(!link.connected());
        assert_eq!(link.hello(), None);

        let _im = FakeIm::greet(&link, "0.3.4", 2);
        assert!(link.connected());
        assert_eq!(
            link.hello(),
            Some(Hello {
                version: "0.3.4".into(),
                pid: Some(2)
            })
        );
    }

    #[test]
    fn a_second_connection_replaces_the_first() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let mut first = FakeIm::greet(&link, "0.3.3", 1);
        first.send(r#"{"type":"active","client":"com.apple.TextEdit"}"#);
        assert!(link.wait_active(WAIT));

        let second = FakeIm::greet(&link, "0.3.3", 2);

        assert!(first.closed().is_some(), "the first connection is closed");
        assert!(link.connected());
        assert_eq!(link.active_client(), None, "the new one has no client yet");
        let fake = answer_next_insert(second, json!({"type": "inserted", "ok": true}));
        assert_eq!(
            link.insert("x", WAIT),
            Ok(InsertAnswer::Inserted { client: None })
        );
        drop(link);
        assert_eq!(fake.join().unwrap()["text"], "x");
    }

    #[test]
    fn unknown_messages_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let mut im = FakeIm::connect(link.path());
        im.read();
        im.read();
        im.send(r#"{"type":"stretch","x":1}"#);
        im.send("not json at all");
        im.send("");
        im.send(r#"{"type":"hello","version":"0.9.0","pid":7,"new":true}"#);
        assert!(wait_until(|| link.hello().is_some()));
        assert_eq!(link.hello().unwrap().version, "0.9.0");
        assert!(link.connected());
    }

    #[test]
    fn a_refused_peer_is_closed_and_the_link_kept() {
        let dir = tempfile::tempdir().unwrap();
        let link = Link::start(
            dir.path().join("app/input-method.sock"),
            Arc::new(AllowFirst::new(1)),
            Duration::from_secs(60),
        );
        let first = FakeIm::greet(&link, "0.3.3", 1);

        let mut intruder = FakeIm::connect(link.path());
        assert_eq!(
            intruder.closed(),
            Some(Vec::new()),
            "the refused peer is closed without a word"
        );

        assert!(link.connected());
        assert_eq!(link.hello().and_then(|h| h.pid), Some(1));
        let fake = answer_next_insert(first, json!({"type": "inserted", "ok": true}));
        assert!(link.insert("x", WAIT).is_ok());
        drop(link);
        fake.join().unwrap();
    }

    #[test]
    fn a_refused_peer_alone_is_no_connection() {
        let dir = tempfile::tempdir().unwrap();
        let link = Link::start(
            dir.path().join("app/input-method.sock"),
            Arc::new(AllowFirst::new(0)),
            Duration::from_secs(60),
        );
        let mut intruder = FakeIm::connect(link.path());
        assert_eq!(intruder.closed(), Some(Vec::new()));
        assert!(!link.connected());
    }

    #[test]
    fn a_fake_whose_connection_the_app_closed_at_once_reads_its_end() {
        // The link refuses and closes a peer as soon as it accepts it, which
        // may be before the fake bounds its reads: macOS refuses to set a
        // socket's timeout once its other end is closed (EINVAL), Linux
        // doesn't. Played here in that order, without a race.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("refusing.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let refuse = std::thread::spawn(move || drop(listener.accept().unwrap()));
        let stream = FakeIm::dial(&path).unwrap();
        refuse.join().unwrap();
        let mut fake = FakeIm::of(stream);
        assert_eq!(fake.closed(), Some(Vec::new()));
    }

    #[test]
    fn layout_and_restore_reach_the_input_method_now_and_later() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let mut im = FakeIm::connect(link.path());
        assert_eq!(im.read(), json!({"type": "layout", "source": null}));
        assert_eq!(im.read(), json!({"type": "restore", "source": null}));

        link.set_layout(Some("com.apple.keylayout.German".into()));
        link.set_restore(Some("com.apple.keylayout.German".into()));
        assert_eq!(
            im.read(),
            json!({"type": "layout", "source": "com.apple.keylayout.German"})
        );
        assert_eq!(
            im.read(),
            json!({"type": "restore", "source": "com.apple.keylayout.German"})
        );

        // A later connection (the input method started again) gets them too.
        drop(im);
        assert!(link.wait_disconnected(WAIT));
        let mut again = FakeIm::connect(link.path());
        assert_eq!(
            again.read(),
            json!({"type": "layout", "source": "com.apple.keylayout.German"})
        );
        assert_eq!(
            again.read(),
            json!({"type": "restore", "source": "com.apple.keylayout.German"})
        );

        link.set_restore(None);
        link.set_layout(None);
        assert_eq!(again.read(), json!({"type": "restore", "source": null}));
        assert_eq!(again.read(), json!({"type": "layout", "source": null}));
    }

    #[test]
    fn a_write_that_fails_closes_the_connection() {
        // A write that timed out may have left part of a line on the
        // socket, which would run into the next message.
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let mut im = FakeIm::greet(&link, "0.3.3", 1);
        // Far more than the socket holds while the input method reads
        // nothing. That the write gives up at its limit, however the
        // input method reads, is the_write_limit_counts_for_the_whole_message.
        let text = "x".repeat(4 << 20);
        assert!(matches!(link.insert(&text, WAIT), Err(LinkError::Io(_))));
        assert!(!link.connected(), "the connection is closed");
        assert!(im.closed().is_some(), "the input method sees it closed");
        // Nothing more goes out on it.
        assert_eq!(link.insert("y", WAIT), Err(LinkError::NotConnected));
        assert!(!link.quit());
    }

    #[test]
    fn the_write_limit_counts_for_the_whole_message() {
        // An input method that keeps reading, but too slowly for the
        // message to go out within the limit: each write moves a little
        // and none times out by itself, so a limit per write would hold
        // the link's lock until the whole message is through.
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        link.shared.lock().write_limit = Duration::from_millis(200);
        let im = FakeIm::greet(&link, "0.3.3", 1);
        let mut reader = im.reader.into_inner();
        let trickle = std::thread::spawn(move || {
            // Reads until the link closes the connection, 8 KiB every
            // 5 ms: 4 MiB would take far longer than the limit.
            let mut chunk = vec![0; 8 << 10];
            let mut got = 0;
            loop {
                match reader.read(&mut chunk) {
                    Ok(0) | Err(_) => return got,
                    Ok(n) => got += n,
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let text = "x".repeat(4 << 20);
        let sent = link.insert(&text, Duration::ZERO);
        assert!(
            matches!(sent, Err(LinkError::Io(_))),
            "the message didn't go out within the limit: {sent:?}"
        );
        assert!(!link.connected(), "the connection is closed");
        let got = trickle.join().unwrap();
        assert!(got < text.len(), "{got} bytes went out");
    }

    #[test]
    fn a_large_message_goes_out_whole_to_an_input_method_that_keeps_reading() {
        // Written piece by piece within the limit: nothing is lost or
        // given up on while the input method reads.
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        let im = FakeIm::greet(&link, "0.3.3", 1);
        let mut reader = im.reader;
        let text = "x".repeat(256 << 10);
        let expected = to_line(&ToInputMethod::Insert {
            id: 1,
            text: text.clone(),
        })
        .len();
        let read = std::thread::spawn(move || {
            let mut line = String::new();
            reader.read_line(&mut line).map(|_| line.len())
        });
        // Sent whole: no answer comes, and none is waited for.
        assert_eq!(link.insert(&text, Duration::ZERO), Err(LinkError::Timeout));
        assert!(link.connected());
        assert_eq!(read.join().unwrap().unwrap(), expected);
    }

    #[test]
    fn quit_is_sent() {
        let dir = tempfile::tempdir().unwrap();
        let link = start(dir.path());
        assert!(!link.quit(), "nothing to send it to");
        let mut im = FakeIm::greet(&link, "0.3.3", 1);
        assert!(link.quit());
        assert_eq!(im.read(), json!({"type": "quit"}));
    }

    #[test]
    fn it_binds_again_when_the_file_vanishes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app/input-method.sock");
        let link = Link::start(path.clone(), Arc::new(AllowAll), Duration::from_millis(100));
        let _first = FakeIm::greet(&link, "0.3.3", 1);

        fs::remove_file(&path).unwrap();
        assert!(wait_until(|| path.exists()), "bound again");

        let _second = FakeIm::greet(&link, "0.3.3", 2);
        assert!(link.connected());
    }

    #[test]
    fn a_failed_bind_is_tried_again() {
        let dir = tempfile::tempdir().unwrap();
        // A file where the folder should be: binding fails until it's gone.
        let blocker = dir.path().join("app");
        fs::write(&blocker, b"in the way").unwrap();
        let path = blocker.join("input-method.sock");
        let link = Link::start(path.clone(), Arc::new(AllowAll), Duration::from_millis(100));
        std::thread::sleep(Duration::from_millis(250));
        assert!(!path.exists());

        fs::remove_file(&blocker).unwrap();
        assert!(wait_until(|| path.exists()), "bound at a later check");
        let _im = FakeIm::greet(&link, "0.3.3", 1);
    }
}

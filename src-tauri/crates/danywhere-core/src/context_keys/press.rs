//! DanyWhere: what a press of a shortcut of the collected context does, and
//! the thread its presses run on, one after the other.
//!
//! "Add to Context" and "Add to Text" read the selection the same way,
//! through the port (`selection_request::SelectionOnRequest`, behind
//! [`ContextKeyHost::read_selection`]), and add it as one more piece of
//! their collection ([`Role`]), or the clipboard's text where the reader
//! took that instead, which its notice says
//! ([`CollectedNotice::AddedFromClipboard`]); the others remove: "Remove Last Piece" the
//! newest of both, "Clear Text" and "Clear Context" one collection,
//! "Remove All Pieces" both. Each notice names the collection it speaks of
//! and counts that one. Each press ends with one notice
//! ([`CollectedNotice`]): in the overlay for a short while, unless a
//! dictation's session has it, which a press never disturbs. The window and
//! the menu bar hear of a change through `CollectedContextChanged`
//! (`context_collection::listing`).
//!
//! A press runs on the thread of [`ContextKeys`]: a second press while the
//! first still reads waits for it, none is lost and their order holds;
//! only a press of the same adding key made from the first one's press to
//! the end of its read, however short that was, is that same request again
//! and adds nothing of its own. The other adding key's press is a request
//! of its own. A press neither starts
//! nor ends a dictation, and a dictation takes the pieces there are when
//! its recording ends.
//!
//! No notice, log line or error holds a piece's text or a window's title.

use std::cell::Cell;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::ContextKey;
use crate::context_collection::listing;
use crate::context_collection::{Added, ContextCollection, Removed, Role};
use crate::events::EventSink;
use crate::selection_request::{NoSelection, SelectionAnswer};

/// How long a press's notice stays in the overlay.
pub const NOTICE_TIME: Duration = Duration::from_millis(2500);

/// Why nothing was taken, as the overlay says it (`NoSelection`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum NotTaken {
    NothingSelected,
    NotGivenAway,
    ExcludedApp,
    SecretField,
    OwnApp,
    NoAccessibility,
    Unavailable,
    AppChanged,
    /// The desktop keeps no selection DanyWhere can read (`NoSelection::NoPrimarySelection`).
    NoPrimarySelection,
    /// A password manager marked the selection as a password
    /// (`NoSelection::MarkedSecret`).
    MarkedSecret,
    /// The program in front runs as administrator
    /// (`NoSelection::RunsAsAdministrator`).
    RunsAsAdministrator,
    /// Nothing could be read here: copy first, then press again
    /// (`NoSelection::CopyFirst`).
    CopyFirst,
    /// The text is the newest piece already, from a reader whose
    /// selections may be old (`SelectionOnRequest::keeps_old_selections`).
    AlreadyAdded,
}

impl From<NoSelection> for NotTaken {
    fn from(reason: NoSelection) -> Self {
        match reason {
            NoSelection::NothingSelected => Self::NothingSelected,
            NoSelection::NotGivenAway => Self::NotGivenAway,
            NoSelection::ExcludedApp => Self::ExcludedApp,
            NoSelection::SecretField => Self::SecretField,
            NoSelection::OwnApp => Self::OwnApp,
            NoSelection::NoAccessibility => Self::NoAccessibility,
            NoSelection::Unavailable => Self::Unavailable,
            NoSelection::AppChanged => Self::AppChanged,
            NoSelection::NoPrimarySelection => Self::NoPrimarySelection,
            NoSelection::MarkedSecret => Self::MarkedSecret,
            NoSelection::RunsAsAdministrator => Self::RunsAsAdministrator,
            NoSelection::CopyFirst => Self::CopyFirst,
        }
    }
}

/// What a press came to, as the overlay says it: the application and the
/// length of a piece, never its text or its window's title.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CollectedNotice {
    /// A piece of `chars` characters from `app` was added to `role`'s
    /// collection; `pieces` there are in it now.
    Added {
        app: Option<String>,
        chars: u32,
        pieces: u32,
        role: Role,
    },
    /// The application gave nothing, and a piece of `chars` characters
    /// was taken from the clipboard, which another program put there, and
    /// added to `role`'s collection; `pieces` there are in it now
    /// (`SelectionAnswer::FromClipboard`).
    AddedFromClipboard { chars: u32, pieces: u32, role: Role },
    /// The newest piece, of `chars` characters from `app`, was removed from
    /// `role`'s collection; `pieces` are left in it (0: it is empty).
    Removed {
        app: Option<String>,
        chars: u32,
        pieces: u32,
        role: Role,
    },
    /// Every piece was removed, `pieces` of them; the collection is empty.
    RemovedAll { pieces: u32 },
    /// Every piece of `role`'s collection was removed, `pieces` of them;
    /// the other collection is as it was.
    Cleared { role: Role, pieces: u32 },
    /// There was nothing to remove: the collection is empty.
    Empty,
    /// There was nothing to clear: `role`'s collection is empty.
    RoleEmpty { role: Role },
    /// Nothing was taken, for this reason; the collection is unchanged.
    NotTaken { reason: NotTaken },
    /// The collection couldn't be written: nothing was added.
    NotAdded,
    /// The collection couldn't be written: nothing was removed.
    NotRemoved,
    /// The selection is being read: the application in front is building
    /// what it gives away (`selection_request::patience`). The press's own
    /// notice follows.
    Reading,
}

/// What a press needs of the app: the collection, the selection, the time,
/// and where it tells what happened.
pub trait ContextKeyHost: Send + Sync {
    /// The app's collection; `None` in a run without one.
    fn collection(&self) -> Option<Arc<ContextCollection>>;
    /// The selection of the application in front, read now (blocks for up
    /// to `selection_request::ANSWER_LIMIT_MS`); `waiting` is called when
    /// the read begins a wait the person should hear of. `pressed_in`: what
    /// [`own_window`](Self::own_window) said at the press, which may have
    /// waited for the read before it.
    fn read_selection(&self, pressed_in: Option<&str>, waiting: &dyn Fn()) -> SelectionAnswer;
    /// The label of DanyWhere's own window the person works in now, if one
    /// is in front. Asked on the thread that hears the keys: waits for no
    /// window.
    fn own_window(&self) -> Option<String> {
        None
    }
    /// Whether the reader's texts may have been selected long ago
    /// (`SelectionOnRequest::keeps_old_selections`).
    fn keeps_old_selections(&self) -> bool {
        false
    }
    /// Now, in milliseconds since the Unix epoch.
    fn now_ms(&self) -> i64;
    /// Where the window and the menu bar hear of a change.
    fn events(&self) -> &dyn EventSink;
    /// Whether a dictation's session has the overlay now.
    fn overlay_busy(&self) -> bool;
    /// Shows `notice` in the overlay for `duration`.
    fn show_collected_notice(&self, notice: &CollectedNotice, duration: Duration);
}

/// Runs one press of `key` with `host` and returns its notice, which it
/// has shown unless a dictation's session has the overlay.
pub fn press(key: ContextKey, host: &dyn ContextKeyHost) -> CollectedNotice {
    press_noting_wait(host, &Cell::new(None), &Pressed::now(key, host))
}

/// A press as it was made: what may be another by the time it runs.
struct Pressed {
    key: ContextKey,
    /// Milliseconds since the Unix epoch.
    at_ms: i64,
    /// DanyWhere's own window it was made in; only for a key that adds.
    window: Option<String>,
}

impl Pressed {
    fn now(key: ContextKey, host: &dyn ContextKeyHost) -> Self {
        Self {
            key,
            at_ms: host.now_ms(),
            window: if key.adds() { host.own_window() } else { None },
        }
    }
}

/// [`press`] as it was made (`pressed`), noting in `waited` when its read
/// began to wait. A piece it adds is taken at the press, not at the end of a
/// read that may wait seconds for its application: so it stands where it was
/// pressed among what is spoken.
fn press_noting_wait(
    host: &dyn ContextKeyHost,
    waited: &Cell<Option<Instant>>,
    pressed: &Pressed,
) -> CollectedNotice {
    let key = pressed.key;
    let notice = match host.collection() {
        Some(collection) => change(&collection, host, waited, pressed),
        None => failed(key),
    };
    log::info!("Collected context: {key:?} {}", summary(&notice));
    if !host.overlay_busy() {
        host.show_collected_notice(&notice, NOTICE_TIME);
    }
    notice
}

/// What the press does to `collection`.
fn change(
    collection: &ContextCollection,
    host: &dyn ContextKeyHost,
    waited: &Cell<Option<Instant>>,
    pressed: &Pressed,
) -> CollectedNotice {
    let key = pressed.key;
    match key {
        ContextKey::Add | ContextKey::AddToText => {
            let role = match key {
                ContextKey::AddToText => Role::Text,
                _ => Role::Context,
            };
            let reading = || {
                if waited.get().is_none() {
                    waited.set(Some(Instant::now()));
                }
                if !host.overlay_busy() {
                    let limit = Duration::from_millis(crate::selection_request::ANSWER_LIMIT_MS);
                    host.show_collected_notice(&CollectedNotice::Reading, limit);
                }
            };
            let (piece, from_clipboard) =
                match host.read_selection(pressed.window.as_deref(), &reading) {
                    SelectionAnswer::Text(piece) => (piece, false),
                    SelectionAnswer::FromClipboard(piece) => (piece, true),
                    SelectionAnswer::None(reason) => {
                        return CollectedNotice::NotTaken {
                            reason: reason.into(),
                        }
                    }
                };
            // Within the collection the key fills: the same text pressed
            // into the other one by mistake isn't there yet.
            if host.keeps_old_selections() && collection.newest_is_in(&piece.text, role) {
                return CollectedNotice::NotTaken {
                    reason: NotTaken::AlreadyAdded,
                };
            }
            match listing::add_as(collection, piece, role, pressed.at_ms, host.events()) {
                Ok(Added::Piece { piece, left }) if from_clipboard => {
                    CollectedNotice::AddedFromClipboard {
                        chars: count(piece.chars),
                        pieces: count(left.of(role).pieces),
                        role,
                    }
                }
                Ok(Added::Piece { piece, left }) => CollectedNotice::Added {
                    app: piece.app_name,
                    chars: count(piece.chars),
                    pieces: count(left.of(role).pieces),
                    role,
                },
                Ok(Added::Blank { .. }) => CollectedNotice::NotTaken {
                    reason: NotTaken::NothingSelected,
                },
                Err(error) => {
                    log::warn!("Collected context: nothing added: {error}");
                    CollectedNotice::NotAdded
                }
            }
        }
        ContextKey::RemoveNewest => match listing::remove_newest(collection, host.events()) {
            Ok(Removed::Pieces { removed, .. }) => match removed.into_iter().next() {
                // What is left of its role, the disabled text pieces too.
                Some(piece) => CollectedNotice::Removed {
                    app: piece.app_name,
                    chars: count(piece.chars),
                    pieces: count(collection.count_of(piece.role)),
                    role: piece.role,
                },
                None => CollectedNotice::Empty,
            },
            Ok(Removed::Nothing { .. }) => CollectedNotice::Empty,
            Err(error) => {
                log::warn!("Collected context: nothing removed: {error}");
                CollectedNotice::NotRemoved
            }
        },
        ContextKey::RemoveAll => {
            // Every piece, the disabled text pieces too.
            let pieces = collection.count_of(Role::Text) + collection.count_of(Role::Context);
            if pieces == 0 {
                return CollectedNotice::Empty;
            }
            match listing::remove_all(collection, host.events()) {
                Ok(_) => CollectedNotice::RemovedAll {
                    pieces: count(pieces),
                },
                Err(error) => {
                    log::warn!("Collected context: nothing removed: {error}");
                    CollectedNotice::NotRemoved
                }
            }
        }
        ContextKey::ClearText => clear(Role::Text, collection, host),
        ContextKey::ClearContext => clear(Role::Context, collection, host),
    }
}

/// A press in a run without a collection.
fn failed(key: ContextKey) -> CollectedNotice {
    match key {
        ContextKey::Add | ContextKey::AddToText => CollectedNotice::NotAdded,
        ContextKey::RemoveNewest
        | ContextKey::RemoveAll
        | ContextKey::ClearText
        | ContextKey::ClearContext => CollectedNotice::NotRemoved,
    }
}

/// "Clear Text" or "Clear Context": every piece of `role` goes.
fn clear(role: Role, collection: &ContextCollection, host: &dyn ContextKeyHost) -> CollectedNotice {
    match listing::remove_role(collection, role, host.events()) {
        Ok(Removed::Pieces { removed, .. }) => CollectedNotice::Cleared {
            role,
            pieces: count(removed.len()),
        },
        Ok(Removed::Nothing { .. }) => CollectedNotice::RoleEmpty { role },
        Err(error) => {
            log::warn!("Collected context: nothing removed: {error}");
            CollectedNotice::NotRemoved
        }
    }
}

/// The notice for the log: its kind and numbers, never an application's
/// name (an excluded one stays unnamed).
fn summary(notice: &CollectedNotice) -> String {
    match notice {
        CollectedNotice::Added {
            chars,
            pieces,
            role,
            ..
        } => {
            format!("added {chars} characters to {role:?}, {pieces} pieces there now")
        }
        CollectedNotice::AddedFromClipboard {
            chars,
            pieces,
            role,
        } => {
            format!("added {chars} characters from the clipboard to {role:?}, {pieces} pieces there now")
        }
        CollectedNotice::Removed {
            chars,
            pieces,
            role,
            ..
        } => {
            format!("removed {chars} characters from {role:?}, {pieces} pieces left there")
        }
        CollectedNotice::RemovedAll { pieces } => format!("removed all {pieces} pieces"),
        CollectedNotice::Cleared { role, pieces } => {
            format!("cleared {role:?}: {pieces} pieces removed")
        }
        CollectedNotice::Empty => "nothing to remove".to_string(),
        CollectedNotice::RoleEmpty { role } => format!("nothing to remove in {role:?}"),
        CollectedNotice::NotTaken { reason } => format!("nothing taken: {reason:?}"),
        CollectedNotice::NotAdded => "nothing added: not written".to_string(),
        CollectedNotice::NotRemoved => "nothing removed: not written".to_string(),
        CollectedNotice::Reading => "reading".to_string(),
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

enum Job {
    /// A press, and when it was made.
    Press(Pressed, Instant),
    Flush(mpsc::Sender<()>),
}

/// The thread the presses run on, one after the other, in their order.
pub struct ContextKeys {
    jobs: mpsc::Sender<Job>,
    /// Presses queued or running ([`ContextKeys::at_work`]).
    pending: Arc<std::sync::atomic::AtomicUsize>,
    /// The clock a press is taken by.
    host: Arc<dyn ContextKeyHost>,
}

impl ContextKeys {
    /// Starts the thread, which runs the presses with `host` until this is
    /// dropped.
    pub fn start(host: Arc<dyn ContextKeyHost>) -> Self {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let clock = Arc::clone(&host);
        let pending = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let done_with = Arc::clone(&pending);
        let _ = std::thread::Builder::new()
            .name("collected-context-keys".to_string())
            .spawn(move || {
                // The last adding press, and from it to the end of its read.
                let mut last_read: Option<(Pressed, Instant, Instant)> = None;
                for job in inbox {
                    match job {
                        Job::Press(pressed, at)
                            if last_read.as_ref().is_some_and(|(read, from, to)| {
                                read.key == pressed.key
                                    && read.window == pressed.window
                                    && (*from..=*to).contains(&at)
                            }) =>
                        {
                            let key = pressed.key;
                            log::info!(
                                "Collected context: {key:?} pressed again while the selection \
                                 was being read; the same request"
                            );
                            done_with.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                        }
                        Job::Press(pressed, at) => {
                            let waited = Cell::new(None);
                            press_noting_wait(host.as_ref(), &waited, &pressed);
                            if pressed.key.adds() {
                                last_read = Some((pressed, at, Instant::now()));
                            }
                            done_with.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                        }
                        Job::Flush(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            });
        Self {
            jobs,
            pending,
            host: clock,
        }
    }

    /// Queues a press of `key`; returns at once.
    pub fn press(&self, key: ContextKey) {
        self.pending
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.queue(key);
    }

    /// Sends a press counted in `pending` to the thread.
    fn queue(&self, key: ContextKey) {
        let at = Instant::now();
        let pressed = Job::Press(Pressed::now(key, self.host.as_ref()), at);
        if self.jobs.send(pressed).is_err() {
            self.pending
                .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            log::warn!("Collected context: the shortcuts' thread is gone; {key:?} not run");
        }
    }

    /// Queues a press of `key` unless `held` says starts are held (a
    /// restart or a Quit under way): then nothing is queued and the caller
    /// tells the person. Whether it was queued.
    ///
    /// The press counts as work before `held` is asked: a restart that
    /// holds starts and then looks at the work finds it, or the press
    /// finds the hold, never neither.
    pub fn press_unless_held(&self, key: ContextKey, held: impl FnOnce() -> bool) -> bool {
        self.pending
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if held() {
            self.pending
                .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            log::info!("Collected context: {key:?} not run, DanyWhere starts again");
            return false;
        }
        self.queue(key);
        true
    }

    /// Whether a press is queued or runs: a restart waits for it.
    pub fn at_work(&self) -> bool {
        self.pending.load(std::sync::atomic::Ordering::SeqCst) > 0
    }

    /// Waits until every press queued before has run, at most `limit`;
    /// whether they had.
    pub fn flush(&self, limit: Duration) -> bool {
        let (done, finished) = mpsc::channel();
        self.jobs.send(Job::Flush(done)).is_ok() && finished.recv_timeout(limit).is_ok()
    }
}

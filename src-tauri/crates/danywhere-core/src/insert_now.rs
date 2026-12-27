//! "Insert" while a language model's answer is waited for: whoever waits for
//! a dictation's post-processing gets its text at once, as it was
//! recognized, where a cancel would lose it.
//!
//! Each dictation has one [`Waiting`]. While its flow or the redo at its end
//! ([`Waiting::section`]) waits for a model ([`unless_asked`]), it is offered
//! on the overlay and in the tray's menu once the wait has lasted
//! [`OFFER_AFTER`], so nothing flashes up in a short one. The app's one
//! board ([`InsertNow`]) holds the wait that is offered; asking for the text
//! ([`InsertNow::ask`]) ends that wait and drops its request. A dictation
//! that was asked keeps that until its text is in: nothing at its end begins
//! to wait for a model again ([`asked`]).
//!
//! An ask and the answer may come at the same moment. Whichever the wait
//! sees decides, and the flow goes on with what the wait gave it, so one
//! text goes in, never two and never none; the answer is looked at first. A
//! wait that begins after the ask looks at none: its request never begins.
//!
//! Like the limit of a request (`llm_timeouts::within_limit_once_ready`),
//! the wait reaches the request through its task ([`Waiting::scope`]), so
//! the ports between them don't carry it. Outside a dictation (History's
//! jobs, "Paste Last Transcript") nothing is offered and nothing ends early.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

/// How long a dictation waits for a language model before "Insert" is
/// offered: longer than a short dictation's answer takes.
pub const OFFER_AFTER: Duration = Duration::from_secs(5);

/// How often a wait looks whether it was asked or is due, as a cancel is
/// looked for (`cancellation`).
const LOOK_EVERY: Duration = Duration::from_millis(25);

/// What a dictation's wait needs of the app.
pub trait Offers: Send + Sync {
    /// Whether its dictation is still the newest: only that one's overlay
    /// shows, so only it is offered.
    fn newest(&self) -> bool;
    /// "Insert" is offered from now on, or no longer.
    fn told(&self, offered: bool);
    /// It is offered and waits on: told at every look, for what an ask
    /// needs to know of the moment before it.
    fn still_offered(&self) {}
}

/// A dictation whose wait nobody can end.
struct Nobody;

impl Offers for Nobody {
    fn newest(&self) -> bool {
        false
    }
    fn told(&self, _offered: bool) {}
}

struct Board {
    after: Duration,
    offered: Mutex<Option<Arc<Waiting>>>,
}

impl Board {
    fn offered(&self) -> std::sync::MutexGuard<'_, Option<Arc<Waiting>>> {
        self.offered.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The app's board: the dictation's wait that is offered now, if any.
#[derive(Clone)]
pub struct InsertNow(Arc<Board>);

impl Default for InsertNow {
    fn default() -> Self {
        Self::offering_after(OFFER_AFTER)
    }
}

impl InsertNow {
    /// A board that offers a wait once it has lasted `after`.
    pub fn offering_after(after: Duration) -> Self {
        Self(Arc::new(Board {
            after,
            offered: Mutex::new(None),
        }))
    }

    /// The wait of a new dictation.
    pub fn waiting(&self, offers: impl Offers + 'static) -> Arc<Waiting> {
        Arc::new(Waiting {
            board: Arc::clone(&self.0),
            offers: Box::new(offers),
            open: Mutex::new(Open::default()),
            asked: AtomicBool::new(false),
        })
    }

    /// Whether "Insert" is offered now.
    pub fn offered(&self) -> bool {
        self.0.offered().is_some()
    }

    /// The person asks for the text of the dictation offered now; whether
    /// one was. A second ask, or one that comes after the answer, finds
    /// none and does nothing.
    pub fn ask(&self) -> bool {
        let waiting = {
            let mut offered = self.0.offered();
            let Some(waiting) = offered.take() else {
                return false;
            };
            // Under the lock, which its end takes too (`Waiting::settle`).
            waiting.asked.store(true, Ordering::SeqCst);
            waiting
        };
        log::info!("Insert was asked for: the dictation no longer waits for the language model");
        waiting.offers.told(false);
        true
    }
}

#[derive(Default)]
struct Open {
    /// A section runs that has a text to insert.
    text: bool,
    /// When its first wait for a model began.
    since: Option<Instant>,
}

/// One dictation's wait for a language model.
pub struct Waiting {
    board: Arc<Board>,
    offers: Box<dyn Offers>,
    open: Mutex<Open>,
    asked: AtomicBool,
}

tokio::task_local! {
    /// The dictation's wait the running task belongs to ([`Waiting::scope`]).
    static WAITING: Arc<Waiting>;
}

impl Waiting {
    /// One nobody can end, for ports without an overlay and a tray.
    pub fn never_offered() -> Arc<Self> {
        InsertNow::default().waiting(Nobody)
    }

    /// The dictation was asked for its text.
    pub fn asked(&self) -> bool {
        self.asked.load(Ordering::SeqCst)
    }

    /// The dictation may wait for a model until the result is dropped; the
    /// time to the offer counts from the first wait in it. `text`: whether
    /// there is a text to insert; without one nothing is offered, since the
    /// answer would be lost for nothing.
    pub fn section(self: &Arc<Self>, text: bool) -> Section {
        *self.open() = Open { text, since: None };
        Section(Arc::clone(self))
    }

    /// `operation`, whose waits for a model ([`unless_asked`]) are this
    /// dictation's. On the heap, as in [`unless_asked`]: a dictation's end is
    /// one future in another, and each one more on the stack may be too many
    /// for a thread's.
    pub fn scope<F: Future>(self: &Arc<Self>, operation: F) -> impl Future<Output = F::Output> {
        WAITING.scope(Arc::clone(self), Box::pin(operation))
    }

    /// [`Self::scope`] for a call that blocks its thread.
    pub fn scope_blocking<R>(self: &Arc<Self>, operation: impl FnOnce() -> R) -> R {
        WAITING.sync_scope(Arc::clone(self), operation)
    }

    fn open(&self) -> std::sync::MutexGuard<'_, Open> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_offered(&self, offered: &Option<Arc<Waiting>>) -> bool {
        offered
            .as_deref()
            .is_some_and(|waiting| std::ptr::eq(waiting, self))
    }

    /// Offers the wait once it is due, and takes the offer back where a
    /// newer dictation has the overlay.
    fn look(self: &Arc<Self>) {
        let due = {
            let mut open = self.open();
            let since = *open.since.get_or_insert_with(Instant::now);
            open.text && since.elapsed() >= self.board.after
        };
        if !due || self.asked() {
            return;
        }
        if !self.offers.newest() {
            self.withdraw();
            return;
        }
        let begins = {
            let mut offered = self.board.offered();
            // Again under the lock: an ask may have come since.
            if self.asked() {
                return;
            }
            let begins = !self.is_offered(&offered);
            if begins {
                *offered = Some(Arc::clone(self));
            }
            begins
        };
        if begins {
            self.offers.told(true);
        }
        self.offers.still_offered();
    }

    /// Takes the offer back, if this wait is the one offered.
    fn withdraw(&self) {
        let ends = {
            let mut offered = self.board.offered();
            let ends = self.is_offered(&offered);
            if ends {
                *offered = None;
            }
            ends
        };
        if ends {
            self.offers.told(false);
        }
    }
}

/// See [`Waiting::section`].
#[must_use = "the wait is offered only until this is dropped"]
pub struct Section(Arc<Waiting>);

impl Drop for Section {
    fn drop(&mut self) {
        *self.0.open() = Open::default();
        self.0.withdraw();
    }
}

/// The person asked for the text instead of the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AskedFor;

/// Waits for `answer`, a language model's, until the dictation the task
/// belongs to is asked for its text: then `answer` is dropped, and its
/// request with it. Where it was asked before, `answer` isn't begun: its
/// first step may already send the request. Outside a dictation it waits for
/// `answer` alone.
pub async fn unless_asked<F: Future>(answer: F) -> Result<F::Output, AskedFor> {
    let Ok(waiting) = WAITING.try_with(Arc::clone) else {
        return Ok(Box::pin(answer).await);
    };
    if waiting.asked() {
        return Err(AskedFor);
    }
    let answer = Box::pin(answer);
    let asked = async {
        while !waiting.asked() {
            waiting.look();
            tokio::time::sleep(LOOK_EVERY).await;
        }
    };
    tokio::select! {
        biased;
        answer = answer => Ok(answer),
        () = asked => Err(AskedFor),
    }
}

/// Whether the dictation the task belongs to was asked for its text;
/// `false` outside one.
pub fn asked() -> bool {
    WAITING.try_with(|waiting| waiting.asked()).unwrap_or(false)
}

#[cfg(test)]
mod tests;

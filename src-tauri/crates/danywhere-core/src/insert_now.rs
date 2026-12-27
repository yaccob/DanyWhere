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
//! **Whose wait is offered** ([`Stand::chosen`]): dictations overlap, since
//! the next may begin while an older one's text is redone at its end. The
//! newest has the offer alone from its start until its text is in or it was
//! cancelled; then the oldest one still waiting has it, then the
//! next. One offer is never the next one's: each has a number
//! ([`Offer::turn`]), a click says which it saw, and one that comes too late
//! ends nothing. Between the offers of two dictations, and between the end
//! of the newest and an older one's offer, lies [`BETWEEN`], so that a click
//! aimed at the first, or at its ✕, doesn't meet the second in its place.
//!
//! **A cancel** ends the waits of the dictations it meets
//! ([`InsertNow::cancel`]): the newest while its flow works on it, else all
//! whose text is on its way in. An older one goes on when only a newer one is
//! cancelled ([`Waiting::cancelled_or`]).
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
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

use crate::transcription_coordinator::{Cancelling, DictationPhase};

/// How long a dictation waits for a language model before "Insert" is
/// offered: longer than a short dictation's answer takes.
pub const OFFER_AFTER: Duration = Duration::from_secs(5);

/// How often a wait looks whether it was asked or is due, as a cancel is
/// looked for (`cancellation`).
const LOOK_EVERY: Duration = Duration::from_millis(25);

/// How long nothing is offered between the offers of two dictations: longer
/// than a click takes from the look at the button.
pub const BETWEEN: Duration = Duration::from_secs(1);

/// What a dictation's wait needs of the app.
pub trait Offers: Send + Sync {
    /// The newest recording session.
    fn newest(&self) -> u64;
    /// Whether that one records or is worked on and wasn't cancelled
    /// ([`under_way`]); no longer once its text is on its way in.
    fn busy(&self) -> bool;
    /// What is offered changed. Told outside the board's lock, so two
    /// changes may arrive in the wrong order: the higher
    /// [`turn`](Offer::turn) holds.
    fn told(&self, offer: Offer);
    /// `offer` stands and waits on: told at every look, for what an ask
    /// needs to know of the moment before it. `older`: it is of an older
    /// dictation than the newest, which has the overlay no longer.
    fn still_offered(&self, _offer: Offer, _older: bool) {}
}

/// Whether the newest dictation keeps an older one from the offer in
/// `phase`: it starts, records visibly, or its flow works on it. A key only
/// tapped shows nothing and keeps nobody.
pub fn under_way(phase: DictationPhase) -> bool {
    match phase {
        DictationPhase::Starting
        | DictationPhase::Recording { shown: true, .. }
        | DictationPhase::Processing {
            cancelled: false, ..
        } => true,
        DictationPhase::Idle
        | DictationPhase::Recording { shown: false, .. }
        | DictationPhase::Processing {
            cancelled: true, ..
        }
        | DictationPhase::Inserting => false,
    }
}

/// What the board offers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Offer {
    /// Counts the changes of what is offered: the number of this offer,
    /// which a click on it names ([`InsertNow::ask`]).
    pub turn: u32,
    /// Something is offered.
    pub stands: bool,
}

/// A dictation whose wait nobody can end.
struct Nobody;

impl Offers for Nobody {
    fn newest(&self) -> u64 {
        u64::MAX
    }
    fn busy(&self) -> bool {
        true
    }
    fn told(&self, _offer: Offer) {}
}

struct Board {
    after: Duration,
    between: Duration,
    stand: Mutex<Stand>,
}

#[derive(Default)]
struct Stand {
    turn: u32,
    offered: Option<Arc<Waiting>>,
    /// The dictations not over yet, each with how many hold it
    /// ([`Waiting::held`]).
    live: Vec<(Arc<Waiting>, u32)>,
    /// Whose offer ended last, or which dictation did as the newest or was
    /// cancelled as that, and when.
    last: Option<(u64, Instant)>,
}

impl Stand {
    fn offer(&self) -> Offer {
        Offer {
            turn: self.turn,
            stands: self.offered.is_some(),
        }
    }

    /// Whose wait is to be offered now (the module's rule). `newest` and
    /// `busy` as [`Offers`] says them.
    fn chosen(
        &self,
        newest: u64,
        busy: bool,
        after: Duration,
        between: Duration,
    ) -> Option<Arc<Waiting>> {
        let mut live = self.live.iter().map(|(waiting, _)| waiting);
        let newest_live = live
            .clone()
            .find(|waiting| waiting.session == newest && !waiting.cancelled());
        let chosen = if busy || newest_live.is_some() {
            newest_live.filter(|waiting| waiting.due(after))
        } else {
            // The live ones stand in the order of their recordings.
            live.find(|waiting| waiting.due(after))
        }?;
        let too_soon = self
            .last
            .is_some_and(|(session, ended)| session != chosen.session && ended.elapsed() < between);
        (!too_soon).then(|| Arc::clone(chosen))
    }

    /// Offers `next` from now on; whether that is a change.
    fn put(&mut self, next: Option<Arc<Waiting>>) -> bool {
        let same = match (&self.offered, &next) {
            (Some(one), Some(other)) => Arc::ptr_eq(one, other),
            (None, None) => true,
            _ => false,
        };
        if same {
            return false;
        }
        if let Some(before) = std::mem::replace(&mut self.offered, next) {
            self.last = Some((before.session, Instant::now()));
            // Never from one to the next at once.
            if self
                .offered
                .as_ref()
                .is_some_and(|now| now.session != before.session)
            {
                self.offered = None;
            }
        }
        self.turn = self.turn.wrapping_add(1);
        true
    }

    fn offers(&self, waiting: &Waiting) -> bool {
        self.offered
            .as_deref()
            .is_some_and(|offered| std::ptr::eq(offered, waiting))
    }
}

impl Board {
    fn stand(&self) -> MutexGuard<'_, Stand> {
        self.stand.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Offers whose turn it is, asked by any dictation that waits.
    fn look(&self, offers: &dyn Offers) {
        let (busy, newest) = (offers.busy(), offers.newest());
        let (changed, offer, older) = {
            let mut stand = self.stand();
            let next = stand.chosen(newest, busy, self.after, self.between);
            let changed = stand.put(next);
            let older = stand
                .offered
                .as_ref()
                .is_some_and(|offered| offered.session != newest);
            (changed, stand.offer(), older)
        };
        if changed {
            offers.told(offer);
        }
        if offer.stands {
            offers.still_offered(offer, older);
        }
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
    /// A board that offers a wait once it has lasted `after`, with
    /// [`BETWEEN`] between two dictations' offers, or `after` where that is
    /// shorter (tests).
    pub fn offering_after(after: Duration) -> Self {
        Self(Arc::new(Board {
            after,
            between: BETWEEN.min(after),
            stand: Mutex::default(),
        }))
    }

    /// The wait of the dictation of recording session `session`.
    pub fn waiting(&self, session: u64, offers: impl Offers + 'static) -> Arc<Waiting> {
        Arc::new(Waiting {
            board: Arc::clone(&self.0),
            offers: Box::new(offers),
            session,
            open: Mutex::new(Open::default()),
            asked: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            delivers: AtomicBool::new(false),
        })
    }

    /// What is offered now.
    pub fn offer(&self) -> Offer {
        self.0.stand().offer()
    }

    /// The recording session whose dictation is offered now.
    #[cfg(test)]
    pub fn offered_session(&self) -> Option<u64> {
        let stand = self.0.stand();
        stand.offered.as_ref().map(|waiting| waiting.session)
    }

    /// The person asks for the text of the dictation offered as `turn`
    /// ([`Offer::turn`]); whether that offer still stood. A second ask, one
    /// that comes after the answer, and one of an offer that gave way to
    /// another do nothing.
    pub fn ask(&self, turn: u32) -> bool {
        let (waiting, offer) = {
            let mut stand = self.0.stand();
            if stand.turn != turn {
                return false;
            }
            let Some(waiting) = stand.offered.clone() else {
                return false;
            };
            // Under the lock, which its end takes too (`Waiting::withdraw`).
            waiting.asked.store(true, Ordering::SeqCst);
            stand.put(None);
            (waiting, stand.offer())
        };
        log::info!("Insert was asked for: the dictation no longer waits for the language model");
        waiting.offers.told(offer);
        true
    }

    /// The person cancelled what `cancelling` says, `newest` being the
    /// newest recording session: the dictation the flow works on, or every
    /// one whose text is on its way in. Their waits end and their texts
    /// don't go in; a recording that is dropped takes none along.
    pub fn cancel(&self, cancelling: &Cancelling, newest: u64) {
        let ended = {
            let mut stand = self.0.stand();
            if cancelling.recording || cancelling.processing {
                // Its ✕ stood where an older one's comes next.
                stand.last = Some((newest, Instant::now()));
            }
            for (waiting, _) in &stand.live {
                if cancelling.inserting || (cancelling.processing && waiting.session == newest) {
                    waiting.cancelled.store(true, Ordering::SeqCst);
                }
            }
            let ended = stand.offered.clone().filter(|offered| offered.cancelled());
            ended.map(|waiting| {
                stand.put(None);
                (waiting, stand.offer())
            })
        };
        if let Some((waiting, offer)) = ended {
            waiting.offers.told(offer);
        }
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
    session: u64,
    open: Mutex<Open>,
    asked: AtomicBool,
    cancelled: AtomicBool,
    /// Its text is on its way in ([`Self::delivers`]).
    delivers: AtomicBool,
}

tokio::task_local! {
    /// The dictation's wait the running task belongs to ([`Waiting::scope`]).
    static WAITING: Arc<Waiting>;
}

impl Waiting {
    /// One nobody can end, for ports without an overlay and a tray.
    pub fn never_offered() -> Arc<Self> {
        InsertNow::default().waiting(0, Nobody)
    }

    /// The dictation waits for no model any more: it was asked for its text,
    /// or cancelled.
    pub fn asked(&self) -> bool {
        self.asked.load(Ordering::SeqCst) || self.cancelled()
    }

    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// The dictation is under way until the result is dropped: as the newest
    /// it keeps the offer from older ones, also while it waits for nothing.
    pub fn held(self: &Arc<Self>) -> Held {
        let mut stand = self.board.stand();
        match stand
            .live
            .iter_mut()
            .find(|(waiting, _)| Arc::ptr_eq(waiting, self))
        {
            Some((_, holds)) => *holds += 1,
            None => {
                let at = stand
                    .live
                    .partition_point(|(waiting, _)| waiting.session <= self.session);
                stand.live.insert(at, (Arc::clone(self), 1));
            }
        }
        Held(Arc::clone(self))
    }

    /// Its flow ended and its text is on its way in, until the result is
    /// dropped: the next dictation may begin, and what is cancelled of that
    /// one is no longer this one's ([`Self::cancelled_or`]).
    pub fn delivers(self: &Arc<Self>) -> Held {
        self.delivers.store(true, Ordering::SeqCst);
        self.held()
    }

    /// Whether the dictation was cancelled: by a cancel that met it
    /// ([`InsertNow::cancel`]) or, until its text is on its way in, by any
    /// `since` its recording ended.
    pub fn cancelled_or(&self, since: impl FnOnce() -> bool) -> bool {
        self.cancelled() || (!self.delivers.load(Ordering::SeqCst) && since())
    }

    /// The dictation may wait for a model until the result is dropped; the
    /// time to the offer counts from the first wait in it. `text`: whether
    /// there is a text to insert; without one nothing is offered, since the
    /// answer would be lost for nothing.
    pub fn section(self: &Arc<Self>, text: bool) -> Section {
        *self.open() = Open { text, since: None };
        Section(self.held())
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

    /// It has waited `after` with a text to insert, and still does.
    fn due(&self, after: Duration) -> bool {
        let open = self.open();
        let long = open.since.is_some_and(|since| since.elapsed() >= after);
        open.text && long && !self.asked()
    }

    /// Counts its wait, and has the board offer whose turn it is.
    fn look(&self) {
        self.open().since.get_or_insert_with(Instant::now);
        self.board.look(self.offers.as_ref());
    }

    /// Takes the offer back, if this wait is the one offered.
    fn withdraw(&self) {
        let offer = {
            let mut stand = self.board.stand();
            if !stand.offers(self) {
                return;
            }
            stand.put(None);
            stand.offer()
        };
        self.offers.told(offer);
    }
}

/// See [`Waiting::held`].
#[must_use = "the dictation is under way only until this is dropped"]
pub struct Held(Arc<Waiting>);

impl Drop for Held {
    fn drop(&mut self) {
        let newest = self.0.offers.newest() == self.0.session;
        let over = {
            let mut stand = self.0.board.stand();
            let at = stand
                .live
                .iter()
                .position(|(waiting, _)| Arc::ptr_eq(waiting, &self.0));
            at.is_some_and(|at| {
                stand.live[at].1 -= 1;
                let over = stand.live[at].1 == 0;
                if over {
                    stand.live.remove(at);
                    // Its ✕ stood where an older one's comes next.
                    if newest && stand.offered.is_none() {
                        stand.last = Some((self.0.session, Instant::now()));
                    }
                }
                over
            })
        };
        if over {
            self.0.withdraw();
        }
    }
}

/// See [`Waiting::section`].
#[must_use = "the wait is offered only until this is dropped"]
pub struct Section(Held);

impl Drop for Section {
    fn drop(&mut self) {
        let waiting = &self.0 .0;
        *waiting.open() = Open::default();
        waiting.withdraw();
    }
}

/// The person asked for the text instead of the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AskedFor;

/// Waits for `answer`, a language model's, until the dictation the task
/// belongs to is asked for its text or cancelled: then `answer` is dropped, and its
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

/// Whether the dictation the task belongs to was asked for its text or
/// cancelled, so that nothing of it begins to wait for a model;
/// `false` outside one.
pub fn asked() -> bool {
    WAITING.try_with(|waiting| waiting.asked()).unwrap_or(false)
}

#[cfg(test)]
mod tests;

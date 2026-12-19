//! DanyWhere: the turn pastes take ([`PasteLock`]), handed out in the
//! order of the waiting, with a limit on the wait: a paste says how long it
//! may hold the turn (a typing tool's time for its text,
//! `danywhere_core::delivery::insert_limit`), and the one waiting for it
//! waits that long and [`Waits::beyond`] more, never for ever. A turn held
//! by what says nothing (the person's copy, a paste's restore, each short)
//! is waited for [`Waits::at_least`] from the moment that holder took it.
//! One that waited in vain fails, so its dictation says that its text
//! wasn't pasted instead of waiting while the keys typed meanwhile go out.
//!
//! The order matters to "Forward Typed Keys": a dictation's paste tells
//! how long its wait may still last whenever another holder takes the
//! turn before it, and its own limit once the turn is its own
//! (`typed_keys::Keeper::on_step`), so the keys typed meanwhile wait for
//! its text, and the texts go in in the order their pastes began to wait
//! (the deliveries' turn before it, `end_run::DeliveryTurn`, hands them on
//! in the order their texts were ready, which need not be the order of
//! the recordings). The person's copy and a paste's restore wait in that
//! order too, each holder before them by what it said
//! ([`PasteLock::take_plain_within`]), so neither ever goes between a
//! paste's write to the clipboard and its keys while that paste keeps to
//! its word.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long a paste waits for the turn beyond what its holder said.
#[derive(Debug, Clone, Copy)]
pub struct Waits {
    /// At least, from the moment the holder took the turn, whatever it
    /// said (and for one that said nothing).
    pub at_least: Duration,
    /// Past the moment the holder said it would be done.
    pub beyond: Duration,
}

/// The waits of a dictation's paste: the deliveries' turn's wait at least,
/// and a few seconds past the holder's limit.
pub const PASTE_WAITS: Waits = Waits {
    at_least: danywhere_core::end_run::TURN_WAIT,
    beyond: Duration::from_secs(5),
};

/// The turn pastes take: who holds it since when and until when it said,
/// and who waits for it, in order.
#[derive(Debug, Default)]
pub struct PasteLock {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct State {
    holder: Option<Holder>,
    /// The tickets of the waits, the first one's turn next.
    waiting: VecDeque<u64>,
    next_ticket: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Holder {
    since: Instant,
    /// Until when it said it may hold the turn; `None`: it said nothing.
    until: Option<Instant>,
}

impl Holder {
    /// Until when a paste waits for this holder by `waits`.
    fn waited_until(&self, waits: Waits) -> Instant {
        let least = self.since + waits.at_least;
        self.until
            .map_or(least, |until| least.max(until + waits.beyond))
    }
}

/// The turn, held until dropped.
pub struct PasteTurn<'a> {
    owner: &'a PasteLock,
}

impl Drop for PasteTurn<'_> {
    fn drop(&mut self) {
        self.owner.state().holder = None;
        self.owner.changed.notify_all();
    }
}

impl PasteLock {
    pub const fn new() -> Self {
        Self {
            state: Mutex::new(State {
                holder: None,
                waiting: VecDeque::new(),
                next_ticket: 0,
            }),
            changed: Condvar::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The turn for what takes it without a limit and says nothing of how
    /// long it holds it (a paste's restore): waits for it, in its order, as
    /// long as it takes.
    pub fn take_plain(&self) -> PasteTurn<'_> {
        let mut state = self.state();
        let ticket = state.enqueue();
        loop {
            if state.its_turn(ticket) {
                return self.hand_over(state, None);
            }
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// The turn for what says nothing of how long it holds it, if nobody
    /// holds it now nor waits for it.
    pub fn try_take_plain(&self) -> Option<PasteTurn<'_>> {
        let mut state = self.state();
        if state.holder.is_some() || !state.waiting.is_empty() {
            return None;
        }
        state.holder = Some(Holder {
            since: Instant::now(),
            until: None,
        });
        Some(PasteTurn { owner: self })
    }

    /// The turn for what says nothing of how long it holds it (the
    /// person's copy, a paste's restore), in its order among those that
    /// wait, or `None` once a holder keeps the turn past what `waits` allow
    /// by what it said: never because of how many waited before it, each
    /// of which is waited for by its own word.
    pub fn take_plain_within(&self, waits: Waits) -> Option<PasteTurn<'_>> {
        self.wait_for_turn(None, waits, &|_| {}).ok()
    }

    /// How many wait for the turn now.
    #[cfg(test)]
    pub(crate) fn waiting(&self) -> usize {
        self.state().waiting.len()
    }

    /// The turn for a paste that may hold it `may_take`, once those that
    /// waited before it are done, or an error where a holder keeps it past
    /// what `waits` allow. `told` hears how long the wait may still last
    /// whenever that changes (another holder took the turn), and
    /// `may_take` once the turn is taken; never while the lock's own state
    /// is locked.
    pub fn take(
        &self,
        may_take: Duration,
        waits: Waits,
        told: &dyn Fn(Duration),
    ) -> Result<PasteTurn<'_>, String> {
        let begun = Instant::now();
        self.wait_for_turn(Some(may_take), waits, told)
            .map_err(|()| {
                log::warn!(
                    "An earlier paste still holds its turn after {} ms, past its own limit; this one isn't pasted",
                    begun.elapsed().as_millis()
                );
                format!(
                    "an earlier paste still ran after {} s",
                    begun.elapsed().as_secs()
                )
            })
    }

    /// Waits in order for the turn, for what says it may hold it
    /// `may_take` (`None`: says nothing), as [`PasteLock::take`] describes;
    /// `Err` where a holder keeps it past what `waits` allow.
    fn wait_for_turn(
        &self,
        may_take: Option<Duration>,
        waits: Waits,
        told: &dyn Fn(Duration),
    ) -> Result<PasteTurn<'_>, ()> {
        let mut state = self.state();
        let ticket = state.enqueue();
        // Declared after `state`: dropped while the state is unlocked, on
        // every way out (`told` may panic only then).
        let _leaves = Leaves { lock: self, ticket };
        let mut told_for: Option<Holder> = None;
        loop {
            let now = Instant::now();
            if state.its_turn(ticket) {
                let turn = self.hand_over(state, may_take.and_then(|m| now.checked_add(m)));
                if let Some(may_take) = may_take {
                    told(may_take);
                }
                return Ok(turn);
            }
            // While the turn passes from one holder to the next nobody
            // holds it for a moment: wait for the next one's word.
            let Some(holder) = state.holder else {
                state = self
                    .changed
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            let until = holder.waited_until(waits);
            if now >= until {
                // Unlocked before its ticket leaves the queue.
                drop(state);
                return Err(());
            }
            if told_for != Some(holder) {
                told_for = Some(holder);
                drop(state);
                told(until - now);
                state = self.state();
                continue;
            }
            state = self
                .changed
                .wait_timeout(state, until - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Gives the turn to the first that waits, with what it said, and
    /// wakes those behind it: each hears of the new holder (`told`) and
    /// waits for it by what it said, not until it gives the turn back.
    fn hand_over<'a>(
        &'a self,
        mut state: MutexGuard<'a, State>,
        until: Option<Instant>,
    ) -> PasteTurn<'a> {
        state.waiting.pop_front();
        state.holder = Some(Holder {
            since: Instant::now(),
            until,
        });
        let behind = !state.waiting.is_empty();
        drop(state);
        if behind {
            self.changed.notify_all();
        }
        PasteTurn { owner: self }
    }
}

/// A wait that ends, however it ends: its ticket leaves the queue, so the
/// next one's turn comes (a wait that gave up, or a caller's `told` that
/// panicked). A ticket whose turn came left it already.
struct Leaves<'a> {
    lock: &'a PasteLock,
    ticket: u64,
}

impl Drop for Leaves<'_> {
    fn drop(&mut self) {
        let mut state = self.lock.state();
        let before = state.waiting.len();
        state.waiting.retain(|waiting| *waiting != self.ticket);
        let left = state.waiting.len() != before;
        drop(state);
        if left {
            self.lock.changed.notify_all();
        }
    }
}

impl State {
    fn enqueue(&mut self) -> u64 {
        let ticket = self.next_ticket;
        self.next_ticket = self.next_ticket.wrapping_add(1);
        self.waiting.push_back(ticket);
        ticket
    }

    /// Whether `ticket` takes the turn now: nobody holds it, and nobody
    /// waited before it.
    fn its_turn(&self, ticket: u64) -> bool {
        self.holder.is_none() && self.waiting.front() == Some(&ticket)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::sync::Arc;

    const WAITS: Waits = Waits {
        at_least: Duration::from_millis(100),
        beyond: Duration::from_millis(100),
    };

    /// Takes the turn on another thread, saying it may hold it `may_take`,
    /// and holds it `holds`.
    fn held_elsewhere(
        lock: &Arc<PasteLock>,
        may_take: Option<Duration>,
        holds: Duration,
    ) -> std::thread::JoinHandle<()> {
        let lock = Arc::clone(lock);
        let (taken, is_taken) = mpsc::channel();
        let holder = std::thread::spawn(move || {
            match may_take {
                Some(may_take) => {
                    let _turn = lock.take(may_take, WAITS, &|_| {}).unwrap();
                    taken.send(()).unwrap();
                    std::thread::sleep(holds);
                }
                None => {
                    let _plain = lock.take_plain();
                    taken.send(()).unwrap();
                    std::thread::sleep(holds);
                }
            };
        });
        is_taken.recv().unwrap();
        holder
    }

    /// How the next paste's wait ends, and after how long; `None` where it
    /// didn't end within `patience`.
    fn next_waits(lock: &Arc<PasteLock>, patience: Duration) -> Option<(bool, Duration)> {
        next_waits_by(lock, patience, WAITS)
    }

    /// [`next_waits`] with its own `waits`.
    fn next_waits_by(
        lock: &Arc<PasteLock>,
        patience: Duration,
        waits: Waits,
    ) -> Option<(bool, Duration)> {
        let lock = Arc::clone(lock);
        let (done, ended) = mpsc::channel();
        std::thread::spawn(move || {
            let begun = Instant::now();
            let took = lock.take(Duration::from_secs(1), waits, &|_| {}).is_ok();
            let _ = done.send((took, begun.elapsed()));
        });
        ended.recv_timeout(patience).ok()
    }

    #[test]
    fn a_paste_waits_for_the_one_before_it_as_long_as_that_one_may_take() {
        let lock = Arc::new(PasteLock::new());
        let holder = held_elsewhere(
            &lock,
            Some(Duration::from_secs(2)),
            Duration::from_millis(400),
        );
        let (took, after) = next_waits(&lock, Duration::from_secs(5)).expect("it ended");
        holder.join().unwrap();
        assert!(took, "gave up after {after:?}");
        assert!(after >= Duration::from_millis(300), "{after:?}");
    }

    #[test]
    fn a_paste_behind_one_that_hangs_past_its_limit_gives_up() {
        let lock = Arc::new(PasteLock::new());
        let _holder = held_elsewhere(
            &lock,
            Some(Duration::from_millis(200)),
            Duration::from_secs(4),
        );
        let (took, after) = next_waits(&lock, Duration::from_secs(2))
            .expect("waits for a paste that hangs as long as it hangs");
        assert!(!took);
        // Its holder's 200 ms and the wait beyond them, never sooner.
        assert!(after >= Duration::from_millis(250), "{after:?}");
        assert!(after < Duration::from_millis(1500), "{after:?}");
    }

    // The least wait counts from the moment the holder took the turn,
    // which lies before the wait began: the wait gives up no sooner than
    // that moment and the least wait, measured from a moment before it.
    #[test]
    fn a_paste_behind_a_holder_that_says_nothing_gives_up_after_the_least_wait() {
        let lock = Arc::new(PasteLock::new());
        let before_the_holder_took = Instant::now();
        let _holder = held_elsewhere(&lock, None, Duration::from_secs(4));
        let (done, ended) = mpsc::channel();
        {
            let lock = Arc::clone(&lock);
            std::thread::spawn(move || {
                let took = lock.take(Duration::from_secs(1), WAITS, &|_| {}).is_ok();
                let _ = done.send((took, Instant::now()));
            });
        }
        let (took, at) = ended
            .recv_timeout(Duration::from_secs(2))
            .expect("waits for a copy that hangs as long as it hangs");
        assert!(!took);
        let after = at - before_the_holder_took;
        assert!(after >= WAITS.at_least, "{after:?}");
    }

    // A paste waited longer than the least wait behind a healthy holder that
    // said how long it may take. When that one gives the turn back, a
    // holder that says nothing gets it first for a moment (a paste's
    // restore, which waits for it without a limit). The least wait counts
    // from the moment that holder took the turn, so the paste waits for it
    // and takes the turn after it.
    #[test]
    fn a_paste_that_waited_long_outlasts_a_short_holder_that_says_nothing() {
        // A least wait of a second, far beyond the restore's 50 ms however
        // busy the machine, and a healthy paste held longer than that.
        let waits = Waits {
            at_least: Duration::from_secs(1),
            beyond: Duration::from_millis(100),
        };
        let lock = Arc::new(PasteLock::new());
        let holder = held_elsewhere(
            &lock,
            Some(Duration::from_secs(5)),
            Duration::from_millis(1300),
        );
        // The restore: waits for the turn as `clipboard_restore` does, and
        // holds it for 50 ms.
        let restore = {
            let lock = Arc::clone(&lock);
            std::thread::spawn(move || {
                let _plain = lock.take_plain();
                std::thread::sleep(Duration::from_millis(50));
            })
        };
        std::thread::sleep(Duration::from_millis(50));
        let told = std::sync::Mutex::new(Vec::new());
        let begun = Instant::now();
        let took = lock
            .take(Duration::from_secs(1), waits, &|limit| {
                told.lock().unwrap().push(limit)
            })
            .is_ok();
        let after = begun.elapsed();
        holder.join().unwrap();
        restore.join().unwrap();
        assert!(
            took,
            "gave up after {after:?} behind a holder of 50 ms, having waited for a healthy paste"
        );
        // It heard of the restore's turn, which says nothing (the least
        // wait from its take), between the paste's and its own: so it did
        // wait behind the holder that says nothing, and outlasted it.
        let told = told.into_inner().unwrap();
        assert_eq!(told.len(), 3, "{told:?}");
        assert!(
            told[1] <= waits.at_least && told[1] > waits.at_least / 2,
            "{told:?}"
        );
    }

    /// Two pastes wait behind a holder that says it may take 5 s and holds
    /// the turn `holds`, and until both wait; the second begins to wait
    /// `apart` after the first is in the queue. Each says 5 s too and holds
    /// the turn 10 ms. Returns who took it first (`None`: neither), and the
    /// waits that gave up, each with how long it had waited.
    ///
    /// Who waits is known from the lock's count of the waiting, never from
    /// a sleep: on a busy machine a thread may start or run far later than
    /// asked, and a holder that gave the turn back before the second waited
    /// would leave it a scene other than the one meant. A wait gives up
    /// only behind a holder that kept the turn past its word, so each word
    /// is far longer than a holder that keeps it may ever be kept from
    /// running.
    fn two_wait(holds: Duration, apart: Duration) -> (Option<&'static str>, Vec<Duration>) {
        const SAYS: Duration = Duration::from_secs(5);
        let lock = Arc::new(PasteLock::new());
        let (release, released) = mpsc::channel::<()>();
        let (taken, is_taken) = mpsc::channel();
        let holder = {
            let lock = Arc::clone(&lock);
            std::thread::spawn(move || {
                let _turn = lock.take(SAYS, WAITS, &|_| {}).unwrap();
                taken.send(Instant::now()).unwrap();
                released.recv().unwrap();
            })
        };
        let holder_took = is_taken.recv().unwrap();
        let (took, order) = mpsc::channel();
        let waiter = |name: &'static str| {
            let (lock, took) = (Arc::clone(&lock), took.clone());
            std::thread::spawn(move || {
                let begun = Instant::now();
                match lock.take(SAYS, WAITS, &|_| {}) {
                    Ok(_turn) => {
                        took.send(name).unwrap();
                        std::thread::sleep(Duration::from_millis(10));
                        None
                    }
                    Err(_) => Some(begun.elapsed()),
                }
            })
        };
        // Until `count` wait, or one of `waiters` is done (a wait that gave
        // up, which the caller is to hear of rather than wait for ever).
        let waiting = |count: usize, waiters: &[&std::thread::JoinHandle<Option<Duration>>]| {
            while lock.waiting() < count && !waiters.iter().any(|thread| thread.is_finished()) {
                std::thread::yield_now();
            }
        };
        let first = waiter("first");
        waiting(1, &[&first]);
        std::thread::sleep(apart);
        let second = waiter("second");
        waiting(2, &[&first, &second]);
        std::thread::sleep(holds.saturating_sub(holder_took.elapsed()));
        release.send(()).unwrap();
        drop(took);
        holder.join().unwrap();
        let gave_up = [first, second]
            .into_iter()
            .filter_map(|thread| thread.join().unwrap())
            .collect();
        (order.recv().ok(), gave_up)
    }

    // `typed_keys::Keeper` holds each dictation by what its own wait and
    // paste tell; a paste that began to wait first types first, so the
    // dictations' texts go in in the order they waited, never one in the
    // middle of a wait another one began earlier.
    #[test]
    fn the_paste_that_waited_first_takes_the_turn_first() {
        let mut later_first = 0;
        for round in 0..60u32 {
            let holds = Duration::from_millis(30) + Duration::from_micros(700) * (round % 10);
            let (first, _) = two_wait(holds, Duration::from_millis(3));
            if first == Some("second") {
                later_first += 1;
            }
        }
        assert_eq!(
            later_first, 0,
            "of 60 times, the paste that began to wait 3 ms later took the turn first"
        );
    }

    // Every holder here says how long it may take and gives the turn back
    // long before: the first holds it 130 ms of its 5 s, longer than the
    // least wait, each of the two that wait 10 ms of its 5 s. No wait may
    // give up.
    #[test]
    fn no_paste_gives_up_behind_holders_that_keep_to_what_they_said() {
        let mut gave_up = Vec::new();
        for round in 0..60u32 {
            let holds = Duration::from_millis(130) + Duration::from_micros(700) * (round % 10);
            gave_up.extend(two_wait(holds, Duration::from_millis(3)).1);
        }
        assert!(
            gave_up.is_empty(),
            "of 120 waits, these gave up behind healthy holders, after {gave_up:?}"
        );
    }

    // A dictation's paste tells its keeper how long its wait may still last
    // (`typed_keys::Keeper::on_step`): at its beginning by the holder's
    // limit, again whenever another holder takes the turn before it, and
    // its own limit once the turn is its own, so the keys typed meanwhile
    // stay held exactly as long as its text may still come.
    //
    // Each step waits for the one before it to be done, never for a time:
    // the holders give the turn back only once the wait was told of them,
    // and the paste before this one is let wait first, so a thread a busy
    // machine keeps from running delays the test but never takes a holder
    // from what the wait hears. How long the wait may last is checked
    // against the moments around each take and each word.
    #[test]
    fn a_wait_tells_how_long_it_may_last_for_each_holder_and_the_turn_its_own_limit() {
        let lock = Arc::new(PasteLock::new());
        // The first holder says 20 s and holds the turn until let go.
        let (release_first, first_released) = mpsc::channel::<()>();
        let (taken, is_taken) = mpsc::channel();
        let before_the_first_took = Instant::now();
        let first = {
            let lock = Arc::clone(&lock);
            std::thread::spawn(move || {
                let _turn = lock.take(Duration::from_secs(20), WAITS, &|_| {}).unwrap();
                taken.send(()).unwrap();
                first_released.recv().unwrap();
            })
        };
        is_taken.recv().unwrap();
        let after_the_first_took = Instant::now();
        // Another paste waits before this one and holds the turn of the 30 s
        // it says until let go.
        let (release_before, before_released) = mpsc::channel::<()>();
        let (before_took, before_has_taken) = mpsc::channel();
        let before = {
            let lock = Arc::clone(&lock);
            std::thread::spawn(move || {
                let _turn = lock.take(Duration::from_secs(30), WAITS, &|_| {}).unwrap();
                before_took.send(()).unwrap();
                before_released.recv().unwrap();
            })
        };
        while lock.waiting() < 1 && !before.is_finished() {
            std::thread::yield_now();
        }
        // This paste: each word with the moment it came.
        let (word, words) = mpsc::channel::<(Duration, Instant)>();
        let (begun, has_begun) = mpsc::channel();
        let this = {
            let lock = Arc::clone(&lock);
            std::thread::spawn(move || {
                begun.send(Instant::now()).unwrap();
                lock.take(Duration::from_secs(1), WAITS, &|limit| {
                    word.send((limit, Instant::now())).unwrap()
                })
                .is_ok()
            })
        };
        let this_began = has_begun.recv().unwrap();
        let patience = Duration::from_secs(30);
        let (of_the_first, at_the_first) = words.recv_timeout(patience).expect("told of the first");
        let first_let_go = Instant::now();
        release_first.send(()).unwrap();
        before_has_taken.recv().unwrap();
        let (of_the_one_before, at_the_one_before) = words
            .recv_timeout(patience)
            .expect("told of the one before it");
        release_before.send(()).unwrap();
        let (own, _) = words.recv_timeout(patience).expect("told its own limit");
        assert!(this.join().unwrap());
        first.join().unwrap();
        before.join().unwrap();
        assert!(words.try_recv().is_err(), "told more than three times");
        let said_and_beyond = |said: u64| Duration::from_secs(said) + WAITS.beyond;
        // The first holder's 20 s and the wait beyond, less what passed
        // between its take and this wait's look, which lies between the
        // moments around them.
        assert!(
            of_the_first <= said_and_beyond(20).saturating_sub(this_began - after_the_first_took)
                && of_the_first
                    >= said_and_beyond(20).saturating_sub(at_the_first - before_the_first_took),
            "{of_the_first:?}"
        );
        // The one that waited before it: its 30 s and the wait beyond, less
        // what passed between its take, after the first was let go, and
        // this wait's look.
        assert!(
            of_the_one_before <= said_and_beyond(30)
                && of_the_one_before
                    >= said_and_beyond(30).saturating_sub(at_the_one_before - first_let_go),
            "{of_the_one_before:?}"
        );
        assert_eq!(own, Duration::from_secs(1));
    }

    // A paste whose turn is free at once tells only its own limit.
    #[test]
    fn a_free_turn_tells_only_its_own_limit() {
        let lock = PasteLock::new();
        let told = std::sync::Mutex::new(Vec::new());
        drop(
            lock.take(Duration::from_secs(7), WAITS, &|limit| {
                told.lock().unwrap().push(limit)
            })
            .unwrap(),
        );
        assert_eq!(told.into_inner().unwrap(), [Duration::from_secs(7)]);
    }

    #[test]
    fn a_turn_given_back_says_nothing_of_its_limit_any_more() {
        let lock = PasteLock::new();
        drop(lock.take(Duration::from_secs(60), WAITS, &|_| {}).unwrap());
        assert_eq!(lock.state().holder, None);
        assert!(lock.try_take_plain().is_some(), "free again");
    }

    // A caller whose `told` panics while it waits leaves the queue: the
    // pastes after it aren't kept waiting for a turn nobody takes.
    #[test]
    fn a_wait_that_panics_leaves_the_queue() {
        let lock = Arc::new(PasteLock::new());
        let holder = held_elsewhere(
            &lock,
            Some(Duration::from_secs(5)),
            Duration::from_millis(100),
        );
        let panicking = {
            let lock = Arc::clone(&lock);
            std::thread::spawn(move || {
                let _ = lock.take(Duration::from_secs(1), WAITS, &|_| panic!("told"));
            })
        };
        assert!(panicking.join().is_err());
        let (took, _) = next_waits(&lock, Duration::from_secs(5)).expect("it ended");
        holder.join().unwrap();
        assert!(took);
    }

    // The person's copy waits in the order of the waiting too: a copy
    // asked while one paste waits behind a holder takes the turn after
    // that paste and before a paste that began to wait after it, rather
    // than only once nobody waits any more (which a stream of pastes may
    // never leave it, so that it went over a paste after its time).
    #[test]
    fn a_copy_takes_its_turn_between_the_pastes_in_the_order_of_the_waiting() {
        let lock = Arc::new(PasteLock::new());
        let holder = held_elsewhere(
            &lock,
            Some(Duration::from_secs(5)),
            Duration::from_millis(100),
        );
        let (took, order) = mpsc::channel();
        let paste = |name: &'static str| {
            let (lock, took) = (Arc::clone(&lock), took.clone());
            std::thread::spawn(move || {
                let _turn = lock.take(Duration::from_secs(1), WAITS, &|_| {}).unwrap();
                took.send(name).unwrap();
                std::thread::sleep(Duration::from_millis(100));
            })
        };
        let first = paste("first paste");
        std::thread::sleep(Duration::from_millis(10));
        let copy = {
            let (lock, took) = (Arc::clone(&lock), took.clone());
            std::thread::spawn(move || {
                let turn = lock.take_plain_within(Waits {
                    at_least: Duration::from_secs(2),
                    beyond: Duration::ZERO,
                });
                took.send(if turn.is_some() {
                    "copy"
                } else {
                    "copy went over"
                })
                .unwrap();
            })
        };
        std::thread::sleep(Duration::from_millis(10));
        let second = paste("second paste");
        drop(took);
        for thread in [holder, first, copy, second] {
            thread.join().unwrap();
        }
        let order: Vec<_> = order.iter().collect();
        assert_eq!(order, ["first paste", "copy", "second paste"]);
    }

    // A copy that gave up behind a paste that keeps the turn past what it
    // said gets none and leaves the queue, so the pastes after it aren't
    // held up.
    #[test]
    fn a_copy_whose_time_ran_out_leaves_the_queue() {
        let lock = Arc::new(PasteLock::new());
        let holder = held_elsewhere(
            &lock,
            Some(Duration::from_millis(50)),
            Duration::from_millis(500),
        );
        let waits = Waits {
            at_least: Duration::from_millis(100),
            beyond: Duration::ZERO,
        };
        assert!(lock.take_plain_within(waits).is_none());
        assert!(lock.state().waiting.is_empty());
        holder.join().unwrap();
        assert!(lock.try_take_plain().is_some());
    }

    // The person's copy stands behind three pastes that each hold the turn
    // a while and keep to it: together they hold it longer than a copy
    // waits for one holder. The copy waits for each of them in turn and
    // takes the turn after the last, never in the middle of one (where it
    // would go between a paste's write to the clipboard and its keys).
    #[test]
    fn a_copy_behind_several_pastes_waits_for_each_that_keeps_to_its_limit() {
        let lock = Arc::new(PasteLock::new());
        let (release, released) = mpsc::channel::<()>();
        let (taken, is_taken) = mpsc::channel();
        let holder = {
            let lock = Arc::clone(&lock);
            std::thread::spawn(move || {
                let _turn = lock.take(Duration::from_secs(5), WAITS, &|_| {}).unwrap();
                taken.send(()).unwrap();
                released.recv().unwrap();
            })
        };
        is_taken.recv().unwrap();
        let (took, order) = mpsc::channel();
        let pastes: Vec<_> = ["first", "second", "third"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                let (theirs, took) = (Arc::clone(&lock), took.clone());
                let thread = std::thread::spawn(move || {
                    let _turn = theirs.take(Duration::from_secs(5), WAITS, &|_| {}).unwrap();
                    took.send(name).unwrap();
                    std::thread::sleep(Duration::from_millis(400));
                });
                while lock.waiting() < index + 1 {
                    std::thread::yield_now();
                }
                thread
            })
            .collect();
        let copy = {
            let (lock, took) = (Arc::clone(&lock), took.clone());
            std::thread::spawn(move || {
                let waits = Waits {
                    at_least: Duration::from_secs(1),
                    beyond: Duration::ZERO,
                };
                let turn = lock.take_plain_within(waits);
                took.send(if turn.is_some() {
                    "copy"
                } else {
                    "copy went over"
                })
                .unwrap();
            })
        };
        while lock.waiting() < 4 {
            std::thread::yield_now();
        }
        drop(took);
        release.send(()).unwrap();
        holder.join().unwrap();
        for thread in pastes {
            thread.join().unwrap();
        }
        copy.join().unwrap();
        let order: Vec<_> = order.iter().collect();
        assert_eq!(order, ["first", "second", "third", "copy"]);
    }

    // What says nothing waits for a holder that keeps the turn past what it
    // said no longer than `waits` allow, from that holder's take: then it
    // gets none, and leaves the queue.
    #[test]
    fn a_plain_wait_behind_a_holder_that_hangs_gives_up() {
        let lock = Arc::new(PasteLock::new());
        let begun = Instant::now();
        let _holder = held_elsewhere(
            &lock,
            Some(Duration::from_millis(100)),
            Duration::from_secs(3),
        );
        let waits = Waits {
            at_least: Duration::from_millis(50),
            beyond: Duration::from_millis(100),
        };
        assert!(lock.take_plain_within(waits).is_none());
        let after = begun.elapsed();
        assert!(after >= Duration::from_millis(200), "{after:?}");
        assert!(after < Duration::from_millis(2500), "{after:?}");
        assert_eq!(lock.waiting(), 0);
    }

    // A copy that finds the turn free but a paste waiting for it doesn't
    // take it before that paste.
    #[test]
    fn a_copy_never_takes_the_turn_before_a_paste_that_waits() {
        let lock = PasteLock::new();
        let mut state = lock.state();
        let _ticket = state.enqueue();
        drop(state);
        assert!(lock.try_take_plain().is_none());
    }

    // --- Probes of the reading after the fifth round ---

    /// Three in a row: a holder that says 5 s and holds the turn until both
    /// others wait (a sleep of a few milliseconds may last far longer on a
    /// busy machine, and a wait that began after the holder left rightly
    /// hears of one holder less), a
    /// first wait whose `told` takes 300 ms (so the turn is free and nobody's
    /// for a moment, as it is whenever the one behind runs before the first
    /// in line), which then holds the turn `first_holds` of the 1 s it
    /// says, and a second wait behind it. Returns what the second wait was
    /// told, and how it ended after how long (`None`: not within 2.5 s).
    fn behind_the_first_in_line(
        first_holds: Duration,
    ) -> (Vec<Duration>, Option<(bool, Duration)>) {
        let lock = Arc::new(PasteLock::new());
        let (release, released) = mpsc::channel::<()>();
        let (taken, is_taken) = mpsc::channel();
        let holder = {
            let lock = Arc::clone(&lock);
            std::thread::spawn(move || {
                let _turn = lock.take(Duration::from_secs(5), WAITS, &|_| {}).unwrap();
                taken.send(()).unwrap();
                released.recv().unwrap();
            })
        };
        is_taken.recv().unwrap();
        let first = {
            let lock = Arc::clone(&lock);
            std::thread::spawn(move || {
                let slow_once = std::sync::atomic::AtomicBool::new(true);
                let _turn = lock
                    .take(Duration::from_secs(1), WAITS, &|_| {
                        if slow_once.swap(false, std::sync::atomic::Ordering::SeqCst) {
                            std::thread::sleep(Duration::from_millis(300));
                        }
                    })
                    .unwrap();
                std::thread::sleep(first_holds);
            })
        };
        while lock.state().waiting.is_empty() {
            std::thread::yield_now();
        }
        let told = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (done, ended) = mpsc::channel();
        {
            let (lock, told) = (Arc::clone(&lock), Arc::clone(&told));
            std::thread::spawn(move || {
                let begun = Instant::now();
                let took = lock
                    .take(Duration::from_secs(1), WAITS, &|limit| {
                        told.lock().unwrap().push(limit)
                    })
                    .is_ok();
                let _ = done.send((took, begun.elapsed()));
            });
        }
        while lock.state().waiting.len() < 2 {
            std::thread::yield_now();
        }
        // The holder gives the turn back while the first is still in its
        // slow `told`.
        release.send(()).unwrap();
        let ended = ended.recv_timeout(Duration::from_millis(2500)).ok();
        let told = told.lock().unwrap().clone();
        holder.join().unwrap();
        // The first is left to end by itself; it holds no longer than 4 s.
        drop(first);
        (told, ended)
    }

    // The module's promise: a wait is told "whenever another holder takes
    // the turn before it". Here the first in line takes it while the second
    // already saw the turn free: the second is to hear of that holder (its
    // 1 s and the wait beyond) before its own limit.
    #[test]
    fn probe_a_wait_hears_of_the_first_in_line_taking_the_turn_before_it() {
        let (told, ended) = behind_the_first_in_line(Duration::from_millis(150));
        assert!(matches!(ended, Some((true, _))), "{ended:?}");
        assert_eq!(
            told.len(),
            3,
            "told of the first holder, of the one before it in line, and its own limit: {told:?}"
        );
        assert!(told[1] <= Duration::from_millis(1100), "{told:?}");
    }

    // The module's promise: "never for ever". The first in line takes the
    // turn and hangs far past the 1 s it said; the one behind it gives up
    // 1 s and the wait beyond after that, not when the turn comes back.
    #[test]
    fn probe_a_wait_behind_the_first_in_line_that_hangs_gives_up() {
        let (told, ended) = behind_the_first_in_line(Duration::from_secs(4));
        let (took, after) = ended.unwrap_or_else(|| {
            panic!("still waiting after 2.5 s behind a paste that said 1 s; told {told:?}")
        });
        assert!(!took, "took the turn after {after:?}");
    }

    // Without a slow `told`: how often the second in line never hears of
    // the first one's hold when both are woken by the same release. The
    // holder gives the turn back only once both wait (a sleep of a few
    // milliseconds may last far longer on a busy machine, and a wait that
    // began after the first holder left rightly hears of one holder less).
    #[test]
    fn probe_every_wait_hears_of_each_holder_before_it() {
        let mut unheard = Vec::new();
        for round in 0..40u32 {
            let lock = Arc::new(PasteLock::new());
            let (release, released) = mpsc::channel::<()>();
            let (taken, is_taken) = mpsc::channel();
            let holder = {
                let lock = Arc::clone(&lock);
                std::thread::spawn(move || {
                    let _turn = lock.take(Duration::from_secs(5), WAITS, &|_| {}).unwrap();
                    taken.send(()).unwrap();
                    released.recv().unwrap();
                })
            };
            is_taken.recv().unwrap();
            let first = {
                let lock = Arc::clone(&lock);
                std::thread::spawn(move || {
                    let _turn = lock.take(Duration::from_secs(3), WAITS, &|_| {}).unwrap();
                    std::thread::sleep(Duration::from_millis(40));
                })
            };
            while lock.state().waiting.is_empty() {
                std::thread::yield_now();
            }
            let second = {
                let lock = Arc::clone(&lock);
                std::thread::spawn(move || {
                    let told = std::sync::Mutex::new(Vec::new());
                    let took = lock
                        .take(Duration::from_secs(1), WAITS, &|limit| {
                            told.lock().unwrap().push(limit)
                        })
                        .is_ok();
                    (took, told.into_inner().unwrap())
                })
            };
            while lock.state().waiting.len() < 2 {
                std::thread::yield_now();
            }
            // Both are told of the holder before they sleep; give the
            // second one's `told` a moment, then the turn back, varied.
            std::thread::sleep(Duration::from_micros(700) * (round % 10));
            release.send(()).unwrap();
            holder.join().unwrap();
            first.join().unwrap();
            let (took, told) = second.join().unwrap();
            assert!(took);
            if told.len() < 3 {
                unheard.push(told);
            }
        }
        assert!(
            unheard.is_empty(),
            "of 40 times, the second in line never heard that the first took the turn: {unheard:?}"
        );
    }
}

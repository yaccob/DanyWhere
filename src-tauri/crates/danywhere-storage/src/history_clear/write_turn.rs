//! A dictation's save before a clearing's next step. A clearing deletes in
//! steps of a transaction each, and begins the next one right after the
//! last one's commit; a save that met a step waits in SQLite's busy
//! handler, which after a while looks again only every 100 ms, and so met
//! the moment between two steps only by chance. Where a step's commit
//! takes longer than what the clearing does between two (a Mac, whose
//! commits flush), the save waited for nearly the whole clearing. So a
//! write that a person waits for says that it waits ([`WriteTurn::wait`]),
//! and the clearing lets it go first before each step
//! ([`WriteTurn::let_waiting_go_first`]).

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use log::warn;

/// The longest a clearing waits for the writes before its step: a write
/// that waits longer has a problem of its own, and the clearing goes on.
const GO_FIRST_AT_MOST: Duration = Duration::from_secs(10);

/// How many writes wait for History's database now.
#[derive(Default)]
pub(crate) struct WriteTurn {
    waiting: Mutex<usize>,
    changed: Condvar,
}

/// A write waiting or under way, until it is dropped.
pub(crate) struct Waiting<'a>(&'a WriteTurn);

impl WriteTurn {
    fn count(&self) -> MutexGuard<'_, usize> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes a write until the guard is dropped. Never held across a
    /// clearing of the same thread, which would wait for it.
    pub(crate) fn wait(&self) -> Waiting<'_> {
        *self.count() += 1;
        Waiting(self)
    }

    /// Waits until no write waits, [`GO_FIRST_AT_MOST`] at most; called by
    /// a clearing while it holds no lock of the database.
    pub(crate) fn let_waiting_go_first(&self) {
        self.let_waiting_go_first_within(GO_FIRST_AT_MOST);
    }

    fn let_waiting_go_first_within(&self, limit: Duration) -> bool {
        let started = Instant::now();
        let (count, timeout) = self
            .changed
            .wait_timeout_while(self.count(), limit, |waiting| *waiting > 0)
            .unwrap_or_else(PoisonError::into_inner);
        if timeout.timed_out() && *count > 0 {
            warn!(
                "History's clearing went on after {:?} beside {} write(s) still waiting",
                started.elapsed(),
                *count
            );
            return false;
        }
        true
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let mut count = self.0.count();
        *count = count.saturating_sub(1);
        if *count == 0 {
            self.0.changed.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn nothing_waiting_lets_the_clearing_go_on_at_once() {
        let turn = WriteTurn::default();
        let started = Instant::now();
        assert!(turn.let_waiting_go_first_within(Duration::from_secs(5)));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn the_clearing_goes_on_once_the_last_write_is_done() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let turn = Arc::new(WriteTurn::default());
        let done = Arc::new(AtomicUsize::new(0));
        let first = turn.wait();
        let second = turn.wait();
        let clearing = {
            let (turn, done) = (turn.clone(), done.clone());
            std::thread::spawn(move || {
                let all_gone = turn.let_waiting_go_first_within(Duration::from_secs(30));
                (all_gone, done.load(Ordering::SeqCst))
            })
        };
        std::thread::sleep(Duration::from_millis(100));
        done.store(1, Ordering::SeqCst);
        drop(first);
        std::thread::sleep(Duration::from_millis(100));
        done.store(2, Ordering::SeqCst);
        drop(second);
        let (all_gone, done_when_it_went_on) = clearing.join().unwrap();
        assert!(all_gone);
        assert_eq!(
            done_when_it_went_on, 2,
            "went on beside a write still waiting"
        );
    }

    #[test]
    fn a_write_that_never_ends_holds_the_clearing_up_only_so_long() {
        let turn = WriteTurn::default();
        let _stuck = turn.wait();
        assert!(!turn.let_waiting_go_first_within(Duration::from_millis(50)));
    }
}

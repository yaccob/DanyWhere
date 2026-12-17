//! The clock the pause after a server's refusal runs on
//! ([`super::server::BACK_AFTER_REFUSAL`]): when a model taken back from a
//! server that refused its piece, or was busy, may go back to it. In the app
//! it is the computer's; a test moves it itself
//! ([`TranscriptionManager::pause_after_refusal_moved`](super::super::TranscriptionManager)),
//! so a pause of the app's minute costs it no real time and doesn't depend
//! on how punctually a busy machine wakes a sleeping thread.

use std::time::Instant;

#[cfg(test)]
use std::sync::{Arc, Condvar, Mutex, PoisonError};
#[cfg(test)]
use std::time::Duration;

/// The pause's clock: the computer's, or in the tests one the test moves.
#[derive(Default)]
pub(super) struct PauseClock {
    #[cfg(test)]
    moved: Mutex<Option<Arc<MovedPause>>>,
}

impl PauseClock {
    /// Now, by this clock.
    pub(super) fn now(&self) -> Instant {
        #[cfg(test)]
        if let Some(moved) = self.moved() {
            return moved.now();
        }
        Instant::now()
    }

    /// Waits on this thread until `until` by this clock.
    pub(super) fn sleep_until(&self, until: Instant) {
        #[cfg(test)]
        if let Some(moved) = self.moved() {
            let offset = moved.offset.lock().unwrap_or_else(PoisonError::into_inner);
            let _reached = moved
                .moves
                .wait_while(offset, |offset| moved.base + *offset < until)
                .unwrap_or_else(PoisonError::into_inner);
            return;
        }
        std::thread::sleep(until.saturating_duration_since(Instant::now()));
    }

    #[cfg(test)]
    fn moved(&self) -> Option<Arc<MovedPause>> {
        self.moved
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// From now on this clock stands still until the test moves it through
    /// what this gives back.
    #[cfg(test)]
    pub(super) fn move_by_hand(&self) -> Arc<MovedPause> {
        let moved = Arc::new(MovedPause {
            base: Instant::now(),
            offset: Mutex::new(Duration::ZERO),
            moves: Condvar::new(),
        });
        *self.moved.lock().unwrap_or_else(PoisonError::into_inner) = Some(moved.clone());
        moved
    }
}

/// A pause's clock the test moves.
#[cfg(test)]
pub(crate) struct MovedPause {
    /// The computer's moment the clock began at.
    base: Instant,
    /// How far the test moved it.
    offset: Mutex<Duration>,
    /// Wakes whoever waits for a moment on it.
    moves: Condvar,
}

#[cfg(test)]
impl MovedPause {
    fn now(&self) -> Instant {
        self.base + *self.offset.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lets `long` pass on the clock.
    pub(crate) fn pass(&self, long: Duration) {
        *self.offset.lock().unwrap_or_else(PoisonError::into_inner) += long;
        self.moves.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moved_clock_stands_still_until_the_test_moves_it_and_wakes_who_waits() {
        let clock = Arc::new(PauseClock::default());
        let moved = clock.move_by_hand();
        let start = clock.now();
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(clock.now(), start, "it stands still");
        let until = start + Duration::from_secs(60);
        let waiting = {
            let clock = clock.clone();
            std::thread::spawn(move || clock.sleep_until(until))
        };
        moved.pass(Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(20));
        assert!(!waiting.is_finished(), "half the pause isn't over");
        moved.pass(Duration::from_secs(30));
        waiting.join().unwrap();
        assert_eq!(clock.now(), until);
    }
}

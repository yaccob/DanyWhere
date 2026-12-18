//! DanyWhere: a recording that holds back what would go to a server until
//! it is a dictation (the user's decision A245). A hold shortcut alone
//! starts its recording at the press, and a release before its hold time
//! discards it; until the press is a hold, its live preview's stream in a
//! server doesn't begin, and the recorder's frames wait in memory for it
//! (`StreamRouter`). Once the coordinator says the press is a dictation, or
//! the recording ends as one, the stream begins and gets them first, from
//! the press on, then the frames that follow; a discard or a cancel drops
//! them, and nothing went out, not even a connection.

use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

/// Where a recording's held-back audio stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Held {
    /// It waits: the press may still be discarded.
    Back,
    /// It may go: the press is a dictation.
    Free,
    /// It is dropped with the recording.
    Dropped,
}

/// One recording's gate.
pub(super) struct ServerGate {
    held: Mutex<Held>,
    changed: Condvar,
}

impl ServerGate {
    /// A gate that holds back (`held_back`) or lets everything go at once.
    pub(super) fn new(held_back: bool) -> Self {
        Self {
            held: Mutex::new(if held_back { Held::Back } else { Held::Free }),
            changed: Condvar::new(),
        }
    }

    pub(super) fn now(&self) -> Held {
        *self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The press is a dictation; a gate already dropped stays so.
    pub(super) fn open(&self) {
        self.settle(Held::Free);
    }

    /// The recording is dropped; a gate already open stays so.
    pub(super) fn drop_held(&self) {
        self.settle(Held::Dropped);
    }

    fn settle(&self, to: Held) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if *held == Held::Back {
            *held = to;
            self.changed.notify_all();
        }
    }

    /// Waits until the gate is no longer [`Held::Back`], `limit` at most;
    /// where it is then.
    pub(super) fn wait(&self, limit: Duration) -> Held {
        let held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let (held, _) = self
            .changed
            .wait_timeout_while(held, limit, |held| *held == Held::Back)
            .unwrap_or_else(PoisonError::into_inner);
        *held
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Instant;

    #[test]
    fn a_gate_settles_once_whichever_comes_first() {
        let gate = ServerGate::new(true);
        assert_eq!(gate.now(), Held::Back);
        gate.open();
        gate.drop_held();
        assert_eq!(gate.now(), Held::Free);

        let gate = ServerGate::new(true);
        gate.drop_held();
        gate.open();
        assert_eq!(gate.now(), Held::Dropped);

        assert_eq!(ServerGate::new(false).now(), Held::Free);
    }

    #[test]
    fn a_wait_ends_when_the_gate_settles_or_its_limit_passes() {
        let gate = Arc::new(ServerGate::new(true));
        let opener = {
            let gate = Arc::clone(&gate);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(50));
                gate.open();
            })
        };
        assert_eq!(gate.wait(Duration::from_secs(30)), Held::Free);
        opener.join().unwrap();

        let gate = ServerGate::new(true);
        let began = Instant::now();
        assert_eq!(gate.wait(Duration::from_millis(30)), Held::Back);
        assert!(began.elapsed() >= Duration::from_millis(30));
    }
}

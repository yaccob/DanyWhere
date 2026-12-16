//! DanyWhere: the tray's look again after each stored change of the
//! settings (`SettingsFile::changed`), on a thread of its own, so that the
//! line of where a dictation's speech and text go, in the menu and the main
//! window's footer (`dictation_place::announce`), follows a change of the
//! post-processing's provider, model, key, mode, the names' check, the
//! server's post-processing and its way back, and of the profile in use,
//! wherever the change was made.
//!
//! The changer only pokes: the look reads the settings and takes the
//! managers' locks, which a changer may hold, so it runs on this thread,
//! never on the changer's. Pokes that come while a look runs make one more
//! look after it, never a queue.

use std::sync::{Arc, Condvar, Mutex, PoisonError};

/// Runs a look once after one or more pokes.
pub struct AfterChange {
    due: Mutex<bool>,
    wake: Condvar,
}

impl AfterChange {
    /// Starts the thread that runs `look` after each poke.
    pub fn start(look: impl Fn() + Send + 'static) -> Arc<Self> {
        let this = Arc::new(Self {
            due: Mutex::new(false),
            wake: Condvar::new(),
        });
        let waiting = Arc::clone(&this);
        let spawned = std::thread::Builder::new()
            .name("tray-after-settings".to_string())
            .spawn(move || loop {
                {
                    let mut due = waiting.due.lock().unwrap_or_else(PoisonError::into_inner);
                    while !*due {
                        due = waiting
                            .wake
                            .wait(due)
                            .unwrap_or_else(PoisonError::into_inner);
                    }
                    *due = false;
                }
                look();
            });
        if let Err(e) = spawned {
            log::error!("No thread for the tray's look after a settings change: {e}");
        }
        this
    }

    /// A change was stored: one look follows, after the one that runs.
    pub fn poke(&self) {
        *self.due.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.wake.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    const WAIT: Duration = Duration::from_secs(5);

    /// A look that says when it starts and ends only when let go.
    fn held_looks() -> (Arc<AfterChange>, mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (started_tx, started) = mpsc::channel();
        let (go, go_rx) = mpsc::channel::<()>();
        let go_rx = Mutex::new(go_rx);
        let after = AfterChange::start(move || {
            started_tx.send(()).unwrap();
            go_rx.lock().unwrap().recv_timeout(WAIT).unwrap();
        });
        (after, started, go)
    }

    #[test]
    fn a_change_is_looked_at() {
        let (after, started, go) = held_looks();
        assert!(
            started.recv_timeout(Duration::from_millis(200)).is_err(),
            "no look without a change"
        );
        after.poke();
        started.recv_timeout(WAIT).expect("a look after the change");
        go.send(()).unwrap();
        assert!(
            started.recv_timeout(Duration::from_millis(200)).is_err(),
            "one look per change"
        );
    }

    #[test]
    fn changes_during_a_look_make_one_look_more() {
        let (after, started, go) = held_looks();
        after.poke();
        started.recv_timeout(WAIT).unwrap();
        // Five changes while the first look runs.
        for _ in 0..5 {
            after.poke();
        }
        go.send(()).unwrap();
        started
            .recv_timeout(WAIT)
            .expect("a look after the changes made during the first");
        go.send(()).unwrap();
        assert!(
            started.recv_timeout(Duration::from_millis(200)).is_err(),
            "the five changes are looked at once"
        );
    }
}

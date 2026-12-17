//! DanyWhere: a request for the selection on a thread of its own, given up
//! after a limit, for a reader whose calls into another application may
//! hang (Windows' UI Automation). No `cfg` here.
//!
//! The reading thread is left behind when the limit passes: the answer is
//! then "not given away", and the next press starts a thread of its own, so
//! an application that never answers holds up neither the shortcuts nor
//! the next press. Only [`MOST_LEFT_BEHIND`] may hang at once; past them a
//! press is answered "not given away" at once.

use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use danywhere_core::selection_request::{NoSelection, SelectionAnswer};

/// How many reading threads that passed their limit may still hang; past
/// that, a request is answered "not given away" at once, without another
/// thread.
pub const MOST_LEFT_BEHIND: usize = 4;

/// The reading threads of one reader: how many were left behind and still
/// run.
#[derive(Default)]
pub struct Readers {
    behind: Arc<AtomicUsize>,
}

/// A read's state, between its thread and its caller.
const RUNNING: u8 = 0;
const ANSWERED: u8 = 1;
const GIVEN_UP: u8 = 2;

/// What the reading thread says.
enum Said {
    Waiting,
    Answer(SelectionAnswer),
}

/// A reading thread's end, on its way out: a thread given up before is no
/// longer left behind.
struct Ended {
    state: Arc<AtomicU8>,
    behind: Arc<AtomicUsize>,
}

impl Drop for Ended {
    fn drop(&mut self) {
        if self
            .state
            .compare_exchange(RUNNING, ANSWERED, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            self.behind.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

impl Readers {
    /// How many threads left behind still run.
    pub fn left_behind(&self) -> usize {
        self.behind.load(Ordering::SeqCst)
    }

    /// Runs `read` on a thread of its own and waits for its answer up to
    /// `limit`; `read` gets a call to make when a wait the person should
    /// hear of begins, which calls `waiting` on this thread. With
    /// [`MOST_LEFT_BEHIND`] threads still hanging, nothing is started.
    pub fn read_within(
        &self,
        read: impl FnOnce(&dyn Fn()) -> SelectionAnswer + Send + 'static,
        limit: Duration,
        waiting: &dyn Fn(),
    ) -> SelectionAnswer {
        if self.left_behind() >= MOST_LEFT_BEHIND {
            log::info!("Selection: earlier reads still hang; not asked");
            return SelectionAnswer::None(NoSelection::NotGivenAway);
        }
        let state = Arc::new(AtomicU8::new(RUNNING));
        let (send, receive) = mpsc::channel();
        let spawned = {
            let state = state.clone();
            let behind = self.behind.clone();
            std::thread::Builder::new()
                .name("selection-request".into())
                .spawn(move || {
                    // Ends the read however it ends, a panic too, before
                    // the caller hears the channel close.
                    let _ended = Ended { state, behind };
                    let told = send.clone();
                    let answer = read(&move || {
                        let _ = told.send(Said::Waiting);
                    });
                    let _ = send.send(Said::Answer(answer));
                })
        };
        if let Err(error) = spawned {
            log::warn!("Could not start the selection request: {error}");
            return SelectionAnswer::None(NoSelection::NotGivenAway);
        }
        let started = Instant::now();
        loop {
            let left = limit.saturating_sub(started.elapsed());
            match receive.recv_timeout(left) {
                Ok(Said::Waiting) => waiting(),
                Ok(Said::Answer(answer)) => return answer,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    log::warn!("Selection: the request ended without an answer");
                    return SelectionAnswer::None(NoSelection::NotGivenAway);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    log::info!("Selection: the application didn't answer in time");
                    if state
                        .compare_exchange(RUNNING, GIVEN_UP, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                    {
                        self.behind.fetch_add(1, Ordering::SeqCst);
                    }
                    return SelectionAnswer::None(NoSelection::NotGivenAway);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn an_answer_comes_back_with_the_wait_said_before_it() {
        let said = Cell::new(0);
        let answer = Readers::default().read_within(
            |waiting| {
                waiting();
                SelectionAnswer::None(NoSelection::NothingSelected)
            },
            Duration::from_secs(5),
            &|| said.set(said.get() + 1),
        );
        assert_eq!(answer, SelectionAnswer::None(NoSelection::NothingSelected));
        assert_eq!(said.get(), 1);
    }

    #[test]
    fn a_read_that_hangs_is_given_up_after_the_limit_and_the_next_runs() {
        let readers = Readers::default();
        let (_keep, hang) = mpsc::channel::<()>();
        let started = Instant::now();
        let answer = readers.read_within(
            move |_| {
                let _ = hang.recv();
                SelectionAnswer::None(NoSelection::NothingSelected)
            },
            Duration::from_millis(200),
            &|| {},
        );
        assert_eq!(answer, SelectionAnswer::None(NoSelection::NotGivenAway));
        assert!(started.elapsed() < Duration::from_secs(2));
        // The next press isn't held up by the first one's thread.
        let next = readers.read_within(
            |_| SelectionAnswer::None(NoSelection::CopyFirst),
            Duration::from_millis(500),
            &|| {},
        );
        assert_eq!(next, SelectionAnswer::None(NoSelection::CopyFirst));
    }

    #[test]
    fn past_the_threads_left_behind_a_press_is_answered_at_once() {
        let readers = Readers::default();
        let mut releases = Vec::new();
        for _ in 0..MOST_LEFT_BEHIND {
            let (release, hang) = mpsc::channel::<()>();
            releases.push(release);
            let answer = readers.read_within(
                move |_| {
                    let _ = hang.recv();
                    SelectionAnswer::None(NoSelection::NothingSelected)
                },
                Duration::from_millis(50),
                &|| {},
            );
            assert_eq!(answer, SelectionAnswer::None(NoSelection::NotGivenAway));
        }
        assert_eq!(readers.left_behind(), MOST_LEFT_BEHIND);
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = asked.clone();
        let started = Instant::now();
        let answer = readers.read_within(
            move |_| {
                counted.fetch_add(1, Ordering::SeqCst);
                SelectionAnswer::None(NoSelection::CopyFirst)
            },
            Duration::from_secs(5),
            &|| {},
        );
        assert_eq!(answer, SelectionAnswer::None(NoSelection::NotGivenAway));
        assert_eq!(asked.load(Ordering::SeqCst), 0, "no thread started");
        assert!(started.elapsed() < Duration::from_millis(500));
        // One hanging read ends: the next press reads again.
        drop(releases.pop());
        let deadline = Instant::now() + Duration::from_secs(5);
        while readers.left_behind() >= MOST_LEFT_BEHIND && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        let answer = readers.read_within(
            |_| SelectionAnswer::None(NoSelection::CopyFirst),
            Duration::from_secs(5),
            &|| {},
        );
        assert_eq!(answer, SelectionAnswer::None(NoSelection::CopyFirst));
    }

    #[test]
    fn a_read_that_panics_leaves_no_thread_behind() {
        let readers = Readers::default();
        for _ in 0..MOST_LEFT_BEHIND {
            let answer = readers.read_within(
                |_| panic!("a reader that fails"),
                Duration::from_secs(5),
                &|| {},
            );
            assert_eq!(answer, SelectionAnswer::None(NoSelection::NotGivenAway));
        }
        assert_eq!(readers.left_behind(), 0);
        let answer = readers.read_within(
            |_| SelectionAnswer::None(NoSelection::CopyFirst),
            Duration::from_secs(5),
            &|| {},
        );
        assert_eq!(answer, SelectionAnswer::None(NoSelection::CopyFirst));
    }
}

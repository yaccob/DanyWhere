//! DanyWhere: what a dictation stores in History, on a thread of its own
//! beside the dictation: one job after the other, in the order handed over,
//! so that two dictations' entries keep their order however long the first
//! one waits for the database (`history_clear::write_turn`), and neither
//! the dictation's text nor the next dictation waits for any of it
//! (`danywhere_core::dictation_flow::saving`). What hasn't run when the app
//! ends is in the notes beside the recordings, for the next start
//! ([`HistoryManager::keep_recordings_without_entry`]).
//!
//! Whoever wants the last dictation ("Paste Last Transcript") waits for the
//! queue first ([`SaveQueue::wait_until_done`]), else it would get the one
//! before.

use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::Result;
use log::{error, warn};

use crate::history::HistoryManager;
use crate::history_context;
use danywhere_core::dictation_context::{
    ContextQuery, EarlierDictations, SamePlace, SentAsContext,
};
use danywhere_core::failed_request::Reached;

/// Something to store in History.
pub type Job = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct State {
    waiting: VecDeque<Job>,
    /// What runs only while no other job waits ([`SaveQueue::push_last`]).
    last: VecDeque<Job>,
    /// A thread works the jobs off; it ends with the last one.
    working: bool,
    /// How many jobs were ever handed over, and how many of them are done;
    /// those of [`Self::last`] aside.
    handed_over: u64,
    done: u64,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs the jobs that wait, one after the other, until none does. No
    /// lock is held while one runs.
    fn work_off(&self) {
        loop {
            let (job, counts) = {
                let mut state = self.state();
                match state.waiting.pop_front() {
                    Some(job) => (job, true),
                    None => match state.last.pop_front() {
                        Some(job) => (job, false),
                        None => {
                            state.working = false;
                            return;
                        }
                    },
                }
            };
            if catch_unwind(AssertUnwindSafe(job)).is_err() {
                error!("Something of a dictation couldn't be stored in History: its job panicked");
            }
            if counts {
                self.state().done += 1;
                self.changed.notify_all();
            }
        }
    }
}

/// The jobs of one History; a clone is the same queue.
#[derive(Clone, Default)]
pub struct SaveQueue(Arc<Shared>);

impl SaveQueue {
    /// Hands `job` over, to run after every one handed over before, and
    /// comes back at once.
    pub fn push(&self, job: Job) {
        self.hand_over(|state| {
            state.waiting.push_back(job);
            state.handed_over += 1;
        });
    }

    /// Hands `job` over, to run once no job of [`Self::push`] waits, and
    /// comes back at once: nobody waits for it
    /// ([`Self::wait_until_done`]). For what History tidies up after a new
    /// entry (`HistoryManager::apply_limits`), which may delete many
    /// recordings.
    pub fn push_last(&self, job: Job) {
        self.hand_over(|state| state.last.push_back(job));
    }

    /// Adds a job with `add` and has a thread work it off.
    fn hand_over(&self, add: impl FnOnce(&mut State)) {
        {
            let mut state = self.0.state();
            add(&mut state);
            if std::mem::replace(&mut state.working, true) {
                return;
            }
        }
        let shared = Arc::clone(&self.0);
        let started = std::thread::Builder::new()
            .name("history-save".into())
            .spawn(move || shared.work_off());
        if let Err(e) = started {
            // Without a thread to spare nothing goes in either; what waits
            // is stored here rather than never.
            warn!("No thread to store a dictation in History ({e}); storing it here");
            self.0.work_off();
        }
    }

    /// What was handed over so far, for a thread that can't just wait for
    /// it (the main thread).
    pub fn so_far(&self) -> SoFar {
        SoFar(self.clone(), self.handed_over())
    }

    /// How many jobs were ever handed over with [`Self::push`].
    pub fn handed_over(&self) -> u64 {
        self.0.state().handed_over
    }

    /// Waits until every job handed over so far is done, `limit` at most;
    /// whether they are. Never called by a job.
    pub fn wait_until_done(&self, limit: Duration) -> bool {
        self.wait_for(self.handed_over(), limit)
    }

    /// Waits until the first `jobs` jobs ever handed over are done, `limit`
    /// at most; whether they are. Never called by a job.
    pub fn wait_for(&self, jobs: u64, limit: Duration) -> bool {
        let state = self.0.state();
        let (_state, waited) = self
            .0
            .changed
            .wait_timeout_while(state, limit, |state| state.done < jobs)
            .unwrap_or_else(PoisonError::into_inner);
        !waited.timed_out()
    }
}

/// The jobs handed over until [`SaveQueue::so_far`] was asked.
pub struct SoFar(SaveQueue, u64);

impl SoFar {
    /// Whether they are done.
    pub fn done(&self) -> bool {
        self.0 .0.state().done >= self.1
    }
}

/// How long each of the questions a dictation's post-processing asks
/// History about earlier dictations (two of them,
/// `dictation_context::context_found`) waits for the answer: long enough
/// for the dictation before to be stored, and past it the text goes without
/// them rather than wait for a clearing. The asking dictation's own entry
/// isn't waited for (`ContextQuery::waits_for`), nor are the limits applied
/// after an entry ([`SaveQueue::push_last`]).
const EARLIER_WITHIN: Duration = Duration::from_millis(250);

/// History as a dictation's post-processing asks it, before its text goes
/// in: the text doesn't wait for the database. Earlier dictations are read
/// within [`EARLIER_WITHIN`] or not at all, and that they went out as
/// context is noted through the queue.
pub struct BesideTheText(pub Arc<HistoryManager>);

impl SentAsContext for BesideTheText {
    fn sent_as_context(&self, ids: &[i64], reached: Reached) {
        let (history, ids) = (Arc::clone(&self.0), ids.to_vec());
        self.0
            .save_queue()
            .push(Box::new(move || history.sent_as_context(&ids, reached)));
    }
}

impl EarlierDictations for BesideTheText {
    fn earlier_in_place(
        &self,
        place: &SamePlace,
        query: &ContextQuery,
        since: i64,
        excluded: &[String],
    ) -> Result<Vec<(i64, String)>> {
        let conn = self.0.connection_within(EARLIER_WITHIN, query.waits_for)?;
        history_context::context_candidates(&conn, place, query, since, excluded)
    }

    fn newest_in_place(
        &self,
        place: &SamePlace,
        query: &ContextQuery,
        excluded: &[String],
    ) -> Result<Option<i64>> {
        let conn = self.0.connection_within(EARLIER_WITHIN, query.waits_for)?;
        history_context::newest_in_place(&conn, place, query, excluded)
    }

    fn made_at(&self, id: i64) -> Result<Option<i64>> {
        // An entry found already.
        let conn = self.0.connection_within(EARLIER_WITHIN, Some(0))?;
        history_context::made_at(&conn, id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    const LONG: Duration = Duration::from_secs(30);

    /// A job that says it runs and then waits until the sender is used or
    /// dropped.
    fn held(queue: &SaveQueue) -> std::sync::mpsc::Sender<()> {
        let (runs, running) = channel();
        let (go_on, may_go_on) = channel::<()>();
        queue.push(Box::new(move || {
            let _ = runs.send(());
            let _ = may_go_on.recv_timeout(LONG);
        }));
        running.recv_timeout(LONG).expect("the job never ran");
        go_on
    }

    #[test]
    fn jobs_run_in_the_order_handed_over_and_nobody_waits_to_hand_one_over() {
        let queue = SaveQueue::default();
        let go_on = held(&queue);
        let ran = Arc::new(Mutex::new(Vec::new()));
        for number in 0..20 {
            let ran = ran.clone();
            queue.push(Box::new(move || ran.lock().unwrap().push(number)));
        }
        let so_far = queue.so_far();
        assert!(!queue.wait_until_done(Duration::from_millis(50)));
        assert!(!so_far.done());
        assert!(ran.lock().unwrap().is_empty(), "one ran beside the first");
        drop(go_on);
        assert!(queue.wait_until_done(LONG));
        assert!(so_far.done());
        assert_eq!(*ran.lock().unwrap(), (0..20).collect::<Vec<_>>());
    }

    #[test]
    fn a_job_handed_over_after_the_last_one_ended_runs_too() {
        let queue = SaveQueue::default();
        assert!(queue.wait_until_done(Duration::ZERO), "nothing to wait for");
        for _ in 0..50 {
            let (ran, runs) = channel();
            queue.push(Box::new(move || ran.send(()).unwrap()));
            runs.recv_timeout(LONG).expect("the job never ran");
            assert!(queue.wait_until_done(LONG));
        }
    }

    /// A job handed over as one of the last runs after every other, also
    /// after those handed over later, and nobody waits for it.
    #[test]
    fn a_last_job_runs_once_no_other_waits_and_is_waited_for_by_nobody() {
        let queue = SaveQueue::default();
        let go_on = held(&queue);
        let (tell, told) = channel();
        let (tidy_up, may_tidy_up) = channel::<()>();
        let last = tell.clone();
        queue.push_last(Box::new(move || {
            last.send("last begins").unwrap();
            let _ = may_tidy_up.recv_timeout(LONG);
            last.send("last ends").unwrap();
        }));
        queue.push(Box::new(move || tell.send("next").unwrap()));
        assert_eq!(queue.handed_over(), 2);
        drop(go_on);
        assert_eq!(told.recv_timeout(LONG), Ok("next"));
        assert_eq!(told.recv_timeout(LONG), Ok("last begins"));
        assert!(queue.wait_until_done(Duration::ZERO), "nobody waits for it");
        drop(tidy_up);
        assert_eq!(told.recv_timeout(LONG), Ok("last ends"));
        // Alone, with nothing else handed over.
        let (ran, runs) = channel();
        queue.push_last(Box::new(move || ran.send(()).unwrap()));
        runs.recv_timeout(LONG).expect("it never ran");
    }

    /// The first jobs are waited for without those handed over after them.
    #[test]
    fn the_first_jobs_are_waited_for_alone() {
        let queue = SaveQueue::default();
        queue.push(Box::new(|| ()));
        let earlier = queue.handed_over();
        assert!(queue.wait_for(earlier, LONG));
        let _go_on = held(&queue);
        assert!(queue.wait_for(earlier, Duration::ZERO));
        assert!(!queue.wait_for(earlier + 1, Duration::from_millis(20)));
    }

    #[test]
    fn a_job_that_panics_keeps_no_other_from_running() {
        let queue = SaveQueue::default();
        queue.push(Box::new(|| panic!("a test's panic")));
        let (ran, runs) = channel();
        queue.push(Box::new(move || ran.send(()).unwrap()));
        runs.recv_timeout(LONG).expect("the job never ran");
        assert!(queue.wait_until_done(LONG));
    }
}

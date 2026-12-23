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
    /// A thread works the jobs off; it ends with the last one.
    working: bool,
    /// How many jobs were ever handed over, and how many of them are done.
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
            let job = {
                let mut state = self.state();
                match state.waiting.pop_front() {
                    Some(job) => job,
                    None => {
                        state.working = false;
                        return;
                    }
                }
            };
            if catch_unwind(AssertUnwindSafe(job)).is_err() {
                error!("Something of a dictation couldn't be stored in History: its job panicked");
            }
            self.state().done += 1;
            self.changed.notify_all();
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
        {
            let mut state = self.0.state();
            state.waiting.push_back(job);
            state.handed_over += 1;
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
        SoFar(self.clone(), self.0.state().handed_over)
    }

    /// Waits until every job handed over so far is done, `limit` at most;
    /// whether they are. Never called by a job.
    pub fn wait_until_done(&self, limit: Duration) -> bool {
        let state = self.0.state();
        let so_far = state.handed_over;
        let (_state, waited) = self
            .0
            .changed
            .wait_timeout_while(state, limit, |state| state.done < so_far)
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
/// them rather than wait for a clearing.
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
        let conn = self.0.connection_within(EARLIER_WITHIN)?;
        history_context::context_candidates(&conn, place, query, since, excluded)
    }

    fn newest_in_place(
        &self,
        place: &SamePlace,
        query: &ContextQuery,
        excluded: &[String],
    ) -> Result<Option<i64>> {
        let conn = self.0.connection_within(EARLIER_WITHIN)?;
        history_context::newest_in_place(&conn, place, query, excluded)
    }

    fn made_at(&self, id: i64) -> Result<Option<i64>> {
        let conn = self.0.connection_within(EARLIER_WITHIN)?;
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

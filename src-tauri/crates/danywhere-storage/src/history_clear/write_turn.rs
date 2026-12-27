//! History's writes and a clearing's steps take turns. A clearing
//! writes in steps of a transaction each (hiding its entries, each page of
//! rows deleted, bringing them back, the `VACUUM`), and such a step may
//! hold History's database longer than SQLite waits for a lock: hiding
//! 20,000 entries is one transaction and took up to 8.4 s on a loaded Mac,
//! while a connection gives up after 5 s of sleeping
//! (`sqlite3_busy_timeout`, rusqlite's default) with "database is locked",
//! and the dictation's entry was not saved. SQLite's busy handler also
//! looks again only every 100 ms after a while, and so met the moment
//! between two steps only by chance. So neither side leaves the other to
//! SQLite: a write waits here until no step runs ([`WriteTurn::wait`]), as
//! long as the step takes, and a step begins only once no write waits or
//! runs ([`WriteTurn::begin_step`]). What a clearing reads between and
//! after its steps is a step as well: a write let go at a step's end
//! can't be committed while a statement still reads, and would be left to
//! SQLite's wait again. SQLite's own wait is for other programs, for two
//! writes at once, and for what the window reads. The dictation's text waits for
//! none of this: its writes run on a thread of their own (`save_queue`).
//!
//! No write can leave this out: a connection of `HistoryManager::
//! get_connection` only reads, and the ones that may write are lent by
//! [`HistoryManager::write`] and [`HistoryManager::step_on`], which take
//! their turn first.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::Result;
use log::warn;
use rusqlite::Connection;

use crate::history::HistoryManager;

/// The longest a clearing waits for the writes before its step: a write
/// that waits longer has a problem of its own, and the clearing goes on.
const GO_FIRST_AT_MOST: Duration = Duration::from_secs(10);

/// The longest a write waits for a clearing's step under way: far longer
/// than any step measured, since what gives up here may lose a
/// dictation's entry; past it the disk hangs, and SQLite's own wait
/// decides.
const STEP_AT_MOST: Duration = Duration::from_secs(60);

/// Who writes to History's database now, as far as the two sides need it.
#[derive(Default)]
struct Turns {
    /// The writes that wait for their turn or are under way.
    writes: usize,
    /// The clearings' steps under way: one, unless one gave up waiting.
    steps: usize,
    /// The clearings' steps that wait for their turn.
    #[cfg(test)]
    steps_waiting: usize,
}

/// The turns of History's writes and the clearings' steps.
#[derive(Default)]
pub(crate) struct WriteTurn {
    turns: Mutex<Turns>,
    changed: Condvar,
}

/// A write waiting or under way, until it is dropped.
#[must_use = "the write's turn ends when this is dropped"]
pub(crate) struct Waiting<'a>(&'a WriteTurn);

/// A clearing's step under way, until it is dropped.
#[must_use = "the step's turn ends when this is dropped"]
pub(crate) struct Step<'a>(&'a WriteTurn);

impl WriteTurn {
    fn turns(&self) -> MutexGuard<'_, Turns> {
        self.turns.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a clearing's step runs now.
    #[cfg(test)]
    pub(crate) fn step_runs(&self) -> bool {
        self.turns().steps > 0
    }

    /// Whether a clearing's step waits for its turn now.
    #[cfg(test)]
    pub(crate) fn step_waits(&self) -> bool {
        self.turns().steps_waiting > 0
    }

    /// Whether a write waits for its turn or is under way now.
    #[cfg(test)]
    pub(crate) fn write_noted(&self) -> bool {
        self.turns().writes > 0
    }

    /// Notes a write, or a job's reading (`job_history`), until the guard
    /// is dropped, and comes back once no clearing's step runs, after
    /// [`STEP_AT_MOST`] at most. Never held across a clearing of the same
    /// thread, which would wait for it, nor while anybody is told.
    pub(crate) fn wait(&self) -> Waiting<'_> {
        self.wait_within(STEP_AT_MOST).0
    }

    /// [`Self::wait`] with its limit; whether no step runs any more.
    fn wait_within(&self, limit: Duration) -> (Waiting<'_>, bool) {
        let started = Instant::now();
        let mut turns = self.turns();
        turns.writes += 1;
        let (turns, _) = self
            .changed
            .wait_timeout_while(turns, limit, |turns| turns.steps > 0)
            .unwrap_or_else(PoisonError::into_inner);
        let free = turns.steps == 0;
        drop(turns);
        if !free {
            warn!(
                "A write to History went on after {:?} beside a clearing's step still under way",
                started.elapsed()
            );
        }
        (Waiting(self), free)
    }

    /// Notes a clearing's step until the guard is dropped, right after its
    /// transaction, and comes back once no write waits and no other step
    /// runs, after [`GO_FIRST_AT_MOST`] at most; called by a clearing while
    /// it holds no lock of the database.
    pub(crate) fn begin_step(&self) -> Step<'_> {
        self.begin_step_within(GO_FIRST_AT_MOST).0
    }

    /// [`Self::begin_step`] with its limit; whether the step has the turn
    /// alone.
    fn begin_step_within(&self, limit: Duration) -> (Step<'_>, bool) {
        let started = Instant::now();
        #[cfg_attr(not(test), allow(unused_mut))]
        let mut turns = self.turns();
        #[cfg(test)]
        {
            turns.steps_waiting += 1;
        }
        let (mut turns, _) = self
            .changed
            .wait_timeout_while(turns, limit, |turns| turns.writes > 0 || turns.steps > 0)
            .unwrap_or_else(PoisonError::into_inner);
        #[cfg(test)]
        {
            turns.steps_waiting -= 1;
        }
        let (writes, steps) = (turns.writes, turns.steps);
        turns.steps += 1;
        drop(turns);
        let alone = writes == 0 && steps == 0;
        if !alone {
            warn!(
                "History's clearing went on after {:?} beside {writes} write(s) still waiting \
                 and {steps} other step(s)",
                started.elapsed()
            );
        }
        (Step(self), alone)
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let mut turns = self.0.turns();
        turns.writes = turns.writes.saturating_sub(1);
        drop(turns);
        self.0.changed.notify_all();
    }
}

impl Drop for Step<'_> {
    fn drop(&mut self) {
        let mut turns = self.0.turns();
        turns.steps = turns.steps.saturating_sub(1);
        drop(turns);
        self.0.changed.notify_all();
    }
}

impl HistoryManager {
    /// Runs `change` on a connection that may write, in its turn: after a
    /// clearing's step under way, however long that holds the database, and
    /// before the next one. What `change` reads back of what it wrote
    /// belongs into it, since the next step may keep reading from
    /// everybody too; telling the window doesn't ([`WriteTurn::wait`]).
    pub(crate) fn write<T>(&self, change: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        self.write_on(&mut self.get_connection()?, change)
    }

    /// [`Self::write`] on `conn`, one of [`Self::get_connection`]'s, which
    /// only reads again afterwards.
    pub(crate) fn write_on<T>(
        &self,
        conn: &mut Connection,
        change: impl FnOnce(&mut Connection) -> Result<T>,
    ) -> Result<T> {
        let _turn = self.write_turn.wait();
        while_writing(conn, change)
    }

    /// Runs `step`, one of a clearing's (a transaction, a `VACUUM` or what
    /// it reads for the next step or for the window), on
    /// `conn`, one of [`Self::get_connection`]'s, in its turn: once no
    /// write waits or runs.
    pub(crate) fn step_on<T>(
        &self,
        conn: &mut Connection,
        step: impl FnOnce(&mut Connection) -> Result<T>,
    ) -> Result<T> {
        let _turn = self.write_turn.begin_step();
        while_writing(conn, step)
    }
}

/// Has `conn` only read from now on, or write too: SQLite refuses a write
/// with "attempt to write a readonly database". Asks nothing of the
/// database, so it never waits for it.
pub(crate) fn only_reads(conn: &Connection, only_reads: bool) -> rusqlite::Result<()> {
    conn.pragma_update(None, "query_only", only_reads)
}

fn while_writing<T>(
    conn: &mut Connection,
    change: impl FnOnce(&mut Connection) -> Result<T>,
) -> Result<T> {
    only_reads(conn, false)?;
    let changed = change(conn);
    // What was written is written, whatever becomes of this.
    if let Err(e) = only_reads(conn, true) {
        warn!("A connection to History may go on writing: {e}");
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn nothing_waiting_lets_the_clearing_go_on_at_once() {
        let turn = WriteTurn::default();
        let started = Instant::now();
        let (_step, alone) = turn.begin_step_within(Duration::from_secs(5));
        assert!(alone);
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
                let (_step, all_gone) = turn.begin_step_within(Duration::from_secs(30));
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
        let (_step, alone) = turn.begin_step_within(Duration::from_millis(50));
        assert!(!alone);
    }

    #[test]
    fn a_write_waits_until_the_step_under_way_is_over() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let turn = Arc::new(WriteTurn::default());
        let over = Arc::new(AtomicBool::new(false));
        let step = turn.begin_step();
        let write = {
            let (turn, over) = (turn.clone(), over.clone());
            std::thread::spawn(move || {
                let (_turn, free) = turn.wait_within(Duration::from_secs(30));
                (free, over.load(Ordering::SeqCst))
            })
        };
        std::thread::sleep(Duration::from_millis(100));
        over.store(true, Ordering::SeqCst);
        drop(step);
        assert_eq!(write.join().unwrap(), (true, true), "went on beside a step");
    }

    #[test]
    fn a_step_that_never_ends_holds_a_write_up_only_so_long() {
        let turn = WriteTurn::default();
        let _stuck = turn.begin_step();
        let (_write, free) = turn.wait_within(Duration::from_millis(50));
        assert!(!free);
    }

    #[test]
    fn a_second_clearing_s_step_waits_for_the_first_one_s() {
        let turn = WriteTurn::default();
        let first = turn.begin_step();
        let (second, alone) = turn.begin_step_within(Duration::from_millis(50));
        assert!(!alone);
        drop(first);
        // One that gave up waiting still counts until it is over.
        let (write, free) = turn.wait_within(Duration::from_millis(50));
        assert!(!free);
        drop(write);
        drop(second);
        let (_write, free) = turn.wait_within(Duration::from_millis(50));
        assert!(free);
    }

    #[test]
    fn two_writes_at_once_never_wait_for_each_other() {
        let turn = WriteTurn::default();
        let _first = turn.wait();
        let (_second, free) = turn.wait_within(Duration::from_millis(50));
        assert!(free);
    }
}

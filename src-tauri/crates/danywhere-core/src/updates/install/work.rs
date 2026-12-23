//! DanyWhere: work beside a dictation that a restart would cut off: a file
//! being decoded and saved before History's job for it is queued, a job
//! being queued, "Paste Last Transcript" on its thread, a dictation's entry
//! on its way into History after its text went in. Each holds a
//! [`WorkGuard`] while it runs; an update's install holds new work off
//! ([`AppWork::hold_if_idle`]) in one step against a guard begun, as the
//! coordinator's board does with a dictation's start.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::transcription_coordinator::{StartsHolder, StartsHolders};

#[derive(Debug, Default)]
struct Counted {
    running: usize,
    /// Each holder's hold apart, as the coordinator's board keeps them.
    held: StartsHolders,
}

/// The work under way beside dictations, one per app; a clone is the same.
#[derive(Debug, Clone, Default)]
pub struct AppWork(Arc<Mutex<Counted>>);

/// One piece of work under way; it ends when dropped.
#[derive(Debug)]
pub struct WorkGuard(AppWork);

impl Drop for WorkGuard {
    fn drop(&mut self) {
        let mut counted = self.0.counted();
        counted.running = counted.running.saturating_sub(1);
    }
}

impl AppWork {
    fn counted(&self) -> MutexGuard<'_, Counted> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Begins a piece of work; `None` while an update's install holds new
    /// work off, when the caller says so instead of beginning.
    pub fn begin(&self) -> Option<WorkGuard> {
        let mut counted = self.counted();
        if counted.held.any() {
            return None;
        }
        counted.running += 1;
        Some(WorkGuard(self.clone()))
    }

    /// Some work is under way.
    pub fn at_work(&self) -> bool {
        self.counted().running > 0
    }

    /// New work is held off now.
    pub fn held(&self) -> bool {
        self.counted().held.any()
    }

    /// Holds new work off where none runs; whether it holds now.
    pub fn hold_if_idle(&self) -> bool {
        self.hold_if_idle_as(StartsHolder::Update)
    }

    /// The same for `holder`: it holds where no work runs, or where
    /// another holder holds already that it may join
    /// (`StartsHolders::may_join`).
    pub fn hold_if_idle_as(&self, holder: StartsHolder) -> bool {
        let mut counted = self.counted();
        if !counted.held.may_join(holder) {
            return false;
        }
        if counted.running == 0 || counted.held.any() {
            counted.held.hold(holder);
            return true;
        }
        false
    }

    /// Holds new work off, whatever runs (the person quits).
    pub fn hold(&self) {
        self.hold_as(StartsHolder::Update);
    }

    /// The same for `holder`.
    pub fn hold_as(&self, holder: StartsHolder) {
        self.counted().held.hold(holder);
    }

    /// Lets new work begin again, as far as the update held it.
    pub fn release(&self) {
        self.release_as(StartsHolder::Update);
    }

    /// `holder` lets go of its hold; another's stays.
    pub fn release_as(&self, holder: StartsHolder) {
        self.counted().held.release(holder);
    }
}

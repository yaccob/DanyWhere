//! DanyWhere: the steps of the work a test dictation's flow told
//! (`Session::work_step`), as `FakePorts` records them.

use std::sync::Mutex;
use std::time::Duration;

/// Each step told: its limit, the number of events recorded before it and
/// the recording session it was told for, in their order.
#[derive(Default)]
pub struct WorkSteps(Mutex<Vec<(Duration, usize, u64)>>);

impl WorkSteps {
    /// A step of `session` that may take `limit`, told after `before`
    /// events.
    pub fn push(&self, limit: Duration, before: usize, session: u64) {
        self.0.lock().unwrap().push((limit, before, session));
    }

    /// The limits, in their order.
    pub fn limits(&self) -> Vec<Duration> {
        self.0.lock().unwrap().iter().map(|step| step.0).collect()
    }

    /// The limits, each with the number of events before it.
    pub fn at(&self) -> Vec<(Duration, usize)> {
        let steps = self.0.lock().unwrap();
        steps
            .iter()
            .map(|&(limit, before, _)| (limit, before))
            .collect()
    }

    /// The recording sessions the steps were told for, in their order.
    pub fn sessions(&self) -> Vec<u64> {
        self.0.lock().unwrap().iter().map(|step| step.2).collect()
    }
}

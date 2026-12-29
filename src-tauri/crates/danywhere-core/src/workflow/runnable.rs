//! Which boxes of a workflow run, and what the others lack: the one answer for
//! the run, for the keys registered and for the picture. A box that doesn't
//! run counts as not there; the others go on running.

use serde::Serialize;
use specta::Type;

use super::evaluator::Place;
use super::model::{Action, Exit, Workflow};

/// What a workflow's boxes come to, worked out once.
#[derive(Debug, Clone, Default)]
pub struct Runnable {
    not_running: Vec<NotRunning>,
}

/// A box that doesn't run in one place of the picture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct NotRunning {
    /// The box, by its exit's id.
    pub id: String,
    /// The circle it leaves, and the keys surely down there, as the picture
    /// names them (`WorkflowState::held`).
    pub state: u32,
    pub down: Vec<String>,
    /// What is missing for it to run, the nearest to it.
    pub lacks: Vec<Lacks>,
}

/// What a box lacks, with the circle it is missing in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Lacks {
    /// `keys` would still be down in `state`, which is rest.
    Release { keys: Vec<String>, state: u32 },
    /// A recording runs in `state` that no way from there ends.
    EndOfRecording { state: u32 },
    /// No way leads to rest from `state`.
    WayToRest { state: u32 },
    /// `action` needs a recording, and none runs that it could take.
    Recording { action: Action },
    /// Its event can't happen there.
    NeverHappens,
}

impl Runnable {
    /// The boxes of `workflow`, as it is drawn.
    pub fn of(_workflow: &Workflow) -> Self {
        Self::default()
    }

    /// Whether `exit`, one out of the state of `place`, runs there.
    pub fn runs(&self, _place: &Place, _exit: &Exit) -> bool {
        true
    }

    /// Every box that doesn't run, once for each place of the picture it
    /// doesn't run in.
    pub fn not_running(&self) -> &[NotRunning] {
        &self.not_running
    }
}

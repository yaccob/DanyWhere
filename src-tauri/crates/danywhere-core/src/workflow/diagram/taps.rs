//! What the compact picture draws as one box (user, 2026-12-30): a press that
//! does nothing with the release of its key, "tap ⇧↩", and with the hold time
//! after it, "hold ⇧↩". Only a picture and the form read this: the file, the run
//! and the registration keep every press and release apart.

use std::collections::BTreeSet;

use serde::Serialize;
use specta::Type;

use super::{WorkflowDiagram, WorkflowMoves, WorkflowState, WorkflowTransition};
use crate::workflow::model::{On, Workflow, OTHER_KEY};
use crate::workflow::runnable::{Lacks, NotRunning};

/// A key, or any one of several, that does something only once it is let go of
/// or held, by the indices of the diagram's states and transitions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct WorkflowTap {
    /// The state one is in only while the key is down, which the compact
    /// picture leaves out.
    pub state: u32,
    /// The presses that lead there, each the beginning of a tap and, where
    /// there is `hold`, of a hold.
    pub presses: Vec<u32>,
    /// The release that makes a tap of them.
    pub release: u32,
    /// The hold time that passes there.
    pub hold: Option<u32>,
}

/// The taps of `diagram`: each state only presses without an action lead to, and
/// only their keys lead out of, each of them by the one release and maybe the hold
/// time, whether they run or not. There is none where that state has what would
/// be nowhere to be found without it: a name, a box no picture draws, such as a
/// key that does nothing there, or the place of another key's release that is
/// missing there, as `not_running` says. A command from outside doesn't count.
pub fn taps(
    workflow: &Workflow,
    diagram: &WorkflowDiagram,
    not_running: &[NotRunning],
) -> Vec<WorkflowTap> {
    let ways = || (0u32..).zip(&diagram.transitions);
    let tap_at = |(state, shown): (u32, &WorkflowState)| {
        let into: Vec<_> = ways().filter(|(_, way)| way.to == Some(state)).collect();
        let out: Vec<_> = ways().filter(|(_, way)| way.from == state).collect();
        let mut all = into.iter().chain(&out).map(|(_, way)| way);
        let leads_on = !into.is_empty() && all.all(|way| way.to != Some(way.from));
        // Every key that goes down is among those of the release and the hold time.
        let followed = |press: &WorkflowTransition| {
            let keys = main_keys(press);
            let mut out = out.iter().map(|(_, way)| main_keys(way));
            !keys.contains(OTHER_KEY) && out.all(|there| keys.is_subset(&there))
        };
        let silent = into.iter().all(|(_, way)| {
            way.on == WorkflowMoves::Press && way.steps.is_empty() && followed(way)
        });
        let is_drawn = |id: &String| ways().any(|(_, way)| way.exit.as_ref() == Some(id));
        let mut lacks = not_running.iter().flat_map(|one| &one.lacks);
        let release_missing = lacks.any(|lack| match lack {
            Lacks::Release { state, keys } | Lacks::EndOfRecording { state, keys } => {
                *state == shown.circle && !keys.is_empty()
            }
            _ => false,
        });
        let unseen = release_missing
            || workflow.circle_name(shown.circle).is_some()
            || workflow.exits.iter().any(|exit| {
                exit.from == shown.circle && exit.on != On::Command && !is_drawn(&exit.id)
            });
        let by = |on| {
            let mut found = out.iter().filter(move |(_, way)| way.on == on);
            let (first, more) = (found.next(), found.next());
            first.filter(|_| more.is_none()).map(|(index, _)| *index)
        };
        let release = by(WorkflowMoves::Release)?;
        let hold = by(WorkflowMoves::Time);
        let nothing_else = out.len() == 1 + usize::from(hold.is_some());
        (leads_on && silent && !unseen && nothing_else).then(|| WorkflowTap {
            state,
            presses: into.iter().map(|(index, _)| *index).collect(),
            release,
            hold,
        })
    };
    (0u32..).zip(&diagram.states).filter_map(tap_at).collect()
}

/// The main keys that move `way`, one or another.
fn main_keys(way: &WorkflowTransition) -> BTreeSet<&str> {
    let more = way.more.iter().map(|combo| &*combo.main_key);
    more.chain([&*way.main_key]).collect()
}

#[cfg(test)]
mod tests;

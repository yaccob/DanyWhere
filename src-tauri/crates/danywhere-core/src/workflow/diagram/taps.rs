//! What the compact picture draws as one box (user, 2026-12-30): a press that
//! does nothing with the release of its key, "tap ⇧↩", and with the hold time
//! after it, "hold ⇧↩". Only a picture and the form read this: the file, the run
//! and the registration keep every press and release apart.

use serde::Serialize;
use specta::Type;

use super::{WorkflowDiagram, WorkflowMoves, WorkflowState, WorkflowTransition};
use crate::workflow::model::{On, Workflow, OTHER_KEY};
use crate::workflow::runnable::{Lacks, NotRunning};

/// A key that does something only once it is let go of or held, by the
/// indices of the diagram's states and transitions.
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

/// The taps of `diagram`: each state only presses of one key without an action
/// lead to, and only that key leads out of, by its release and maybe its hold
/// time. Where a box of them doesn't run, or another lacks something in that
/// state, there is none: the picture says it where it stands. Nor is there one
/// where that state has what would be nowhere to be found without it: a name, or
/// a box no picture draws, such as a key that does nothing there. A command from
/// outside doesn't count.
pub fn taps(
    workflow: &Workflow,
    diagram: &WorkflowDiagram,
    not_running: &[NotRunning],
) -> Vec<WorkflowTap> {
    let ways = || (0u32..).zip(&diagram.transitions);
    let tap_at = |(state, shown): (u32, &WorkflowState)| {
        let into: Vec<_> = ways().filter(|(_, way)| way.to == Some(state)).collect();
        let out: Vec<_> = ways().filter(|(_, way)| way.from == state).collect();
        let key = &into.first()?.1.main_key;
        let mut all = into.iter().chain(&out).map(|(_, way)| way);
        let one_key =
            key != OTHER_KEY && all.all(|way| way.main_key == *key && way.to != Some(way.from));
        let silent = into
            .iter()
            .all(|(_, way)| way.on == WorkflowMoves::Press && way.steps.is_empty());
        let lacking = not_running.iter().any(|one| {
            let is_press = |(_, way): &(u32, &WorkflowTransition)| way.exit.as_ref() == Some(&one.id);
            let here = |lack: &Lacks| matches!(lack, Lacks::Release { state, .. } if *state == shown.circle);
            one.state == shown.circle || into.iter().any(is_press) || one.lacks.iter().any(here)
        });
        let is_drawn = |id: &String| ways().any(|(_, way)| way.exit.as_ref() == Some(id));
        let unseen = workflow.circle_name(shown.circle).is_some()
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
        (one_key && silent && !lacking && !unseen && nothing_else).then(|| WorkflowTap {
            state,
            presses: into.iter().map(|(index, _)| *index).collect(),
            release,
            hold,
        })
    };
    (0u32..).zip(&diagram.states).filter_map(tap_at).collect()
}

#[cfg(test)]
mod tests;

//! The exits a dictation's end reads alike (W11): one end out of circles
//! of one phase takes one set of steps and pieces once one of them was
//! changed (`end-steps-differ`, [`super::carried_out`]), since the run
//! doesn't hand the end the exit it took. The page changes a box's steps
//! for all of them at once ([`Edit::SetStepsOfEnd`],
//! [`Edit::SetPiecesOfEnd`]), and tells which exits belong together
//! ([`end_groups`]).

use std::collections::HashMap;

use super::{as_carried_out, origins_of, read_as, Edit};
use crate::workflow::checks::phases_of;
use crate::workflow::from_lists::{Made, Origin};
use crate::workflow::model::{Action, Exit, Step, Workflow};

/// The group of each exit of `workflow` that ends a recording: exits of
/// one group are read alike by a dictation's end (the same end, read in
/// the same phase, [`read_as`]); an exit that ends nothing has none. The
/// group is a name for the window to compare, nothing more.
pub fn end_groups(workflow: &Workflow, lists: &Made) -> HashMap<String, String> {
    let origins = origins_of(workflow, lists);
    let phases = phases_of(workflow);
    workflow
        .exits
        .iter()
        .filter_map(|exit| match origins.get(&exit.id) {
            Some(Origin::Ends(end)) => {
                let read = read_as(end, phases.get(&exit.from));
                Some((exit.id.clone(), format!("{read:?}")))
            }
            _ => None,
        })
        .collect()
}

/// The ids of the exits read alike with `exit`, itself first; `exit`
/// alone where it ends nothing.
pub fn exits_of_end(workflow: &Workflow, lists: &Made, exit: &str) -> Vec<String> {
    let groups = end_groups(workflow, lists);
    let mut ids = vec![exit.to_string()];
    if let Some(group) = groups.get(exit) {
        for other in &workflow.exits {
            if other.id != exit && groups.get(&other.id) == Some(group) {
                ids.push(other.id.clone());
            }
        }
    }
    ids
}

/// `steps`, given for one exit of an end, as `other` of the same end takes
/// them: an exit out of a secret recording shows the recording first, and
/// the others don't ([`as_carried_out`]).
fn steps_for(other: &Exit, steps: &[Step]) -> Vec<Step> {
    let rest = as_carried_out(steps);
    match other.steps.first() {
        Some(step) if step.action == Action::RevealRecording => {
            let mut with = vec![step.clone()];
            with.extend(rest.iter().cloned());
            with
        }
        _ => rest.to_vec(),
    }
}

/// `edit` with each change of an end's steps or pieces spelled out for
/// every exit of that end, as [`Edit::SetSteps`] and [`Edit::SetPieces`].
pub(super) fn expand(workflow: &Workflow, edit: &Edit, lists: &Made) -> Edit {
    let exit_of = |id: &str| workflow.exits.iter().find(|exit| exit.id == id);
    match edit {
        Edit::SetStepsOfEnd { exit, steps } => {
            let Some(own) = exit_of(exit) else {
                return Edit::SetSteps {
                    exit: exit.clone(),
                    steps: steps.clone(),
                };
            };
            let edits = exits_of_end(workflow, lists, exit)
                .into_iter()
                .filter_map(|id| exit_of(&id))
                .map(|other| Edit::SetSteps {
                    exit: other.id.clone(),
                    steps: if other.id == own.id {
                        steps.clone()
                    } else {
                        steps_for(other, steps)
                    },
                })
                .collect();
            Edit::Several { edits }
        }
        Edit::SetPiecesOfEnd { exit, pieces } => Edit::Several {
            edits: exits_of_end(workflow, lists, exit)
                .into_iter()
                .map(|id| Edit::SetPieces {
                    exit: id,
                    pieces: pieces.clone(),
                })
                .collect(),
        },
        Edit::Several { edits } => Edit::Several {
            edits: edits
                .iter()
                .map(|edit| expand(workflow, edit, lists))
                .collect(),
        },
        other => other.clone(),
    }
}

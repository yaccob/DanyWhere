//! What a change told beside its own box, as the picture has it: the states
//! and boxes a person saw before it and doesn't see any more. What the picture
//! shows the evaluator says ([`diagram`]), so nothing is counted a second time.
//!
//! The workflow alone tells less: a circle a command from outside leads to
//! stays in it, with its name, though the picture leaves it out once no key
//! leads there ([`ByCommand`]). What nothing leads to any more, though it stays
//! as it was drawn, isn't told: nothing of it went.

use std::collections::BTreeSet;

use serde_json::Value;

use super::values_of;
use crate::profile_layers::Scope;
use crate::settings::AppSettings;
use crate::workflow::complete::whole;
use crate::workflow::diagram::diagram;
use crate::workflow::edit::taken_away::only_removes;
use crate::workflow::edit::{ByCommand, Edit, Told};
use crate::workflow::happening::happening;
use crate::workflow::model::{Stored, Workflow, REST};

/// A workflow with what its picture shows of it.
struct Shown {
    workflow: Workflow,
    circles: BTreeSet<u32>,
    exits: BTreeSet<String>,
}

impl Shown {
    fn of(settings: &AppSettings, scope: &Scope) -> Option<Self> {
        let values = values_of(settings, scope)?;
        let Stored::Known(workflow) = Stored::read(values.workflow.as_ref()?) else {
            return None;
        };
        let workflow = whole(&workflow);
        let picture = diagram(&workflow);
        let circles = picture.states.iter().map(|state| state.circle);
        let circles = circles.filter(|circle| *circle != REST).collect();
        let ways = picture.transitions.into_iter();
        let exits = ways.filter_map(|way| way.exit).collect();
        Some(Self {
            workflow,
            circles,
            exits,
        })
    }

    fn exit(&self, id: &str) -> Option<&crate::workflow::model::Exit> {
        self.workflow.exits.iter().find(|exit| exit.id == id)
    }
}

/// `told` of the change `edit`, as the window handed it over, which made
/// `after` of `before`, with what left `scope`'s picture where it takes boxes
/// away. Any other change is told by its own box alone.
pub(super) fn told(
    told: Told,
    before: &AppSettings,
    after: &AppSettings,
    scope: &Scope,
    edit: &Value,
) -> Told {
    let edit = serde_json::from_value::<Edit>(edit.clone()).ok();
    let Some(edit) = edit.filter(|edit| told != Told::Unchanged && only_removes(edit)) else {
        return told;
    };
    let (Some(was), Some(is)) = (Shown::of(before, scope), Shown::of(after, scope)) else {
        return told;
    };
    let (mut circles, mut exits) = match &told {
        Told::RemovedWith { circles, exits, .. } => (circles.clone(), exits.clone()),
        _ => Default::default(),
    };
    let mut meant = BTreeSet::new();
    touched(&edit, &mut meant);
    let mut by_command = ByCommand::default();
    let there: BTreeSet<u32> = is.workflow.circle_numbers().into_iter().collect();
    // Out of the picture, and it still comes: by a command alone.
    let comes = happening(&is.workflow).unwrap_or_default();
    let led_to = |circle: &u32| {
        let mut into = is.workflow.exits.iter().filter(|exit| exit.to == *circle);
        into.any(|exit| comes.contains(&exit.id))
    };
    for circle in was.circles.difference(&is.circles) {
        if there.contains(circle) {
            if led_to(circle) {
                by_command.circles.push(*circle);
            }
        } else if !circles.contains(circle) {
            circles.push(*circle);
        }
    }
    for id in was.exits.difference(&is.exits) {
        if meant.contains(id.as_str()) || exits.contains(id) {
            continue;
        }
        match is.exit(id) {
            None => exits.push(id.clone()),
            // One the change itself made another is no longer drawn since it
            // does nothing now, and that is what was asked for.
            Some(exit) if was.exit(id) == Some(exit) && comes.contains(id) => {
                by_command.exits.push(id.clone())
            }
            Some(_) => {}
        }
    }
    circles.sort_unstable();
    if circles.is_empty() && exits.is_empty() && by_command == ByCommand::default() {
        return told;
    }
    Told::RemovedWith {
        circles,
        exits,
        by_command,
    }
}

/// The exits `edit` changes or takes away by name.
pub(super) fn touched<'a>(edit: &'a Edit, exits: &mut BTreeSet<&'a str>) {
    match edit {
        Edit::SetEvent { exit, .. }
        | Edit::SetSteps { exit, .. }
        | Edit::SetPieces { exit, .. }
        | Edit::SetTarget { exit, .. }
        | Edit::SetExitMs { exit, .. }
        | Edit::SetStepsOfEnd { exit, .. }
        | Edit::SetPiecesOfEnd { exit, .. }
        | Edit::RemoveExit { exit } => {
            exits.insert(exit);
        }
        Edit::ChangeKey { exits: boxes, .. } => exits.extend(boxes.iter().map(String::as_str)),
        Edit::Several { edits } => {
            for edit in edits {
                touched(edit, exits);
            }
        }
        _ => {}
    }
}

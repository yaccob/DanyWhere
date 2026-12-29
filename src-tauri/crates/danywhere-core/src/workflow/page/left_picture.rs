//! What a change told beside its own box, as the picture has it: the states
//! and boxes a person saw before it and doesn't see any more. What the picture
//! shows the evaluator says ([`diagram`]), so nothing is counted a second time.
//!
//! The workflow alone tells less: a circle a command from outside leads to
//! stays in it, with its name, though the picture leaves it out once no key
//! leads there ([`ByCommand`]); and a circle that only waits for a release goes
//! with the end before it. Where only the changed box led there, that is the
//! release of its own key: it belongs to the box and isn't told
//! ([`of_its_own_key`]), also where a command leads there, which is no box.

use std::collections::BTreeSet;

use serde_json::Value;

use super::values_of;
use crate::key_sides::identical_press;
use crate::profile_layers::Scope;
use crate::settings::AppSettings;
use crate::workflow::complete::changing::{puts_back, waits};
use crate::workflow::complete::whole;
use crate::workflow::diagram::diagram;
use crate::workflow::edit::{ByCommand, Edit, Told};
use crate::workflow::model::{On, Stored, Workflow, REST};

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
/// `after` of `before`, with what left `scope`'s picture. An undo brings a
/// picture back whole and tells nothing.
pub(super) fn told(
    told: Told,
    before: &AppSettings,
    after: &AppSettings,
    scope: &Scope,
    edit: &Value,
) -> Told {
    let edit = serde_json::from_value::<Edit>(edit.clone()).ok();
    let Some(edit) = edit.filter(|edit| told != Told::Unchanged && !puts_back(edit)) else {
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
    let own = of_its_own_key(&was.workflow, &meant);
    let mut by_command = ByCommand::default();
    let there: BTreeSet<u32> = is.workflow.circle_numbers().into_iter().collect();
    for circle in was.circles.difference(&is.circles) {
        if own.contains(circle) {
            continue;
        }
        if there.contains(circle) {
            by_command.circles.push(*circle);
        } else if !circles.contains(circle) {
            circles.push(*circle);
        }
    }
    for id in was.exits.difference(&is.exits) {
        let of_own = was.exit(id).is_some_and(|exit| own.contains(&exit.from));
        if of_own || meant.contains(id.as_str()) || exits.contains(id) {
            continue;
        }
        match is.exit(id) {
            None => exits.push(id.clone()),
            // One the change itself made another is no longer drawn since it
            // does nothing now, and that is what was asked for.
            Some(exit) if was.exit(id) == Some(exit) => by_command.exits.push(id.clone()),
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

/// The circles of `workflow` that only wait for the release of the combination
/// one of the exits `meant` names, and that nothing but those leads to: they are
/// part of that exit's box. Another combination on the same main key is another
/// box's (⌃⌥⇧Space beside ⌃Space), and one another box leads to is a state of
/// its own; a command from outside that leads there is no box, and no picture
/// shows it.
fn of_its_own_key(workflow: &Workflow, meant: &BTreeSet<&str>) -> BTreeSet<u32> {
    let exits = workflow.exits.iter();
    let changed = exits.filter(|exit| meant.contains(exit.id.as_str()));
    let own: Vec<&str> = changed.filter_map(|exit| exit.keys.as_deref()).collect();
    let is_own = |keys: &str| own.iter().any(|own| identical_press(own, keys));
    let mut circles: BTreeSet<u32> = waits(workflow).into_iter().collect();
    circles.retain(|circle| {
        let mut out = workflow.exits_from(*circle);
        let boxes = workflow.exits.iter().filter(|exit| exit.on != On::Command);
        let mut into = boxes.filter(|exit| exit.to == *circle);
        out.all(|exit| exit.keys.as_deref().is_some_and(is_own))
            && into.all(|exit| meant.contains(exit.id.as_str()))
    });
    circles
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

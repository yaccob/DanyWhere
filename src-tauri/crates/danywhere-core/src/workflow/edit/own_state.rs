//! A state of its own for some of the boxes that lead to one
//! ([`Edit::OwnState`]). Boxes on many ways may lead to the same state, as
//! those that end at rest with one key down do ([`super::super::complete`]):
//! what is changed at a box out of it is changed for all of them. Here the
//! named ones get a new state with copies of every exit out of the shared one,
//! and the change that comes with it is made to those copies alone; the shared
//! state, its exits and every other way to it stay as they are.
//!
//! The new state is one a person drew: it isn't in the mark of the completed
//! ones ([`super::super::complete::COMPLETE`]).

use std::collections::{BTreeSet, HashMap};

use serde_json::Value;

use super::{fresh_id, Edit, Refused, Target, LIKE, STANDS_FOR};
use crate::workflow::from_lists::{Made, Origin};
use crate::workflow::model::{Workflow, REST};
use crate::workflow::numbers::drawn;

/// The state made for some ways, and what in it is what in the shared one.
pub(in crate::workflow) struct Own {
    shared: u32,
    circle: u32,
    /// The copy of each exit out of the shared state, by that one's id.
    copies: HashMap<String, String>,
}

/// `workflow` with `ways` led to a new state that does what the one they lead
/// to does; as it is, and no such state, where only they lead there.
pub(in crate::workflow) fn split(
    workflow: &Workflow,
    ways: &[String],
    lists: &Made,
) -> Result<(Workflow, Option<Own>), Refused> {
    let mut leads_to = BTreeSet::new();
    for id in ways {
        let way = workflow.exits.iter().find(|exit| exit.id == *id);
        let way = way.ok_or_else(|| Refused::new(format!("exit-not-found:{id}")))?;
        leads_to.insert(way.to);
    }
    let shared = match leads_to.into_iter().collect::<Vec<_>>()[..] {
        [REST] => return Err(Refused::new("own-state-of-rest")),
        [shared] => shared,
        _ => return Err(Refused::new("own-state-of-several")),
    };
    let mut others = workflow.exits.iter();
    let is_shared =
        others.any(|exit| exit.to == shared && exit.from != shared && !ways.contains(&exit.id));
    if !is_shared {
        return Ok((workflow.clone(), None));
    }
    let shown = drawn::beside_circles(workflow);
    let mut free = workflow.free_circles();
    let circle = free.find(|number| !shown.contains(number));
    let circle = circle.ok_or_else(|| Refused::new("own-state-of-several"))?;
    let mut apart = workflow.clone();
    for exit in &mut apart.exits {
        if ways.contains(&exit.id) {
            exit.to = circle;
        }
    }
    let mut copies = HashMap::new();
    for exit in workflow.exits_from(shared) {
        let mut copy = exit.clone();
        copy.id = fresh_id(&apart);
        copy.from = circle;
        if copy.to == shared {
            copy.to = circle;
        }
        stands_for_the_same(&mut apart, &exit.id, &mut copy, lists);
        copies.insert(exit.id.clone(), copy.id.clone());
        apart.exits.push(copy);
    }
    crate::workflow::stored::forget_changed(workflow, &mut apart, false);
    drawn::keep_seen(workflow, &mut apart);
    let own = Own {
        shared,
        circle,
        copies,
    };
    Ok((apart, Some(own)))
}

/// Lets `copy` stand for the entry of the lists the exit `of` stands for. One
/// that starts or ends a recording by itself has none, and its copy is
/// another one by itself.
fn stands_for_the_same(
    workflow: &mut Workflow,
    of: &str,
    copy: &mut super::super::model::Exit,
    lists: &Made,
) {
    let Some(Value::Object(noted)) = workflow.extra.get_mut(STANDS_FOR) else {
        return;
    };
    let Some(origin) = noted.get(of).cloned() else {
        return;
    };
    let read = serde_json::from_value::<Origin>(origin.clone());
    let of_the_lists = |origin: &Origin| lists.origins.values().any(|listed| listed == origin);
    if read.is_ok_and(|origin| of_the_lists(&origin)) {
        noted.insert(copy.id.clone(), origin);
        let like = copy.extra.entry(LIKE.to_string());
        like.or_insert_with(|| Value::String(of.to_string()));
    }
}

impl Own {
    /// `edit` with the new state and its exits in place of the shared one's.
    pub(in crate::workflow) fn at_its_copies(&self, edit: &Edit) -> Edit {
        let mut edit = edit.clone();
        self.lead(&mut edit);
        edit
    }

    fn lead(&self, edit: &mut Edit) {
        let id = |exit: &mut String| {
            if let Some(copy) = self.copies.get(exit) {
                exit.clone_from(copy);
            }
        };
        let at = |target: &mut Target| {
            if *target == Target::Circle(self.shared) {
                *target = Target::Circle(self.circle);
            }
        };
        match edit {
            Edit::SetEvent { exit, .. }
            | Edit::SetSteps { exit, .. }
            | Edit::SetPieces { exit, .. }
            | Edit::SetExitMs { exit, .. }
            | Edit::SetStepsOfEnd { exit, .. }
            | Edit::SetPiecesOfEnd { exit, .. }
            | Edit::RemoveExit { exit } => id(exit),
            Edit::SetTarget { exit, to } => {
                id(exit);
                at(to);
            }
            Edit::ChangeKey { exits, .. } => exits.iter_mut().for_each(id),
            Edit::AddExit { from, to, like, .. } => {
                at(from);
                at(to);
                like.iter_mut().for_each(id);
            }
            Edit::SetCircleName { circle, .. } => at(circle),
            Edit::Several { edits } => edits.iter_mut().for_each(|edit| self.lead(edit)),
            Edit::RenameKey { .. }
            | Edit::RenameInstead { .. }
            | Edit::OwnState { .. }
            | Edit::SetHoldMs { .. }
            | Edit::SetEarlierDictations { .. }
            | Edit::SetDefaultPieces { .. }
            | Edit::Replace { .. } => {}
        }
    }
}

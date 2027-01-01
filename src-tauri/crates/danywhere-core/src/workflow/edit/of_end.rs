//! A change of what a box does is of that box alone (user, 2026-12-29). The
//! boxes that end a recording by one entry of the lists are read alike by a
//! dictation's end ([`end_groups`]) where it isn't told the box taken
//! ([`unlike_the_others`]). So a box that says
//! something else than the others of its end after a change gets an end of its
//! own ([`untie`], [`own_end`]), and every other box stays as it is, by sign.
//! Which end it was it keeps to itself ([`ENDED_AS`]).

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::{as_carried_out, origins_of, own_end, read_as, LIKE, STANDS_FOR};
use crate::end_keys::EndChoice;
use crate::workflow::checks::phases_of;
use crate::workflow::from_lists::{Made, Origin};
use crate::workflow::model::{Exit, On, PiecesOverride, Step, Workflow};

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
                let spoken = phases.spoken(exit.from).into_iter();
                let read = spoken.map(|spoken| format!("{:?}", read_as(end, spoken)));
                Some((exit.id.clone(), read.collect::<Vec<_>>().join(" ")))
            }
            _ => None,
        })
        .collect()
}

/// The field of an exit that got an end of its own by a change that names the
/// end it was till then. The box says itself all it does; this is for a
/// dictation no box ends, which does as the box of that end would
/// (`stored::no_exit`). A build that doesn't know it leaves it as it is.
pub(in crate::workflow) const ENDED_AS: &str = "ended_as";

/// The end `exit` was before it got one of its own ([`ENDED_AS`]).
pub(in crate::workflow) fn ended_as(exit: &Exit) -> Option<EndChoice> {
    serde_json::from_value(exit.extra.get(ENDED_AS)?.clone()).ok()
}

/// What a box does, as an end carries it out.
fn says(exit: &Exit) -> (&[Step], &Option<PiecesOverride>) {
    (as_carried_out(&exit.steps), &exit.pieces)
}

/// The exits of `made` that do what an exit of the lists for the same entry
/// does out of a circle of the same phase: a dictation's end reads its entry
/// for them (the lists' numbers may be others').
pub(in crate::workflow) fn as_listed(made: &Made, lists: &Made) -> HashSet<String> {
    let (phases, listed_phases) = (phases_of(&made.workflow), phases_of(&lists.workflow));
    let exits = made.workflow.exits.iter().filter(|exit| {
        let origin = made.origins.get(&exit.id);
        lists.workflow.exits.iter().any(|listed| {
            lists.origins.get(&listed.id) == origin
                && phases.spoken(exit.from) == listed_phases.spoken(listed.from)
                && listed.steps == exit.steps
                && listed.pieces == exit.pieces
        })
    });
    exits.map(|exit| exit.id.clone()).collect()
}

/// The exits of `made` that say something else than others of their end
/// ([`end_groups`]) and can't be carried out so: where a dictation's end isn't
/// told the exit taken (an entry of History that doesn't say it or whose
/// workflow has it no more, an end that is no exit's), it reads the
/// first one of them that isn't the lists' for all. Those that are the lists' go
/// on, and so do two that never end the same recording.
pub(super) fn unlike_the_others(made: &Made, lists: &Made) -> Vec<String> {
    let groups = end_groups(&made.workflow, lists);
    let listed = as_listed(made, lists);
    let mut ends: Vec<&Exit> = made.workflow.exits.iter().collect();
    ends.retain(|exit| groups.contains_key(&exit.id));
    ends.sort_by_key(|exit| exit.from);
    let (kept, own): (Vec<&Exit>, Vec<&Exit>) =
        ends.into_iter().partition(|exit| listed.contains(&exit.id));
    let phases = phases_of(&made.workflow);
    let unlike = own.iter().filter(|exit| {
        let ended = phases.ended_by(exit);
        let of_its = |other: &&&Exit| {
            let mut of_other = phases.ended_by(other).into_iter();
            groups[&other.id] == groups[&exit.id] && of_other.any(|spoken| ended.contains(&spoken))
        };
        let mut listed = kept.iter().filter(of_its).peekable();
        match listed.peek() {
            Some(_) => listed.any(|other| says(other) != says(exit)),
            None => own.iter().find(of_its).map(|first| says(first)) != Some(says(exit)),
        }
    });
    unlike.map(|exit| exit.id.clone()).collect()
}

/// The exits of `now` that do something else than in `before`, or are new.
fn saying_otherwise<'a>(before: &'a Workflow, now: &'a Workflow) -> impl Iterator<Item = &'a Exit> {
    now.exits.iter().filter(|exit| {
        let mut had = before.exits.iter();
        let had = had.find(|other| other.id == exit.id);
        had.map(says) != Some(says(exit))
    })
}

/// Gives each box of `now` whose steps or pieces differ from those it had in
/// `before`, or that is new there, an end of its own where the others of its
/// end say something else, or where it ends no recording any more: its note
/// ([`super::STANDS_FOR`]) and the box it is like ([`super::LIKE`]) go, for it
/// alone. A command from outside has no end of its own, so its box stays with
/// the others.
pub(in crate::workflow) fn untie(before: &Workflow, now: &mut Workflow, lists: &Made) {
    let changed: Vec<String> = saying_otherwise(before, now)
        .filter(|exit| exit.on != On::Command)
        .map(|exit| exit.id.clone())
        .collect();
    for id in changed {
        let origins = origins_of(now, lists);
        let Some(Origin::Ends(end)) = origins.get(&id) else {
            continue;
        };
        if matches!(end, EndChoice::OfBox(_)) {
            continue;
        }
        let Some(at) = now.exits.iter().position(|exit| exit.id == id) else {
            continue;
        };
        let mut alone = now.exits[at].clone();
        alone.extra.remove(LIKE);
        let ends = own_end::of(&alone).is_some();
        let groups = end_groups(now, lists);
        let differs = now
            .exits
            .iter()
            .any(|other| groups.get(&other.id) == groups.get(&id) && says(other) != says(&alone));
        if ends && !differs {
            continue;
        }
        if let Some(end) = serde_json::to_value(end).ok().filter(|_| ends) {
            alone.extra.insert(ENDED_AS.to_string(), end);
        }
        now.exits[at] = alone;
        stand_alone(now, &id);
    }
}

/// Has the box `id` of `workflow` stand for itself: its note and the box it is
/// like go.
pub(in crate::workflow) fn stand_alone(workflow: &mut Workflow, id: &str) {
    for exit in workflow.exits.iter_mut().filter(|exit| exit.id == id) {
        exit.extra.remove(LIKE);
    }
    if let Some(Value::Object(noted)) = workflow.extra.get_mut(STANDS_FOR) {
        noted.remove(id);
    }
}

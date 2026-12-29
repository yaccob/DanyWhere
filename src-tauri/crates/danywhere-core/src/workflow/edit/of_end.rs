//! A change of what a box does is of that box alone (user, 2026-12-29). The
//! boxes that end a recording by one entry of the lists are read alike by a
//! dictation's end ([`end_groups`]), since the run doesn't hand it the box it
//! took ([`super::carried_out`], `end-steps-differ`). So a box that says
//! something else than the others of its end after a change gets an end of its
//! own ([`untie`], [`own_end`]), and every other box stays as it is, by sign.
//! Which end it was it keeps to itself ([`ENDED_AS`]).

use std::collections::HashMap;

use serde_json::Value;

use super::{as_carried_out, origins_of, own_end, read_as, LIKE, STANDS_FOR};
use crate::end_keys::EndChoice;
use crate::workflow::checks::phases_of;
use crate::workflow::from_lists::{Made, Origin};
use crate::workflow::model::{Exit, On, PiecesOverride, Step, Workflow};
use crate::workflow::without_recording;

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

/// The exits of `now` that do something else than in `before`, or are new.
fn saying_otherwise<'a>(before: &'a Workflow, now: &'a Workflow) -> impl Iterator<Item = &'a Exit> {
    now.exits.iter().filter(|exit| {
        let mut had = before.exits.iter();
        let had = had.find(|other| other.id == exit.id);
        had.map(says) != Some(says(exit))
    })
}

/// `command-actions:<exit>` instead of `code`, an `end-steps-differ`, where the
/// change was of what a command from outside does: it ends a recording by the
/// entry of the lists it shares with others, so its box alone can't say
/// anything else ([`untie`]).
pub(super) fn refused_for_a_command(
    before: &Workflow,
    now: &Workflow,
    code: &str,
) -> Option<String> {
    let command = saying_otherwise(before, now).find(|exit| exit.on == On::Command)?;
    code.starts_with("end-steps-differ:")
        .then(|| format!("command-actions:{}", command.id))
}

/// Gives each box of `now` whose steps or pieces differ from those it had in
/// `before`, or that is new there, an end of its own where the others of its
/// end say something else, or where it ends no recording any more: its note
/// ([`super::STANDS_FOR`]) and the box it is like ([`super::LIKE`]) go, for it
/// alone. A command from outside has no end of its own, so its box stays with
/// the others ([`refused_for_a_command`]).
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
        let ends = own_end::of(&alone, &without_recording(now)).is_some();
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
        if let Some(Value::Object(noted)) = now.extra.get_mut(STANDS_FOR) {
            noted.remove(&id);
        }
    }
}

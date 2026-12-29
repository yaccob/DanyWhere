//! Taking boxes away (user, 2026-12-27): every box goes, in any order, the
//! last of a branch too, whose state then has no way back to rest. The
//! workflow runs all the same: the picture warns at such a state, and "Back
//! to Rest" in the tray's menu leads out of it, out of a recording Escape.
//!
//! Any other change may leave or make such a state too (user, 2026-12-29): a
//! box added into a new state, one led elsewhere, an action taken away. What is
//! missing is the picture's to say, and nothing is refused for it
//! ([`refused_by_the_checks`]).
//!
//! What happened before and can never happen any more once a box is gone or
//! changed (the release of a key that is down nowhere there now, the press of
//! one that is down on every way there) goes with it ([`never_again`]), as what
//! only a removed box reached always has, and is told with it: left in the file
//! it would stand in no picture, and come back unasked with a later change. For
//! the same reason one that could never happen before goes where it would once a
//! box is taken away. Any other change leaves it as it is, and it shows. What can still happen stays, also where only a command leads there.

use std::collections::HashSet;

use super::{check, prune, CheckContext, Edit, Problem, Refused};
use crate::workflow::happening::happening;
use crate::workflow::model::Workflow;

/// Refused: another box's end would wait for a key that isn't down there.
const WAITS_FOR_A_KEY_UP: &str = "breaks:release-without-press";

/// The code of [`Problem::KeyTwice`].
const KEY_TWICE: &str = "key-twice";

/// Whether `edit` only takes boxes away.
pub(in crate::workflow) fn only_removes(edit: &Edit) -> bool {
    match edit {
        Edit::RemoveExit { .. } => true,
        Edit::Several { edits } => edits.iter().all(only_removes),
        _ => false,
    }
}

/// Refuses `edit`, which made `changed` of `workflow`, where it brings an error
/// the checks find. A state no key leads back to rest from is none: the
/// workflow runs with it, whether a change added it, led a box there or took
/// the way out of it away.
pub(super) fn refused_by_the_checks(
    workflow: &Workflow,
    changed: &Workflow,
    context: &CheckContext,
) -> Result<(), Refused> {
    let had: Vec<Problem> = check(workflow, context);
    let mut codes: Vec<&str> = check(changed, context)
        .iter()
        .filter(|problem| problem.is_error() && !had.contains(problem))
        .map(Problem::code)
        .collect();
    codes.dedup();
    if codes.is_empty() {
        return Ok(());
    }
    // Of two boxes on one key the run takes one: what else is found follows.
    if codes.contains(&KEY_TWICE) {
        codes = vec![KEY_TWICE];
    }
    Err(Refused::new(format!("breaks:{}", codes.join(","))))
}

/// Takes out of `changed`, which `edit` made of `workflow`, every exit that
/// happened before and can't happen any more, or where it only takes boxes away
/// only now could, and what only it reached; their ids. What can happen the evaluator says, and nobody else
/// ([`happening`]). The exits the change itself added or changed are never
/// dropped: refusing one is for the checks. An undo takes nothing along, nor
/// does a change that gives a circle a key it has already: the run takes one of
/// the two only, and the checks turn the change down. The releases out of the
/// circles that wait (`waits`) stay with the boxes that lead there.
pub(super) fn never_again(
    workflow: &Workflow,
    changed: &mut Workflow,
    edit: &Edit,
    waits: &[u32],
    context: &CheckContext,
) -> Vec<String> {
    let mut gone = Vec::new();
    if matches!(edit, Edit::Replace { .. }) || moves_alike(workflow, changed) {
        return gone;
    }
    let had = check(workflow, context);
    let twice = |one: &Problem| matches!(one, Problem::KeyTwice { .. }) && !had.contains(one);
    if check(changed, context).iter().any(twice) {
        return gone;
    }
    let left_alone: HashSet<String> = changed
        .exits
        .iter()
        .filter(|exit| workflow.exits.contains(exit) && !waits.contains(&exit.from))
        .map(|exit| exit.id.clone())
        .collect();
    let before = happening(workflow);
    let removes = only_removes(edit);
    loop {
        let now = happening(changed);
        let came_to_nothing = by_the_checks(changed, &had, context);
        let turned = |id: &String| match (&before, &now) {
            (Some(before), Some(now)) => match before.contains(id) {
                true => !now.contains(id),
                false => removes && now.contains(id),
            },
            _ => false,
        };
        let count = changed.exits.len();
        changed.exits.retain(|exit| {
            let goes = left_alone.contains(&exit.id)
                && (turned(&exit.id) || came_to_nothing.contains(&exit.id));
            if goes {
                gone.push(exit.id.clone());
            }
            !goes
        });
        if changed.exits.len() == count {
            break;
        }
        gone.extend(prune(changed));
    }
    gone
}

/// The exits of `changed` the checks find waiting for a key that is down there
/// on no way, beside what they `had` found before. One the evaluator held for
/// impossible before too goes with the box that is taken away: left there, the
/// checks would refuse the change, and every box can be taken away.
fn by_the_checks(changed: &Workflow, had: &[Problem], context: &CheckContext) -> HashSet<String> {
    let found = check(changed, context).into_iter();
    let new = found.filter(|problem| !had.contains(problem));
    new.filter_map(|problem| match problem {
        Problem::TimeWhereNoneRuns { exit } | Problem::ReleaseWithoutPress { exit } => Some(exit),
        _ => None,
    })
    .collect()
}

/// Refuses `changed`, made of `workflow`, where one of the circles that wait
/// (`waits`) would wait for a key that is up already on some way there: a
/// dictation that ends in it wouldn't come to rest.
pub(super) fn refused_for_a_circle_that_waits(
    workflow: &Workflow,
    changed: &Workflow,
    waits: &[u32],
    context: &CheckContext,
) -> Result<(), Refused> {
    let had = check(workflow, context);
    let its = |circle: &u32| waits.contains(circle);
    let stays = |problem: &Problem| match problem {
        Problem::NoWayToRest { circle } => its(circle),
        Problem::ReleaseWithoutPress { exit } => {
            let mut exits = changed.exits.iter();
            exits.any(|one| one.id == *exit && its(&one.from))
        }
        _ => false,
    };
    let found = check(changed, context).into_iter();
    match found
        .filter(|one| !had.contains(one))
        .any(|one| stays(&one))
    {
        true => Err(Refused::new(WAITS_FOR_A_KEY_UP)),
        false => Ok(()),
    }
}

/// Whether the two have the same exits by what moves them and where they
/// lead, whatever they do and are called.
pub(in crate::workflow) fn moves_alike(a: &Workflow, b: &Workflow) -> bool {
    let of = |workflow: &Workflow| -> Vec<_> {
        let exits = workflow.exits.iter();
        exits
            .map(|exit| {
                let moved = (exit.on.clone(), exit.keys.clone(), exit.ms);
                (exit.id.clone(), exit.from, exit.to, moved)
            })
            .collect()
    };
    a.hold_ms == b.hold_ms && of(a) == of(b)
}

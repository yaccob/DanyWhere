//! Taking boxes away (user, 2026-12-27): every box goes, in any order, the
//! last of a branch too, whose state then has no way back to rest. The
//! workflow runs all the same: the picture warns at such a state, and "Back
//! to Rest" in the tray's menu leads out of it, out of a recording Escape.
//!
//! An action taken from a box is the same: the recording it ended runs on, and
//! the box, which then only leads on, leads where it runs
//! ([`only_takes_actions`]).
//!
//! Leading a box elsewhere can take the last way to rest in the same way, and
//! is the same too (user, 2026-12-29; [`only_leads_elsewhere`]).
//!
//! So a change that only takes away or leads elsewhere, or that brings an
//! earlier state back, is never refused for a way it leaves missing. Everything
//! else keeps the old rule ([`refused_by_the_checks`]): what is added leaves
//! every state a way to rest, unless it takes that way along itself or only
//! begins a new state with a key down ([`is_to_be_continued`]).
//!
//! What happened before and can never happen any more once a box is gone or
//! changed (the release of a key that is down nowhere there now, the press of
//! one that is down on every way there) goes with it ([`never_again`]), as what
//! only a removed box reached always has, and is told with it: left in the file
//! it would stand in no picture, and come back unasked with a later change. For
//! the same reason one that could never happen before goes where it now would.
//! What can still happen stays, also where only a command leads there.

use std::collections::{BTreeSet, HashSet};

use super::{check, prune, CheckContext, Edit, Problem, Refused, Target};
use crate::workflow::happening::happening;
use crate::workflow::keys::same_key;
use crate::workflow::model::{Exit, On, Step, Workflow, REST};
use crate::workflow::walk::Walk;

/// Whether `edit` only takes boxes away.
pub(in crate::workflow) fn only_removes(edit: &Edit) -> bool {
    match edit {
        Edit::RemoveExit { .. } => true,
        Edit::Several { edits } => edits.iter().all(only_removes),
        _ => false,
    }
}

/// Whether `edit` only leads boxes to other states there are.
fn only_leads_elsewhere(edit: &Edit) -> bool {
    match edit {
        Edit::SetTarget { to, .. } => matches!(to, Target::Circle(_)),
        Edit::Several { edits } => edits.iter().all(only_leads_elsewhere),
        _ => false,
    }
}

/// Whether `edit` only takes actions from boxes of `workflow`: beside that a box
/// that loses some, or a release that does nothing, may lead elsewhere, and
/// what is added does nothing and stands in the place of such a box or lets go
/// of its key.
fn only_takes_actions(workflow: &Workflow, edit: &Edit) -> bool {
    let mut parts = Vec::new();
    flatten(edit, &mut parts);
    let exit_of = |id: &str| workflow.exits.iter().find(|exit| exit.id == id);
    let loses = |part: &&Edit| match part {
        Edit::SetSteps { exit, steps } | Edit::SetStepsOfEnd { exit, steps } => {
            exit_of(exit).is_some_and(|exit| is_less(steps, &exit.steps))
        }
        _ => false,
    };
    let losing: Vec<&Exit> = parts
        .iter()
        .copied()
        .filter(|part| loses(part))
        .chain(parts.iter().copied().filter(|part| only_removes(part)))
        .filter_map(|part| match part {
            Edit::SetSteps { exit, .. }
            | Edit::SetStepsOfEnd { exit, .. }
            | Edit::RemoveExit { exit } => exit_of(exit),
            _ => None,
        })
        .collect();
    let is_losing = |id: &str| losing.iter().any(|exit| exit.id == id);
    !losing.is_empty()
        && parts.iter().all(|part| match part {
            Edit::RemoveExit { .. } => true,
            Edit::SetSteps { .. } | Edit::SetStepsOfEnd { .. } => loses(part),
            Edit::SetTarget { exit, .. } => {
                is_losing(exit)
                    || exit_of(exit)
                        .is_some_and(|exit| exit.on == On::Release && exit.steps.is_empty())
            }
            Edit::AddExit {
                on, keys, steps, ..
            } => {
                let same = |exit: &&Exit| match (&exit.keys, keys) {
                    (Some(a), Some(b)) => same_key(a, b),
                    _ => false,
                };
                steps.is_empty()
                    && losing
                        .iter()
                        .any(|exit| same(exit) && (*on == exit.on || *on == On::Release))
            }
            _ => false,
        })
}

fn flatten<'a>(edit: &'a Edit, parts: &mut Vec<&'a Edit>) {
    match edit {
        Edit::Several { edits } => edits.iter().for_each(|edit| flatten(edit, parts)),
        one => parts.push(one),
    }
}

/// Whether `steps` are `had` without some of them, in the same order.
fn is_less(steps: &[Step], had: &[Step]) -> bool {
    let mut rest = had.iter();
    steps.len() < had.len()
        && steps
            .iter()
            .all(|step| rest.any(|one| one.action == step.action))
}

/// Whether `problem` is only what is missing without being wrong: the
/// workflow runs with it, but nothing added or changed may bring it.
fn is_missing(problem: &Problem) -> bool {
    matches!(problem, Problem::NoWayToRest { .. })
}

/// Refuses `edit`, which made `changed` of `workflow` and took `along` what
/// can't happen any more, where it brings a problem the checks find. A way
/// that is missing since it went along is told, not refused.
pub(super) fn refused_by_the_checks(
    workflow: &Workflow,
    changed: &Workflow,
    edit: &Edit,
    along: bool,
    context: &CheckContext,
) -> Result<(), Refused> {
    let lenient = along
        || only_removes(edit)
        || only_leads_elsewhere(edit)
        || only_takes_actions(workflow, edit)
        || matches!(edit, Edit::Replace { .. });
    let counts = |problem: &Problem| problem.is_error() || (!lenient && is_missing(problem));
    let had: Vec<Problem> = check(workflow, context)
        .into_iter()
        .filter(counts)
        .collect();
    let mut codes: Vec<&str> = check(changed, context)
        .iter()
        .filter(|problem| counts(problem) && !had.contains(problem))
        .filter(|problem| !is_to_be_continued(workflow, changed, &had, problem))
        .map(Problem::code)
        .collect();
    codes.dedup();
    if codes.is_empty() {
        return Ok(());
    }
    Err(Refused::new(format!("breaks:{}", codes.join(","))))
}

/// Whether `problem` is of a state `changed` has and `workflow` hadn't, which
/// is to be continued: from it a new state is reached without any exit so
/// far in which a key is down, which is let go of or held next (user,
/// 2026-12-27), or one that had no way to rest before. The way is missing
/// there, and once it is added this state has it too.
fn is_to_be_continued(
    workflow: &Workflow,
    changed: &Workflow,
    had: &[Problem],
    problem: &Problem,
) -> bool {
    let Problem::NoWayToRest { circle } = problem else {
        return false;
    };
    let known = workflow.circle_numbers();
    if known.contains(circle) {
        return false;
    }
    // Without the exits to rest, which may be left there with a key down that
    // has nothing to do with this branch.
    let mut on_the_way = changed.clone();
    on_the_way.exits.retain(|exit| exit.to != REST);
    let is_begun = |circle: u32| {
        !known.contains(&circle)
            && changed.exits_from(circle).next().is_none()
            && a_key_is_down(&on_the_way, circle)
    };
    let (mut seen, mut open) = (HashSet::from([*circle]), vec![*circle]);
    while let Some(from) = open.pop() {
        if is_begun(from) || had.contains(&Problem::NoWayToRest { circle: from }) {
            return true;
        }
        let further = changed.exits_from(from).map(|exit| exit.to);
        open.extend(further.filter(|to| seen.insert(*to)));
    }
    false
}

/// Whether a key is down in `circle`: one was held into it, or can be on some
/// way there. Asked for each key by itself: a walk
/// forgets one nothing waits for, and in a state that has only begun nothing
/// waits yet.
fn a_key_is_down(workflow: &Workflow, circle: u32) -> bool {
    let mut into = workflow.exits.iter().filter(|exit| exit.to == circle);
    if into.any(|exit| exit.on == On::Time) {
        return true;
    }
    let presses = workflow.exits.iter().filter(|exit| exit.on == On::Press);
    let keys: BTreeSet<&str> = presses.filter_map(|exit| exit.keys.as_deref()).collect();
    keys.into_iter().any(|keys| {
        let walk = Walk::of_key(workflow, keys);
        let mut there = walk.states.iter().filter(|state| state.circle == circle);
        there.any(|state| state.held.iter().any(|(held, _)| same_key(held, keys)))
    })
}

/// Takes out of `changed`, which `edit` made of `workflow`, every exit that
/// happened before and can't happen any more, or only now could, and what only
/// it reached; their ids. What can happen the evaluator says, and nobody else
/// ([`happening`]). The exits the change itself added or changed are never
/// dropped: refusing one is for the checks. An undo takes nothing along, nor
/// does a change that gives a circle a key it has already: the run takes one of
/// the two only, and the checks turn the change down.
pub(super) fn never_again(
    workflow: &Workflow,
    changed: &mut Workflow,
    edit: &Edit,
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
        .filter(|exit| workflow.exits.contains(exit))
        .map(|exit| exit.id.clone())
        .collect();
    let before = happening(workflow);
    loop {
        let now = happening(changed);
        let came_to_nothing = by_the_checks(changed, &had, context);
        let turned = |id: &String| match (&before, &now) {
            (Some(before), Some(now)) => before.contains(id) != now.contains(id),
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

/// Whether the two have the same exits by what moves them and where they
/// lead, whatever they do and are called.
fn moves_alike(a: &Workflow, b: &Workflow) -> bool {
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

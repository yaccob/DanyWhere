//! Taking boxes away (user, 2026-12-27): every box goes, in any order, the
//! last of a branch too, whose state then has no way back to rest. The
//! workflow runs all the same: the picture warns at such a state, and "Back
//! to Rest" in the tray's menu leads out of it, out of a recording Escape.
//!
//! So a change that only takes away, or that brings an earlier state back, is
//! never refused for a way it leaves missing. Everything else keeps the old
//! rule ([`refused_by_the_checks`]): what is added or led elsewhere leaves
//! every state a way to rest.
//!
//! What can never happen any more once a box is gone (the release of a key
//! that is down nowhere there now) goes with it ([`never_again`]), as what
//! only a removed box reached always has, and is told with it: left in the
//! file it would stand in no picture, and come back unasked with a later
//! change. For the same reason one that stood in no picture before (the press
//! of a key that was down there) goes where it would come to stand in one.

use std::collections::HashSet;

use super::{check, prune, CheckContext, Edit, Problem, Refused};
use crate::workflow::diagram::diagram;
use crate::workflow::model::{On, Workflow};

/// Whether `edit` only takes boxes away.
pub(in crate::workflow) fn only_removes(edit: &Edit) -> bool {
    match edit {
        Edit::RemoveExit { .. } => true,
        Edit::Several { edits } => edits.iter().all(only_removes),
        _ => false,
    }
}

/// Whether `problem` is only what is missing without being wrong: the
/// workflow runs with it, but nothing added or changed may bring it.
fn is_missing(problem: &Problem) -> bool {
    matches!(
        problem,
        Problem::NoWayToRest { .. } | Problem::TimeNotAlways { .. }
    )
}

/// Refuses `edit`, which made `changed` of `workflow`, where it brings a
/// problem the checks find.
pub(super) fn refused_by_the_checks(
    workflow: &Workflow,
    changed: &Workflow,
    edit: &Edit,
    context: &CheckContext,
) -> Result<(), Refused> {
    let lenient = only_removes(edit) || matches!(edit, Edit::Replace { .. });
    let counts = |problem: &Problem| problem.is_error() || (!lenient && is_missing(problem));
    let had: Vec<Problem> = check(workflow, context)
        .into_iter()
        .filter(counts)
        .collect();
    let mut codes: Vec<&str> = check(changed, context)
        .iter()
        .filter(|problem| counts(problem) && !had.contains(problem))
        .filter(|problem| !leads_where_none_was(workflow, changed, &had, problem))
        .map(Problem::code)
        .collect();
    codes.dedup();
    if codes.is_empty() {
        return Ok(());
    }
    Err(Refused::new(format!("breaks:{}", codes.join(","))))
}

/// Whether `problem` is of a state `changed` has and `workflow` hadn't, from
/// which one is reached that had no way to rest before: the way is missing
/// there, and once it is added the new state has it too.
fn leads_where_none_was(
    workflow: &Workflow,
    changed: &Workflow,
    had: &[Problem],
    problem: &Problem,
) -> bool {
    let Problem::NoWayToRest { circle } = problem else {
        return false;
    };
    if workflow.circle_numbers().contains(circle) {
        return false;
    }
    let (mut seen, mut open) = (HashSet::from([*circle]), vec![*circle]);
    while let Some(from) = open.pop() {
        if had.contains(&Problem::NoWayToRest { circle: from }) {
            return true;
        }
        let further = changed.exits_from(from).map(|exit| exit.to);
        open.extend(further.filter(|to| seen.insert(*to)));
    }
    false
}

/// Takes out of `changed`, which `edit` made of `workflow`, every exit that
/// can't happen any more now that others are gone, or only now could, and what
/// only it reached; their ids. Nothing where `edit` does more than take away.
pub(super) fn never_again(
    workflow: &Workflow,
    changed: &mut Workflow,
    edit: &Edit,
    context: &CheckContext,
) -> Vec<String> {
    let mut gone = Vec::new();
    if !only_removes(edit) {
        return gone;
    }
    let had = check(workflow, context);
    let shown_before = shown(workflow);
    loop {
        let shown_now = shown(changed);
        let new: Vec<Problem> = check(changed, context)
            .into_iter()
            .filter(|problem| !had.contains(problem))
            .collect();
        let before = changed.exits.len();
        changed.exits.retain(|exit| {
            let unseen = exit.on != On::Command
                && shown_before.contains(&exit.id)
                && !shown_now.contains(&exit.id);
            let never = new.iter().any(|problem| match problem {
                Problem::ReleaseWithoutPress { exit: id }
                | Problem::TimeWhereNoneRuns { exit: id } => *id == exit.id,
                Problem::Unreachable { circle } => exit.from == *circle || exit.to == *circle,
                _ => false,
            });
            let appears = !shown_before.contains(&exit.id) && shown_now.contains(&exit.id);
            let goes = unseen || never || appears;
            if goes {
                gone.push(exit.id.clone());
            }
            !goes
        });
        gone.extend(prune(changed));
        if changed.exits.len() == before {
            return gone;
        }
    }
}

/// The exits the picture of `workflow` shows.
fn shown(workflow: &Workflow) -> HashSet<String> {
    let ways = diagram(workflow).transitions.into_iter();
    ways.filter_map(|way| way.exit).collect()
}

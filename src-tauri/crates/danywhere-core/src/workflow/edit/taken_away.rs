//! Taking boxes away (user, 2026-12-27): every box goes, in any order, the
//! last of a branch too, whose state then has no way back to rest. The
//! workflow runs all the same: the picture warns at such a state, and "Back
//! to Rest" in the tray's menu leads out of it, out of a recording Escape.
//!
//! So a change that only takes away, or that brings an earlier state back, is
//! never refused for a way it leaves missing. Everything else keeps the old
//! rule ([`refused_by_the_checks`]): what is added or led elsewhere leaves
//! every state a way to rest, unless it takes that way along itself or only
//! begins a new state with a key down ([`is_to_be_continued`]).
//!
//! What can never happen any more once a box is gone or changed (the release
//! of a key that is down nowhere there now, the press of one that is down on
//! every way there) goes with it ([`never_again`]), as what only a removed
//! box reached always has, and is told with it: left in the file it would
//! stand in no picture, and come back unasked with a later change. For the same reason one that stood in no picture before (the press
//! of a key that was down there) goes where it would come to stand in one.

use std::collections::{BTreeSet, HashSet};

use super::{check, prune, CheckContext, Edit, Problem, Refused};
use crate::workflow::diagram::diagram;
use crate::workflow::impossible::{impossible, REST_WITH_KEY};
use crate::workflow::keys::same_key;
use crate::workflow::model::{On, Workflow, REST};
use crate::workflow::walk::Walk;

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
    let lenient = along || only_removes(edit) || matches!(edit, Edit::Replace { .. });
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
/// can't happen any more now, or only now could, and what only it reached;
/// their ids. What can't happen the checks say, [`impossible`], and the
/// picture, which shows it no more. The
/// exits the change itself added or changed are never dropped: refusing one
/// is for the checks. An undo takes nothing along.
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
    let left_alone: HashSet<String> = changed
        .exits
        .iter()
        .filter(|exit| workflow.exits.contains(exit))
        .map(|exit| exit.id.clone())
        .collect();
    let had = check(workflow, context);
    let never_before = never(workflow);
    loop {
        let never_now = never(changed);
        let new: Vec<Problem> = check(changed, context)
            .into_iter()
            .filter(|problem| !had.contains(problem))
            .collect();
        let before = changed.exits.len();
        changed.exits.retain(|exit| {
            let lost = new.iter().any(|problem| match problem {
                Problem::ReleaseWithoutPress { exit: id }
                | Problem::TimeWhereNoneRuns { exit: id } => *id == exit.id,
                Problem::Unreachable { circle } => exit.from == *circle || exit.to == *circle,
                _ => false,
            });
            let turned = never_before.contains(&exit.id) != never_now.contains(&exit.id);
            let goes = left_alone.contains(&exit.id) && (lost || turned);
            if goes {
                gone.push(exit.id.clone());
            }
            !goes
        });
        // A key a box has there already isn't taken from that box: the run
        // takes one of the two only, and the checks turn the change down.
        let twice = new
            .iter()
            .any(|one| matches!(one, Problem::KeyTwice { .. }));
        if changed.exits.len() == before && !twice {
            // The run itself says it, where the keys down are too many for
            // the checks to tell apart.
            let unseen = no_longer_shown(workflow, changed);
            changed.exits.retain(|exit| {
                let goes = left_alone.contains(&exit.id) && unseen.contains(&exit.id);
                if goes {
                    gone.push(exit.id.clone());
                }
                !goes
            });
        }
        if changed.exits.len() == before {
            return gone;
        }
        gone.extend(prune(changed));
    }
}

/// The exits of `workflow` whose key can't go down there, or can't be held
/// there once more: rest with a key down is another matter.
fn never(workflow: &Workflow) -> HashSet<String> {
    let found = impossible(workflow).into_iter();
    found
        .filter(|one| one.code != REST_WITH_KEY)
        .map(|one| one.exit)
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

/// The exits the picture of `workflow` shows and that of `changed` doesn't,
/// but for those of a state a command leads to; also those of a state only a
/// command led to and none does now. A press that does nothing no picture
/// shows, and it isn't missing.
fn no_longer_shown(workflow: &Workflow, changed: &Workflow) -> HashSet<String> {
    let now = shown(changed);
    let by_command = states_of_commands(changed);
    let mut missing: HashSet<String> = changed
        .exits
        .iter()
        .filter(|exit| exit.on != On::Command && !by_command.contains(&exit.from))
        .filter(|exit| !now.contains(&exit.id))
        .filter(|exit| exit.from != exit.to || !exit.steps.is_empty())
        .map(|exit| exit.id.clone())
        .collect();
    if !missing.is_empty() {
        let before = shown(workflow);
        let led_there = states_of_commands(workflow);
        let exits = changed.exits.iter();
        let of_commands: HashSet<&str> = exits
            .filter(|exit| led_there.contains(&exit.from))
            .map(|exit| exit.id.as_str())
            .collect();
        missing.retain(|id| before.contains(id) || of_commands.contains(id.as_str()));
    }
    missing
}

/// The exits the picture of `workflow` shows.
fn shown(workflow: &Workflow) -> HashSet<String> {
    let ways = diagram(workflow).transitions.into_iter();
    ways.filter_map(|way| way.exit).collect()
}

/// The states a command from outside leads to, and those behind them: the
/// picture leaves out what no key leads to, and it works all the same.
fn states_of_commands(workflow: &Workflow) -> HashSet<u32> {
    let commands = workflow.exits.iter().filter(|exit| exit.on == On::Command);
    let mut open: Vec<u32> = commands.map(|exit| exit.to).collect();
    let mut found = HashSet::new();
    while let Some(circle) = open.pop() {
        if circle != REST && found.insert(circle) {
            open.extend(workflow.exits_from(circle).map(|exit| exit.to));
        }
    }
    found
}

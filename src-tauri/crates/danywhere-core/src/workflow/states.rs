//! The circles without a recording: rest, and every other one a workflow
//! has between two recordings, where keys mean something else (a key that
//! only switches leads there, or a dictation's last box). Such a circle
//! applies until a box leads out of it; there is no time limit.
//!
//! What starts a recording out of one of them runs under a binding named
//! after its box ([`super::decide::binding_in_state`]), whatever entry of the
//! lists the box is like: the same key may start something else in another
//! circle. How its key then drives the recording is read by playing the
//! workflow ([`starts`]), as `roles` does for the starts at rest.

use std::collections::{HashMap, HashSet};

use super::checks::{phases_of, Phase};
use super::decide::{of_exit_in, Decision};
use super::from_lists::Made;
use super::keys::same_key;
use super::model::{Action, Exit, On, Workflow, REST};
use super::run::{step, Event, Held, Position};
use crate::start_keys::Roles;

/// Long past any hold time.
const LONG_AFTER: u64 = 1 << 40;

/// The circles of `workflow` in which no recording runs, rest among them.
pub fn without_recording(workflow: &Workflow) -> HashSet<u32> {
    phases_of(workflow)
        .into_iter()
        .filter(|(_, phase)| *phase == Phase::Idle)
        .map(|(circle, _)| circle)
        .chain([REST])
        .collect()
}

/// Whether `workflow` has another circle without a recording than rest in
/// which keys mean something of their own. One that only waits for the
/// release of the keys an end left down is none: it is on the way to rest, a
/// person neither goes there nor stays, and the workflow of the lists alone
/// has such circles once it is complete.
pub fn has_states(workflow: &Workflow) -> bool {
    let waits = super::complete::changing::waits(workflow);
    let mut idle = without_recording(workflow).into_iter();
    idle.any(|circle| circle != REST && !waits.contains(&circle))
}

/// How the key of a start drives the recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drives {
    /// Its release does nothing to the recording, however long it was down.
    Tapped,
    /// Let go of before the hold time the recording is gone or over, after
    /// it too: the key holds it.
    Held,
    /// The release after the hold time ends it, a tap leaves it running.
    Either,
}

/// How the key of every start drives its recording that `roles` says
/// nothing of, by the binding the recording runs under: the starts out of
/// the circles `idle` other than rest, and those at rest whose key is no
/// start or hold shortcut there.
pub(super) fn starts(
    made: &Made,
    idle: &HashSet<u32>,
    roles: &HashMap<String, Roles>,
) -> HashMap<String, Drives> {
    let workflow = &made.workflow;
    let is_idle = |circle: u32| idle.contains(&circle);
    let mut found = HashMap::new();
    for exit in workflow.exits.iter().filter(|exit| is_idle(exit.from)) {
        let Ok(decided) = of_exit_in(made, exit, &is_idle) else {
            continue;
        };
        let binding_id = match decided.first() {
            Some(Decision::Start { binding_id } | Decision::StartSecret { binding_id }) => {
                binding_id
            }
            Some(Decision::StartInstruction { binding_id }) if exit.from != REST => binding_id,
            _ => continue,
        };
        let known = |roles: &Roles| roles.start.is_some() || roles.hold.is_some();
        if exit.from == REST && roles.get(binding_id).is_some_and(known) {
            continue;
        }
        found.insert(binding_id.clone(), drives(workflow, idle, exit));
    }
    found
}

/// Whether the key of the press `exit` is still down while the recording it
/// starts runs: its circle waits for the key's release, or its time, or only a
/// press of that key leads there. A circle whose release a person took away is
/// one of the latter. That of a start shortcut that only starts is neither: the
/// commands from outside lead there too.
///
/// Its modifiers then count beside the other keys of the recording
/// (`registration::holding_modifiers`), whatever its release does: one that
/// only leads on, or that has no box any more, ends nothing ([`Drives::Tapped`]),
/// and the key is down all the same until then.
pub(super) fn stays_down(workflow: &Workflow, exit: &Exit) -> bool {
    let Some(keys) = exit.keys.as_deref() else {
        return false;
    };
    let of_it = |other: &Exit| {
        let named = other.keys.as_deref();
        named.is_some_and(|other| same_key(other, keys))
    };
    let mut into = workflow
        .exits
        .iter()
        .filter(|other| other.to == exit.to && other.from != exit.to);
    exit.steps
        .iter()
        .any(|step| step.action == Action::StartSecret)
        || workflow
            .exits_from(exit.to)
            .any(|next| matches!(next.on, On::Release | On::Time) && of_it(next))
        || into.all(|other| other.on == On::Press && of_it(other))
}

/// How the key of `exit`, which starts a recording out of one of the
/// circles `idle`, drives it: one that doesn't stay down ([`stays_down`])
/// drives nothing, of any other its release is played.
pub fn drives(workflow: &Workflow, idle: &HashSet<u32>, exit: &Exit) -> Drives {
    if exit.on == On::Press && !stays_down(workflow, exit) {
        return Drives::Tapped;
    }
    played(workflow, idle, exit)
}

/// What the release of the key of `exit` does, let go of at once and long
/// after the hold time.
pub(super) fn played(workflow: &Workflow, idle: &HashSet<u32>, exit: &Exit) -> Drives {
    let keys = exit.keys.as_deref().unwrap_or_default();
    let runs_on = |passed: bool, now: u64| {
        let down = Position {
            circle: exit.to,
            held: vec![Held {
                passed,
                ..Held::new(keys, 0)
            }],
        };
        let after = step(workflow, &down, Event::Release(keys), now).position;
        !idle.contains(&after.circle)
    };
    match exit.on {
        On::Press => match (runs_on(false, 0), runs_on(false, LONG_AFTER)) {
            (true, true) => Drives::Tapped,
            (false, _) => Drives::Held,
            (true, false) => Drives::Either,
        },
        On::Time if !runs_on(true, LONG_AFTER) => Drives::Either,
        _ => Drives::Tapped,
    }
}

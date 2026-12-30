//! What a press of a registered start or hold binding is in the workflow
//! of the profile that applies now, in the coordinator's terms
//! (`start_keys::Roles`): whether a tap of it keeps a recording running
//! (a start shortcut), which hold shortcut's end its release after the
//! hold time takes (a hold shortcut), which end shortcut its press during
//! a recording is, and which instruction shortcut it cuts to. The
//! coordinator asks it for every press of a key
//! (`EffectRunner::roles`), so what a key does in a recording is the
//! workflow's; the run around it (the grace of a release, the debounce,
//! the presses remembered while a dictation is at work, Escape) stays the
//! coordinator's.
//!
//! It is read by playing the workflow ([`run::step`](super::run::step)):
//! the binding's exit at rest names its combination, a tap and a hold of
//! it from rest say whether it starts and holds, and the exits a press of
//! that combination takes in a recording say its end and its instruction,
//! by the entry of the lists each stands for ([`Made::origins`]).
//!
//! A key a person added on the page to record while it is held has no hold
//! shortcut's end: its release takes the exit drawn for it, whatever that
//! ends as, and it holds under its own binding ([`records_while_held`]).
//!
//! A box may be gone that a key's entry of the lists has: a hold shortcut
//! whose release after the hold time a person took away starts all the
//! same, and its recording runs on once the key is let go of
//! ([`outlives_its_hold`]). So every key whose press starts a recording is
//! a start or a hold shortcut here, under its own binding where no entry
//! says it, and one whose release does something in any circle its
//! recording comes to while it is down holds it.
//!
//! A combination that cuts to an instruction has no end of its own in a
//! recording: the coordinator takes the cut first, and during the
//! instruction such a press means nothing, so its end is never asked.
//!
//! A workflow with an error never runs ([`Kept::runs`]): then the lists
//! say it (`start_keys::roles_in`), as before there were workflows.

use std::collections::{HashMap, HashSet};

use super::checks::{phase_after, phase_after_all, phases_of, Phase};
use super::from_lists::{Made, Origin};
use super::kept::Kept;
use super::keys::same_key;
use super::model::{Action, On, Workflow, REST};
use super::run::{step, Event, Position};
use crate::end_keys::EndChoice;
use crate::settings::AppSettings;
use crate::start_keys::Roles;

/// Long past any hold time.
const LONG_AFTER: u64 = 1 << 40;

/// What a press of `binding_id` is in `made`; nothing where no exit at rest
/// starts a recording under it (the profile changed since it was
/// registered). `way_out` is the app's to fill in.
pub fn roles_of(made: &Made, binding_id: &str) -> Roles {
    let workflow = &made.workflow;
    let starts_here = |id: &String| {
        matches!(
            made.origins.get(id),
            Some(Origin::Starts { binding_id: of }) if of == binding_id
        )
    };
    let Some(combo) = workflow
        .exits_from(REST)
        .filter(|exit| exit.on == On::Press)
        .find(|exit| starts_here(&exit.id))
        .and_then(|exit| exit.keys.clone())
    else {
        return Roles::default();
    };
    let pressed = step(workflow, &Position::rest(), Event::Press(&combo), 0);
    // A tap: let go of at once, the recording runs on, locked.
    let tapped = step(workflow, &pressed.position, Event::Release(&combo), 0);
    // A start of the lists names its entry; one added at rest, which runs
    // under a binding of its own (`decide::binding_of_exit`), names that.
    let own = binding_id.starts_with(&super::decide::binding_of_exit(""));
    // A tap that leads back to a circle without a recording, rest or
    // another, leaves none running.
    let begun = phase_after_all(&pressed.taken, Phase::Idle);
    let records = begun != Phase::Idle;
    let runs_on = phase_after_all(&tapped.taken, begun) != Phase::Idle;
    let start = (records && runs_on).then(|| {
        crate::start_keys::start_id_of(binding_id)
            .unwrap_or(binding_id)
            .to_string()
    });
    // A hold: let go of long after the hold time, it ends as a hold
    // shortcut's release.
    let held = step(
        workflow,
        &pressed.position,
        Event::Release(&combo),
        LONG_AFTER,
    );
    let hold = held
        .taken
        .iter()
        .find_map(|exit| match made.origins.get(&exit.id) {
            Some(Origin::Ends(EndChoice::Held(id))) => Some(id.clone()),
            _ => None,
        })
        .or_else(|| {
            (own && records_while_held(&pressed.taken, &tapped.taken, &held.taken))
                .then(|| binding_id.to_string())
        })
        .or_else(|| {
            if !records {
                return None;
            }
            let releases = releases_while_down(workflow, (pressed.position.circle, begun), &combo);
            // Its release means nothing to the recording: a start alone.
            if start.is_some() && releases.is_empty() {
                return None;
            }
            let of_an_entry = releases
                .iter()
                .find_map(|exit| match made.origins.get(&exit.id) {
                    Some(Origin::Ends(EndChoice::Held(id))) => Some(id.as_str()),
                    _ => None,
                })
                .or_else(|| crate::start_keys::hold_id_of(binding_id));
            Some(of_an_entry.unwrap_or(binding_id).to_string())
        });
    let phases = phases_of(workflow);
    let in_a_recording = |exit: &&super::Exit| {
        phases.records(exit.from)
            && exit.on == On::Press
            && exit
                .keys
                .as_deref()
                .is_some_and(|keys| crate::key_sides::identical_press(keys, &combo))
    };
    let instruction = workflow
        .exits
        .iter()
        .filter(in_a_recording)
        .find_map(|exit| match made.origins.get(&exit.id) {
            Some(Origin::Instructs { id }) => Some(id.clone()),
            _ => None,
        });
    let end = workflow
        .exits
        .iter()
        .filter(in_a_recording)
        .find_map(|exit| match made.origins.get(&exit.id) {
            Some(Origin::Ends(EndChoice::Key(id))) => Some(id.clone()),
            _ => None,
        })
        .filter(|_| instruction.is_none());
    Roles {
        start,
        hold,
        end,
        instruction,
        way_out: false,
    }
}

/// The exits a release of `combo` takes in the circles of a recording that
/// are come to from the one it is in while it stays down.
fn releases_while_down<'w>(
    workflow: &'w Workflow,
    recording: (u32, Phase),
    combo: &str,
) -> Vec<&'w super::Exit> {
    let (mut seen, mut open) = (HashSet::from([recording]), vec![recording]);
    let mut releases = Vec::new();
    while let Some((nr, phase)) = open.pop() {
        for exit in workflow.exits_from(nr) {
            let next = (exit.to, phase_after(exit, phase));
            let named = exit.keys.as_deref();
            let of_it = named.is_some_and(|keys| same_key(keys, combo));
            if of_it && exit.on == On::Release {
                releases.push(exit);
            // While it is down no other combination of its main key goes down.
            } else if !(of_it && exit.on == On::Press)
                && next.1 != Phase::Idle
                && seen.insert(next)
            {
                open.push(next);
            }
        }
    }
    releases
}

/// Whether the recording a press of `binding_id` at rest starts in `made`
/// runs on once its key is let go of after the hold time, although the key
/// counts as one that holds it ([`Roles::hold`]): the box for that release is
/// gone. The run decides it itself where it is in step; this is for a press
/// remembered while the dictation before it was at work.
pub fn outlives_its_hold(made: &Made, roles: &Roles, binding_id: &str) -> bool {
    let workflow = &made.workflow;
    let starts = Origin::Starts {
        binding_id: binding_id.to_string(),
    };
    let Some(combo) = workflow
        .exits_from(REST)
        .filter(|exit| exit.on == On::Press && made.origins.get(&exit.id) == Some(&starts))
        .find_map(|exit| exit.keys.as_deref())
        .filter(|_| roles.hold.is_some())
    else {
        return false;
    };
    let pressed = step(workflow, &Position::rest(), Event::Press(combo), 0);
    let release = Event::Release(combo);
    let held = step(workflow, &pressed.position, release, LONG_AFTER);
    let begun = phase_after_all(&pressed.taken, Phase::Idle);
    begun != Phase::Idle && phase_after_all(&held.taken, begun) != Phase::Idle
}

/// How the recording of `binding_id`, a key added at rest that records while
/// it is held ([`Roles::hold`] is its own binding), ends once it is let go
/// of after its hold time: as the exit drawn for it says. The run decides it
/// itself where it is in step; this is for a press remembered while the
/// dictation before it was at work, which starts outside the run.
pub fn own_hold_end(made: &Made, binding_id: &str) -> Option<EndChoice> {
    if !super::decide::is_exit_binding(binding_id) {
        return None;
    }
    let workflow = &made.workflow;
    let starts = Origin::Starts {
        binding_id: binding_id.to_string(),
    };
    let combo = workflow
        .exits_from(REST)
        .filter(|exit| exit.on == On::Press)
        .find(|exit| made.origins.get(&exit.id) == Some(&starts))
        .and_then(|exit| exit.keys.as_deref())?;
    let pressed = step(workflow, &Position::rest(), Event::Press(combo), 0);
    let release = Event::Release(combo);
    let held = step(workflow, &pressed.position, release, LONG_AFTER);
    held.taken
        .iter()
        .find_map(|exit| match made.origins.get(&exit.id) {
            Some(Origin::Ends(end)) => Some(end.clone()),
            _ => None,
        })
}

/// Whether a key added at rest records while it is held: its press starts a
/// recording, and letting go of it, soon or after its hold time, ends or
/// discards that. No hold shortcut of the lists names its release then
/// ([`Roles::hold`] is its own binding); how the recording ends is the
/// run's to decide.
fn records_while_held(
    pressed: &[&super::Exit],
    tapped: &[&super::Exit],
    held: &[&super::Exit],
) -> bool {
    let has = |exits: &[&super::Exit], actions: &[Action]| {
        exits
            .iter()
            .flat_map(|exit| &exit.steps)
            .any(|step| actions.contains(&step.action))
    };
    let over = [Action::StopRecording, Action::DiscardRecording];
    has(pressed, &[Action::StartRecording]) && (has(tapped, &over) || has(held, &over))
}

/// [`roles_of`] for every binding an exit at rest starts a recording under
/// in `made`, by the binding's id: worked out with the workflow
/// ([`super::make`]), at a change of the settings, never at a press.
pub fn all(made: &Made) -> HashMap<String, Roles> {
    made.workflow
        .exits_from(REST)
        .filter(|exit| exit.on == On::Press)
        .filter_map(|exit| match made.origins.get(&exit.id) {
            Some(Origin::Starts { binding_id }) => Some(binding_id.clone()),
            _ => None,
        })
        .map(|binding_id| {
            let roles = roles_of(made, &binding_id);
            (binding_id, roles)
        })
        .collect()
}

/// What a press of `binding_id` is in `kept`, the workflow of `now` (the
/// settings the keys follow now): the workflow's, as worked out with it
/// ([`Kept::roles`]), where it runs, else the lists'.
pub fn roles(kept: &Kept, now: &AppSettings, binding_id: &str) -> Roles {
    if kept.runs {
        return kept.roles.get(binding_id).cloned().unwrap_or_default();
    }
    crate::start_keys::roles_in(now, binding_id)
}

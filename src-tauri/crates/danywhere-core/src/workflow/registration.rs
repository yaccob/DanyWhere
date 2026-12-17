//! Which combinations the system has to register for a workflow, worked
//! out of it: no part of the workflow nor of its file. A workflow names a
//! key once (⇥), whatever modifiers are down when it is pressed (user,
//! 2026-12-16, 12:58: "eigentlich nur ‚Tab drücken', weil Control ja noch
//! immer gehalten wird"); the system needs each combination it reports.
//!
//! As `shortcut::profile_sync` registers today's lists:
//! - at rest the keys rest's exits press, each as `key_combo::registration`
//!   says for a start or a hold shortcut (a hold shortcut: rest's exit leads
//!   where the key's release discards, or starts secretly);
//! - during a recording, besides those, every other key its circles press,
//!   but not on Linux, where nothing is registered during a recording; a
//!   start or hold shortcut that isn't registered here isn't registered
//!   during a recording either (where an end shortcut has its very
//!   combination, today registers the end there; the workflow's exit is
//!   the start or hold shortcut's, whose press ends with that end's values
//!   all the same, `start_keys::roles_for`);
//! - and there, too, a key that goes on to the instruction with the
//!   modifiers of every key that holds a recording added, where no other
//!   registration has that combination already
//!   (`instruction_keys::bindings_while_holding_on`).
//!
//! A press exit whose key isn't registered on this system stays in the
//! workflow, since a profile goes from one computer to another; the checks
//! say so ([`super::Problem::NotOnThisSystem`]).

use super::keys::{kinds, readable, same_key, with_held_modifiers as is_with};
use super::model::{Action, Exit, On, Workflow, OTHER_KEY, REST};
use crate::append_text::KeyPlatform;
use crate::key_combo::registration::key_registration;
use crate::key_combo::{Hotkey, Modifiers};
use crate::settings::KeyboardImplementation;

/// One combination the system registers in a circle, and the exit its press
/// takes there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registration {
    pub combo: String,
    pub exit: String,
}

/// Whether rest's `exit` presses a key that holds the recording it starts:
/// its circle waits for the key's release, or its time.
fn holds(workflow: &Workflow, exit: &Exit) -> bool {
    let Some(keys) = exit.keys.as_deref() else {
        return false;
    };
    exit.steps
        .iter()
        .any(|step| step.action == Action::StartSecret)
        || workflow.exits_from(exit.to).any(|next| {
            matches!(next.on, On::Release | On::Time)
                && next
                    .keys
                    .as_deref()
                    .is_some_and(|other| same_key(other, keys))
        })
}

/// Whether rest's press `exit` is registered on `platform` with `library`,
/// as a start shortcut, or as a hold shortcut where the release of its key
/// discards the recording or the recording starts secretly.
fn registers_at_rest(
    workflow: &Workflow,
    exit: &Exit,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> bool {
    let Some(keys) = exit.keys.as_deref().filter(|keys| *keys != OTHER_KEY) else {
        return false;
    };
    if library == KeyboardImplementation::None {
        return false;
    }
    let secret = exit
        .steps
        .iter()
        .any(|step| step.action == Action::StartSecret);
    let discards = workflow.exits_from(exit.to).any(|next| {
        next.on == On::Release
            && next
                .keys
                .as_deref()
                .is_some_and(|other| same_key(other, keys))
            && next
                .steps
                .iter()
                .any(|step| step.action == Action::DiscardRecording)
    });
    let id = if secret || discards {
        crate::start_keys::hold_binding_id("workflow")
    } else {
        crate::start_keys::start_binding_id("workflow")
    };
    key_registration(&id, keys, platform, library).registers()
}

/// The modifiers of every key that holds a recording, as rest's exits
/// press it.
fn holding_modifiers(workflow: &Workflow) -> Vec<Modifiers> {
    let mut added: Vec<Modifiers> = Vec::new();
    for exit in workflow.exits_from(REST) {
        if exit.on != On::Press || !holds(workflow, exit) {
            continue;
        }
        let Some(hotkey) = exit
            .keys
            .as_deref()
            .and_then(|keys| keys.trim().parse::<Hotkey>().ok())
        else {
            continue;
        };
        if !hotkey.modifiers.is_empty() && !added.contains(&hotkey.modifiers) {
            added.push(hotkey.modifiers);
        }
    }
    added
}

/// The keys that go on to the instruction somewhere in `workflow`.
fn instruction_keys(workflow: &Workflow) -> Vec<&str> {
    workflow
        .exits
        .iter()
        .filter(|exit| {
            exit.on == On::Press
                && exit
                    .steps
                    .iter()
                    .any(|step| step.action == Action::StartInstruction)
        })
        .filter_map(|exit| exit.keys.as_deref())
        .collect()
}

/// The exit of `circle`, outside rest, a press of `pressed` takes as a key
/// that goes on to the instruction with a held key's modifiers added.
pub(super) fn with_held_modifiers<'w>(
    workflow: &'w Workflow,
    circle: u32,
    pressed: &str,
) -> Option<&'w Exit> {
    let added: Vec<u8> = holding_modifiers(workflow).into_iter().map(kinds).collect();
    let instruction = instruction_keys(workflow);
    workflow.exits_from(circle).find(|exit| {
        exit.on == On::Press
            && exit.keys.as_deref().is_some_and(|keys| {
                instruction
                    .iter()
                    .any(|key| crate::key_sides::identical_press(key, keys))
                    && is_with(keys, pressed, &added)
            })
    })
}

/// Whether the press `exit` of a circle other than rest is registered: a
/// key rest presses (a start or hold shortcut) as rest registers it; any
/// other on every system but Linux, with a keyboard library.
fn registers_in_recording(
    workflow: &Workflow,
    exit: &Exit,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> bool {
    let Some(keys) = exit.keys.as_deref().filter(|keys| *keys != OTHER_KEY) else {
        return false;
    };
    if library == KeyboardImplementation::None || !readable(keys) {
        return false;
    }
    let mut at_rest = workflow.exits_from(REST).filter(|rest| {
        rest.on == On::Press
            && rest
                .keys
                .as_deref()
                .is_some_and(|other| crate::key_sides::identical_press(other, keys))
    });
    match at_rest.next() {
        Some(rest) => registers_at_rest(workflow, rest, platform, library),
        None => platform != KeyPlatform::Linux,
    }
}

/// Whether the press `exit` is registered on `platform` with `library`.
pub(super) fn registers(
    workflow: &Workflow,
    exit: &Exit,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> bool {
    if exit.from == REST {
        registers_at_rest(workflow, exit, platform, library)
    } else {
        registers_in_recording(workflow, exit, platform, library)
    }
}

/// The combinations to register in `circle` of `workflow` on `platform`
/// with `library`, with the exit each press takes: its press exits that are
/// registered here, then, in a recording, the keys that go on to the
/// instruction with each holding key's modifiers.
pub fn registered_in(
    workflow: &Workflow,
    circle: u32,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<Registration> {
    let mut registered: Vec<Registration> = workflow
        .exits_from(circle)
        .filter(|exit| exit.on == On::Press && registers(workflow, exit, platform, library))
        .map(|exit| Registration {
            combo: exit.keys.clone().unwrap_or_default(),
            exit: exit.id.clone(),
        })
        .collect();
    if circle == REST || platform == KeyPlatform::Linux || library == KeyboardImplementation::None {
        return registered;
    }
    let added = holding_modifiers(workflow);
    let instruction = instruction_keys(workflow);
    for exit in workflow.exits_from(circle) {
        let Some(keys) = exit.keys.as_deref() else {
            continue;
        };
        let is_instruction = exit.on == On::Press
            && instruction
                .iter()
                .any(|key| crate::key_sides::identical_press(key, keys));
        let Ok(own) = keys.trim().parse::<Hotkey>() else {
            continue;
        };
        if !is_instruction || own.key.is_none() {
            continue;
        }
        for modifiers in &added {
            let combo = crate::key_sides::recorded_string(
                Hotkey {
                    modifiers: own.modifiers | *modifiers,
                    key: own.key,
                },
                platform,
            );
            let taken = crate::key_sides::identical_press(keys, &combo)
                || registered
                    .iter()
                    .any(|other| crate::key_sides::same_press(&other.combo, &combo));
            if !taken {
                registered.push(Registration {
                    combo,
                    exit: exit.id.clone(),
                });
            }
        }
    }
    registered
}

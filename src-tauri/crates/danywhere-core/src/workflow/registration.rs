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
//!   start or hold shortcut that isn't registered here is registered during
//!   a recording only where its press there ends the recording or goes on to
//!   the instruction: as the end or instruction key with its very
//!   combination, which today registers then (the user's decision A239, 1;
//!   the workflow's exit is the start or hold shortcut's, whose press ends
//!   with that end's values, `start_keys::roles_for`);
//! - and there, too, a key that goes on to the instruction with the
//!   modifiers of every key that holds a recording added, where no other
//!   registration has that combination already
//!   (`instruction_keys::bindings_while_holding_on`).
//!
//! A combination the keyboard library refuses ([`library_takes`]: Tauri's
//! plugin takes no side of a modifier, no Fn, no modifiers alone) counts as
//! not registered, as today (A239, 3); `shortcut::profile_sync` still asks
//! the library for it ([`recording_bindings`]), which refuses it and says
//! so, as for any binding.
//!
//! A press exit whose key isn't registered on this system stays in the
//! workflow, since a profile goes from one computer to another; the checks
//! say so ([`super::Problem::NotOnThisSystem`]).

use super::keys::{kinds, readable, same_key, with_held_modifiers as is_with};
use super::model::{Action, Exit, On, Workflow, OTHER_KEY, REST};
use crate::append_text::KeyPlatform;
use crate::key_combo::registration::key_registration;
use crate::key_combo::{Hotkey, Modifiers};
use crate::key_sides::identical_press;
use crate::profiles::ProfileValues;
use crate::settings::{KeyboardImplementation, ShortcutBinding};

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
        // A start or hold shortcut this system doesn't register whose
        // press ends the recording or goes on to the instruction here, as
        // an end or instruction key with its combination: registered
        // during the recording as that key, as today (A239, 1).
        Some(rest) if !registers_at_rest(workflow, rest, platform, library) => {
            platform != KeyPlatform::Linux && !exit.steps.is_empty()
        }
        Some(_) => true,
        None => platform != KeyPlatform::Linux,
    }
}

/// Whether the press `exit` is asked of `library` on `platform`, whether
/// the library then takes it or not.
fn asks(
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

/// Whether the press `exit` is registered on `platform` with `library`:
/// asked of the library, which takes it ([`library_takes`]; a combination
/// it refuses counts as not registered, as today, A239, 3).
pub(super) fn registers(
    workflow: &Workflow,
    exit: &Exit,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> bool {
    asks(workflow, exit, platform, library)
        && exit
            .keys
            .as_deref()
            .is_some_and(|keys| library_takes(keys, library))
}

/// The combinations to register in `circle` of `workflow` on `platform`
/// with `library`, with the exit each press takes: its press exits that are
/// registered here, then, in a recording, the keys that go on to the
/// instruction with each holding key's modifiers; none the library refuses.
pub fn registered_in(
    workflow: &Workflow,
    circle: u32,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<Registration> {
    asked_in(workflow, circle, platform, library)
        .into_iter()
        .filter(|registered| library_takes(&registered.combo, library))
        .collect()
}

/// The combinations asked of the keyboard library in `circle`, with the
/// exit each press takes there.
fn asked_in(
    workflow: &Workflow,
    circle: u32,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<Registration> {
    let mut registered: Vec<Registration> = workflow
        .exits_from(circle)
        .filter(|exit| exit.on == On::Press && asks(workflow, exit, platform, library))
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

/// Whether `library` takes `combination` at all: Tauri's plugin by its
/// rule (a main key, no Fn, no side of a modifier), handy-keys what
/// parses (`shortcut::tauri_impl::register_shortcut`,
/// `handy_keys::do_register`); no library takes none.
pub fn library_takes(combination: &str, library: KeyboardImplementation) -> bool {
    match library {
        KeyboardImplementation::Tauri => {
            crate::key_combo::rules::check_for_tauri(combination).is_ok()
        }
        KeyboardImplementation::HandyKeys => {
            crate::key_combo::rules::check_for_handy_keys(combination).is_ok()
        }
        KeyboardImplementation::None => false,
    }
}

/// The bindings of the lists of `values` that can end a recording or go
/// on to its instruction, in the order [`recording_bindings`] names them,
/// each combination once; none on Linux. What `shortcut::profile_sync`
/// registers during a recording where the workflow has an error and so
/// doesn't run: the keys as the lists have them, so that none is dead.
pub fn list_bindings(values: &ProfileValues, platform: KeyPlatform) -> Vec<ShortcutBinding> {
    if platform == KeyPlatform::Linux {
        return Vec::new();
    }
    let mut bindings: Vec<ShortcutBinding> = Vec::new();
    for binding in named_bindings(values, platform) {
        let combo = &binding.current_binding;
        if bindings
            .iter()
            .all(|other| !crate::key_sides::same_press(&other.current_binding, combo))
        {
            bindings.push(binding);
        }
    }
    bindings
}

/// The bindings of the lists of `values` that can be registered during a
/// recording: the ends, the instruction keys while the profile takes them
/// (`instruction_keys::taken`), and those with each hold shortcut's
/// modifiers.
fn named_bindings(values: &ProfileValues, platform: KeyPlatform) -> Vec<ShortcutBinding> {
    let instruction_keys: &[crate::end_keys::EndKey] = if values.post_process_mode.allows() {
        &values.instruction_keys
    } else {
        &[]
    };
    let mut named = crate::end_keys::bindings_to_register(&values.end_keys);
    named.extend(crate::instruction_keys::bindings_to_register(
        instruction_keys,
    ));
    named.extend(crate::instruction_keys::bindings_while_holding_on(
        instruction_keys,
        &values.hold_keys,
        platform,
    ));
    named
}

/// Every combination a circle of a recording registers in `workflow` that
/// rest doesn't, each once, in the order of the circles.
fn asked_during(
    workflow: &Workflow,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<String> {
    let at_rest = asked_in(workflow, REST, platform, library);
    let mut combos: Vec<String> = Vec::new();
    for circle in workflow.circle_numbers() {
        if circle == REST {
            continue;
        }
        for registered in asked_in(workflow, circle, platform, library) {
            let new = |combo: &String| !identical_press(combo, &registered.combo);
            if at_rest.iter().all(|rest| new(&rest.combo)) && combos.iter().all(new) {
                combos.push(registered.combo);
            }
        }
    }
    combos
}

/// The bindings `shortcut::profile_sync` asks the keyboard library for
/// during a recording, besides the start and hold shortcuts it registers
/// all along: every combination a circle of a recording registers in
/// `workflow` that rest doesn't, under the binding of the lists of
/// `values` that has it (an end, an instruction key, an instruction key
/// with a hold shortcut's modifiers, in that order, each combination
/// once), also where the library then refuses it, so that the backend
/// says so as it does for any binding. The lists name the bindings; which
/// combinations are registered is the workflow's.
pub fn recording_bindings(
    values: &ProfileValues,
    workflow: &Workflow,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<ShortcutBinding> {
    let combos = asked_during(workflow, platform, library);
    let mut bindings: Vec<ShortcutBinding> = Vec::new();
    for binding in named_bindings(values, platform) {
        let combo = &binding.current_binding;
        let wanted = combos.iter().any(|other| identical_press(other, combo));
        let taken = bindings
            .iter()
            .any(|other| crate::key_sides::same_press(&other.current_binding, combo));
        if wanted && !taken {
            bindings.push(binding);
        }
    }
    bindings
}

/// [`recording_bindings`] for the workflow `made` that runs, a person's
/// changed one too (W10): an end or instruction key whose exit the person
/// moved to another key is asked for under its own binding with the key
/// the workflow gives it, also one no list has; the run takes its press
/// by the entry it stands for (`Follow::entry_key`).
pub fn recording_bindings_of(
    values: &ProfileValues,
    made: &super::Made,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<ShortcutBinding> {
    let mut bindings = recording_bindings(values, &made.workflow, platform, library);
    let named = named_bindings(values, platform);
    for combo in asked_during(&made.workflow, platform, library) {
        let covered = bindings
            .iter()
            .any(|binding| crate::key_sides::same_press(&binding.current_binding, &combo));
        if covered {
            continue;
        }
        // The entry the exit pressed with it in a recording stands for.
        let id = made
            .workflow
            .exits
            .iter()
            .filter(|exit| exit.from != REST && exit.on == On::Press)
            .filter(|exit| {
                exit.keys
                    .as_deref()
                    .is_some_and(|keys| identical_press(keys, &combo))
            })
            .find_map(|exit| match made.origins.get(&exit.id) {
                Some(super::Origin::Ends(crate::end_keys::EndChoice::Key(id))) => {
                    Some(crate::end_keys::binding_id(id))
                }
                Some(super::Origin::Instructs { id }) => {
                    Some(crate::instruction_keys::binding_id(id))
                }
                _ => None,
            });
        let Some(id) = id else {
            continue;
        };
        if bindings.iter().any(|binding| binding.id == id) {
            continue;
        }
        if let Some(listed) = named.iter().find(|binding| binding.id == id) {
            bindings.push(ShortcutBinding {
                current_binding: combo,
                ..listed.clone()
            });
        }
    }
    bindings
}

/// The start and hold shortcuts registered at rest, `bindings`, with the
/// keys the workflow `made` that runs gives their exits at rest, where a
/// person moved one (W10).
pub fn at_rest_of(bindings: &mut [ShortcutBinding], made: &super::Made) {
    for exit in made.workflow.exits_from(REST) {
        if exit.on != On::Press {
            continue;
        }
        let (Some(keys), Some(super::Origin::Starts { binding_id })) =
            (exit.keys.as_deref(), made.origins.get(&exit.id))
        else {
            continue;
        };
        if let Some(binding) = bindings
            .iter_mut()
            .find(|binding| &binding.id == binding_id)
        {
            if !identical_press(&binding.current_binding, keys) {
                binding.current_binding = keys.to_string();
            }
        }
    }
}

/// The starts a person added at rest that stand for no entry of the lists
/// (W10): each exit at rest the workflow `made` that runs starts under a
/// binding of its own (`decide::binding_of_exit`), as a binding to
/// register with its exit's keys, at rest and during a recording alike, as
/// a start shortcut of the lists is; each binding once.
pub fn starts_of_their_own(made: &super::Made) -> Vec<ShortcutBinding> {
    let mut bindings: Vec<ShortcutBinding> = Vec::new();
    for exit in made.workflow.exits_from(REST) {
        if exit.on != On::Press {
            continue;
        }
        let (Some(keys), Some(super::Origin::Starts { binding_id })) =
            (exit.keys.as_deref(), made.origins.get(&exit.id))
        else {
            continue;
        };
        if !super::decide::is_exit_binding(binding_id)
            || bindings.iter().any(|binding| &binding.id == binding_id)
        {
            continue;
        }
        bindings.push(ShortcutBinding {
            id: binding_id.clone(),
            name: String::new(),
            description: String::new(),
            default_binding: keys.to_string(),
            current_binding: keys.to_string(),
        });
    }
    bindings
}

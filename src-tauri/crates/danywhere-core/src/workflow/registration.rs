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
//! That is a workflow by itself ([`registered_in`]), and what the lists'
//! own workflow registers. The app registers the bindings of the lists the
//! exits stand for ([`registered_now`]), and a person may take an exit away
//! or move it: so what comes to DanyWhere is one answer for the app and for
//! the picture, worked out from the workflow that runs with what its exits
//! stand for:
//! - all along, the start and hold shortcuts that have an exit at rest, with
//!   its key ([`at_rest_of`]);
//! - while a recording shows, every other key its circles press, under the
//!   end or instruction key it stands for ([`recording_bindings_of`]), also
//!   one that was a start or hold shortcut's until its exit at rest went,
//!   and each further key for one end or instruction key under a binding of
//!   its box.
//!
//! A press exit whose key doesn't come to DanyWhere on this system
//! ([`heard`]) stays in the workflow, since a profile goes from one computer
//! to another; the checks say so ([`super::Problem::NotOnThisSystem`]), and
//! the picture draws it grey.

use std::collections::{BTreeMap, HashSet};

pub mod by_state;

use super::kept::Kept;
use super::keys::{kinds, readable, same_key, with_held_modifiers as is_with};
use super::model::{Action, Exit, On, Step, Workflow, OTHER_KEY, REST};
use super::states::stays_down;
use crate::append_text::KeyPlatform;
use crate::end_keys::EndChoice;
use crate::key_combo::registration::key_registration;
use crate::key_combo::{Hotkey, Key, Modifiers};
use crate::key_sides::identical_press;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, KeyboardImplementation, ShortcutBinding};

/// One combination the system registers in a circle, and the exit its press
/// takes there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registration {
    pub combo: String,
    pub exit: String,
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

/// The modifiers of every key that holds a recording, wherever its press starts
/// one: at rest, in another circle without a recording, or in place of a secret
/// one; a key that only switches to a state, however long that lasts, holds
/// none. Whether a key holds one says [`stays_down`], not what its release does
/// ([`super::states::drives`]).
///
/// Which of them an instruction's key comes with is said by the lists too
/// ([`holding_in_lists`]).
pub(super) fn holding_modifiers(workflow: &Workflow) -> Vec<Modifiers> {
    #[cfg(test)]
    tests::HOLDING_READ.set(tests::HOLDING_READ.get() + 1);
    let idle = super::without_recording(workflow);
    let mut added: Vec<Modifiers> = Vec::new();
    for exit in workflow.exits.iter().filter(|exit| exit.on == On::Press) {
        let anew = |step: &Step| {
            let action = &step.action;
            matches!(action, Action::StartRecording | Action::StartSecret)
        };
        let starts = idle.contains(&exit.from) || exit.steps.iter().any(anew);
        let starts = starts && !idle.contains(&exit.to);
        if !starts || !stays_down(workflow, exit) {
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

/// Those of [`holding_modifiers`] that a hold shortcut of `values` has too: with
/// no others is an instruction's key registered
/// (`instruction_keys::bindings_while_holding_on`, [`listed`]). Beside any other
/// start a person drew, ⌥F8 say, ⌥⇥ is the app's in front, as every key that
/// does nothing (the user's decision, 2026-12-29). The workflow alone can't say
/// it: one whose start at rest was taken away is the same as one drawn like that.
pub(super) fn holding_in_lists(
    workflow: &Workflow,
    values: &ProfileValues,
    platform: KeyPlatform,
) -> Vec<Modifiers> {
    let listed = crate::instruction_keys::held_modifiers(&values.hold_keys);
    let with_a_key = |modifiers: &Modifiers| {
        let key = Some(Key::Tab);
        let modifiers = *modifiers;
        crate::key_sides::recorded_string(Hotkey { modifiers, key }, platform)
    };
    let listed: Vec<String> = listed.iter().map(with_a_key).collect();
    let mut holding = holding_modifiers(workflow);
    holding.retain(|modifiers| {
        let own = with_a_key(modifiers);
        listed.iter().any(|one| identical_press(one, &own))
    });
    holding
}

/// The keys that go on to the instruction somewhere in `workflow`: out of a
/// recording, not one that starts the instruction where none runs, which no
/// key that holds a recording is pressed beside.
fn instruction_keys(workflow: &Workflow) -> Vec<&str> {
    let idle = super::without_recording(workflow);
    workflow
        .exits
        .iter()
        .filter(|exit| {
            exit.on == On::Press
                && !idle.contains(&exit.from)
                && exit
                    .steps
                    .iter()
                    .any(|step| step.action == Action::StartInstruction)
        })
        .filter_map(|exit| exit.keys.as_deref())
        .collect()
}

/// The keys of `workflow`'s press exits that are one of `keys`, however they
/// are written.
fn spelled_as<'w>(workflow: &'w Workflow, keys: &[&str]) -> HashSet<&'w str> {
    let keys: HashSet<&str> = keys.iter().copied().collect();
    let pressed: HashSet<&str> = workflow
        .exits
        .iter()
        .filter(|exit| exit.on == On::Press)
        .filter_map(|exit| exit.keys.as_deref())
        .collect();
    pressed
        .into_iter()
        .filter(|own| keys.iter().any(|key| identical_press(key, own)))
        .collect()
}

/// The keys that go on to the instruction and what may be down beside them,
/// as the whole workflow says it: read once, asked for each press.
#[derive(Debug, Clone)]
pub(super) struct BesideHeld<'w> {
    /// The modifiers of every key that holds a recording.
    modifiers: Vec<Modifiers>,
    /// The same by kind.
    added: Vec<u8>,
    /// The keys of the press exits that are one that goes on to the
    /// instruction, as they are spelled there.
    instruction: HashSet<&'w str>,
    idle: HashSet<u32>,
}

impl<'w> BesideHeld<'w> {
    pub(super) fn of(workflow: &'w Workflow) -> Self {
        let modifiers = holding_modifiers(workflow);
        Self {
            added: modifiers.iter().copied().map(kinds).collect(),
            modifiers,
            instruction: spelled_as(workflow, &instruction_keys(workflow)),
            idle: super::without_recording(workflow),
        }
    }

    /// The exit of `circle`, one of a recording, a press of `pressed` takes
    /// as a key that goes on to the instruction with a held key's modifiers
    /// added.
    pub(super) fn exit(
        &self,
        workflow: &'w Workflow,
        circle: u32,
        pressed: &str,
    ) -> Option<&'w Exit> {
        // Without a recording no key holds one.
        if self.idle.contains(&circle) {
            return None;
        }
        workflow.exits_from(circle).find(|exit| {
            exit.on == On::Press
                && exit.keys.as_deref().is_some_and(|keys| {
                    self.instruction.contains(keys) && is_with(keys, pressed, &self.added)
                })
        })
    }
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
pub(crate) fn registers(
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
    registered_beside(
        workflow,
        &BesideHeld::of(workflow),
        circle,
        platform,
        library,
    )
}

/// [`registered_in`] for a caller that asks about many circles.
pub(super) fn registered_beside(
    workflow: &Workflow,
    held: &BesideHeld,
    circle: u32,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<Registration> {
    asked_in(workflow, held, circle, platform, library)
        .into_iter()
        .filter(|registered| library_takes(&registered.combo, library))
        .collect()
}

/// The combinations asked of the keyboard library in `circle`, with the
/// exit each press takes there.
fn asked_in(
    workflow: &Workflow,
    held: &BesideHeld,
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
    if platform == KeyPlatform::Linux
        || library == KeyboardImplementation::None
        || held.idle.contains(&circle)
    {
        return registered;
    }
    let read = |combo: &str| combo.trim().parse::<Hotkey>().ok();
    let mut hotkeys: Vec<Option<Hotkey>> = registered
        .iter()
        .map(|registered| read(&registered.combo))
        .collect();
    for exit in workflow.exits_from(circle) {
        let Some(keys) = exit.keys.as_deref() else {
            continue;
        };
        let is_instruction = exit.on == On::Press && held.instruction.contains(keys);
        let Ok(own) = keys.trim().parse::<Hotkey>() else {
            continue;
        };
        if !is_instruction || own.key.is_none() {
            continue;
        }
        for modifiers in &held.modifiers {
            let combo = crate::key_sides::recorded_string(
                Hotkey {
                    modifiers: own.modifiers | *modifiers,
                    key: own.key,
                },
                platform,
            );
            // What doesn't read is no combination of `registered`'s.
            let hotkey = read(&combo);
            let taken = crate::key_sides::identical_press(keys, &combo)
                || hotkey.is_some_and(|combo| {
                    hotkeys
                        .iter()
                        .flatten()
                        .any(|other| crate::key_sides::same_hotkey_press(other, &combo))
                });
            if !taken {
                hotkeys.push(hotkey);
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

/// Every combination a circle of a recording that shows registers in
/// `workflow` that isn't registered `at_rest`, each once, in the order of
/// the circles. A circle where only the microphone runs, or nothing, hears
/// what is registered all along.
fn asked_during(
    workflow: &Workflow,
    at_rest: &[String],
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<String> {
    let phases = super::checks::phases_of(workflow);
    let held = BesideHeld::of(workflow);
    let mut combos: Vec<String> = Vec::new();
    for circle in workflow.circle_numbers() {
        if circle == REST || !shows(phases.get(&circle)) {
            continue;
        }
        for registered in asked_in(workflow, &held, circle, platform, library) {
            let new = |combo: &String| !identical_press(combo, &registered.combo);
            if at_rest.iter().all(new) && combos.iter().all(new) {
                combos.push(registered.combo);
            }
        }
    }
    combos
}

/// Whether a circle in `phase` is one of a recording that shows, whose keys
/// are registered besides those of rest; one no way leads to counts as one.
fn shows(phase: Option<&super::Phase>) -> bool {
    !matches!(phase, Some(super::Phase::Idle | super::Phase::Secret))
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
    let at_rest: Vec<String> =
        asked_in(workflow, &BesideHeld::of(workflow), REST, platform, library)
            .into_iter()
            .map(|registered| registered.combo)
            .collect();
    listed(
        values,
        &asked_during(workflow, &at_rest, platform, library),
        platform,
    )
}

/// The bindings of the lists of `values` that have one of `combos`, each
/// combination once.
fn listed(
    values: &ProfileValues,
    combos: &[String],
    platform: KeyPlatform,
) -> Vec<ShortcutBinding> {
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
/// by the entry it stands for (`Follow::entry_key`). Besides which it is
/// asked for goes by what is registered at rest then ([`at_rest_of`]): a
/// start or hold shortcut whose box at rest is gone leaves its combination
/// to the end or instruction key that has it too. A person may draw more
/// boxes for one entry, each on a key of its own: the first takes the
/// entry's binding where the entry's own key has none, each other one a
/// binding of the box (`end_keys::binding_id_of_box`,
/// `instruction_keys::binding_id_of_box`), so that every end drawn ends the
/// recording. None on Linux.
///
/// In a workflow with other circles without a recording than rest their
/// keys come first ([`states_keys_in_recordings`]), and on Linux the keys of
/// the boxes that end a recording follow ([`ends_and_cuts`]), also those that
/// end it once they go up ([`pressed_to_end`]): what is registered there
/// changes with every switch, and a recording begun in such a circle may have
/// no other key that ends it.
pub fn recording_bindings_of(
    values: &ProfileValues,
    made: &super::Made,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<ShortcutBinding> {
    let has_states = super::states::has_states(&made.workflow);
    let mut at_rest: Vec<String> = registered_at_rest(values, made, platform, library)
        .into_iter()
        .map(|binding| binding.current_binding)
        .collect();
    let mut states = if has_states {
        states_keys_in_recordings(values, made, platform, library)
    } else {
        Vec::new()
    };
    states.retain(|binding| {
        at_rest
            .iter()
            .all(|keys| !crate::key_sides::same_press(keys, &binding.current_binding))
    });
    at_rest.extend(states.iter().map(|binding| binding.current_binding.clone()));
    let mut bindings = states;
    let named = named_bindings(values, platform);
    let combos = match platform {
        KeyPlatform::Linux if has_states => ends_and_cuts(made, &at_rest, library),
        KeyPlatform::Linux => return Vec::new(),
        _ => {
            let combos = asked_during(&made.workflow, &at_rest, platform, library);
            bindings.extend(listed(values, &combos, platform));
            combos
        }
    };
    for combo in combos {
        let covered = bindings
            .iter()
            .any(|binding| crate::key_sides::same_press(&binding.current_binding, &combo));
        if covered {
            continue;
        }
        // The entry the exit pressed with it in a recording stands for, and
        // the binding of that box alone.
        let stands_for = made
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
                Some(super::Origin::Ends(end)) => Some((
                    match end {
                        EndChoice::Key(id) => Some(crate::end_keys::binding_id(id)),
                        _ => None,
                    },
                    crate::end_keys::binding_id_of_box(end, &exit.id),
                )),
                Some(super::Origin::Instructs { id }) => Some((
                    Some(crate::instruction_keys::binding_id(id)),
                    crate::instruction_keys::binding_id_of_box(id, &exit.id),
                )),
                _ => None,
            });
        let Some((entry, own)) = stands_for else {
            continue;
        };
        let listed = named.iter().find(|one| Some(&one.id) == entry.as_ref());
        // A profile that never post-processes takes no instruction key.
        if listed.is_none() && crate::instruction_keys::instruction_id_of(&own).is_some() {
            continue;
        }
        let free = |id: &str| bindings.iter().all(|binding| binding.id != id);
        bindings.push(match listed {
            Some(listed) if free(&listed.id) => ShortcutBinding {
                current_binding: combo,
                ..listed.clone()
            },
            _ => ShortcutBinding {
                id: own,
                name: listed.map(|one| one.name.clone()).unwrap_or_default(),
                description: String::new(),
                default_binding: combo.clone(),
                current_binding: combo,
            },
        });
    }
    if platform == KeyPlatform::Linux {
        for pressed in pressed_to_end(made, &at_rest, library) {
            let new = |one: &ShortcutBinding| {
                !crate::key_sides::same_press(&one.current_binding, &pressed.current_binding)
            };
            if bindings.iter().all(new) {
                bindings.push(pressed);
            }
        }
    }
    bindings
}

/// The keys pressed during a recording that shows whose release then ends
/// it, and that aren't registered `at_rest`: each under the
/// binding of the box its press takes ([`super::decide::binding_in_state`]),
/// which stands for no entry of the lists where it only leads on.
fn pressed_to_end(
    made: &super::Made,
    at_rest: &[String],
    library: KeyboardImplementation,
) -> Vec<ShortcutBinding> {
    let phases = super::checks::phases_of(&made.workflow);
    let ending: Vec<&str> = ends(made)
        .filter(|(exit, _)| exit.on == On::Release)
        .map(|(_, keys)| keys)
        .collect();
    let mut bindings: Vec<ShortcutBinding> = Vec::new();
    for exit in &made.workflow.exits {
        let Some(keys) = pressed_with(exit)
            .filter(|_| shows(phases.get(&exit.from)))
            .filter(|_| library != KeyboardImplementation::None)
            .filter(|keys| ending.iter().any(|end| same_key(end, keys)))
        else {
            continue;
        };
        let there = at_rest
            .iter()
            .chain(bindings.iter().map(|one| &one.current_binding))
            .any(|combo| crate::key_sides::same_press(combo, keys));
        if !there {
            bindings.push(binding(super::decide::binding_in_state(&exit.id), keys));
        }
    }
    bindings
}

/// The exits of the workflow `made` that end a recording by a key, its
/// press, its release or its hold time, each with that key.
fn ends(made: &super::Made) -> impl Iterator<Item = (&Exit, &str)> {
    made.workflow.exits.iter().filter_map(|exit| {
        let ends = matches!(made.origins.get(&exit.id), Some(super::Origin::Ends(_)));
        let by_key = matches!(exit.on, On::Press | On::Release | On::Time);
        let keys = exit.keys.as_deref().filter(|keys| *keys != OTHER_KEY)?;
        (ends && by_key).then_some((exit, keys))
    })
}

/// The exits of the workflow `made`, each with its key, that never end a
/// recording on `platform` because of the system alone: on Linux DanyWhere
/// registers no key for a recording only, so an end on a key that isn't one
/// at rest does nothing there, by its press as by its release or hold time.
/// None in a workflow with circles without a recording beside rest, whose
/// ends are registered there too ([`recording_bindings_of`]), and none for a
/// key at rest or one `library` doesn't take, which has another reason.
pub(super) fn ends_never_heard(
    made: &super::Made,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<(&str, &str)> {
    if platform != KeyPlatform::Linux || super::states::has_states(&made.workflow) {
        return Vec::new();
    }
    let at_rest = |exit: &Exit, keys: &str| {
        let mut starts = made.workflow.exits_from(REST).filter_map(pressed_with);
        starts.any(|start| match exit.on {
            On::Press => identical_press(start, keys),
            _ => same_key(start, keys),
        })
    };
    ends(made)
        .filter(|(exit, keys)| library_takes(keys, library) && !at_rest(exit, keys))
        .map(|(exit, keys)| (exit.id.as_str(), keys))
        .collect()
}

/// Every combination a box presses that ends a recording that shows, or goes
/// on to its instruction, and that isn't registered `at_rest`, each once.
fn ends_and_cuts(
    made: &super::Made,
    at_rest: &[String],
    library: KeyboardImplementation,
) -> Vec<String> {
    let phases = super::checks::phases_of(&made.workflow);
    let mut combos: Vec<String> = Vec::new();
    for exit in &made.workflow.exits {
        let ends_or_cuts = matches!(
            made.origins.get(&exit.id),
            Some(super::Origin::Ends(_) | super::Origin::Instructs { .. })
        );
        let Some(keys) = pressed_with(exit)
            .filter(|_| ends_or_cuts && shows(phases.get(&exit.from)))
            .filter(|keys| library != KeyboardImplementation::None && readable(keys))
        else {
            continue;
        };
        let new = |combo: &String| !identical_press(combo, keys);
        if at_rest.iter().all(new) && combos.iter().all(new) {
            combos.push(keys.to_string());
        }
    }
    combos
}

/// The bindings registered all along: `starting`, those the keyboard
/// library registers at its start, with the start and hold shortcuts of the
/// lists as the workflow `made` that runs has them at rest (W10): with the
/// keys it gives their exits there, where a person moved one; without those
/// that have no exit there any more; and with the starts a person added
/// ([`starts_of_their_own`]). One the lists' own workflow leaves out
/// ([`super::Made::left_out`]) was in no picture and stays as it is.
pub fn at_rest_of(
    mut starting: Vec<ShortcutBinding>,
    values: &ProfileValues,
    made: &super::Made,
) -> Vec<ShortcutBinding> {
    let mut keys_of_starts: Vec<(&str, &str)> = Vec::new();
    for exit in made.workflow.exits_from(REST) {
        if exit.on != On::Press {
            continue;
        }
        if let (Some(keys), Some(super::Origin::Starts { binding_id })) =
            (exit.keys.as_deref(), made.origins.get(&exit.id))
        {
            // A binding has one key: a second box for one entry, which only
            // a secret start still is (`edit::origins_of`), leaves the
            // first one its key.
            if keys_of_starts.iter().all(|(id, _)| id != binding_id) {
                keys_of_starts.push((binding_id, keys));
            }
        }
    }
    let (usable, _) = super::from_lists::usable(values);
    let in_the_lists_workflow = |id: &str| {
        if let Some(start) = crate::start_keys::start_id_of(id) {
            usable.start_keys.iter().any(|key| key.id == start)
        } else if let Some(hold) = crate::start_keys::hold_id_of(id) {
            usable.hold_keys.iter().any(|key| key.id == hold)
        } else {
            false
        }
    };
    starting.retain(|binding| {
        !in_the_lists_workflow(&binding.id)
            || keys_of_starts.iter().any(|(id, _)| *id == binding.id)
    });
    for (id, keys) in keys_of_starts {
        if let Some(binding) = starting.iter_mut().find(|binding| binding.id == id) {
            if !identical_press(&binding.current_binding, keys) {
                binding.current_binding = keys.to_string();
            }
        }
    }
    starting.extend(starts_of_their_own(made));
    starting.extend(others_at_rest(made));
    starting
}

/// The keys at rest that start nothing, such as one that only leads to
/// another circle without a recording, each under its box's own binding. A
/// workflow the lists make has none.
fn others_at_rest(made: &super::Made) -> Vec<ShortcutBinding> {
    let mut bindings: Vec<ShortcutBinding> = Vec::new();
    for exit in made.workflow.exits_from(REST) {
        let starts = matches!(
            made.origins.get(&exit.id),
            Some(super::Origin::Starts { .. })
        );
        if let Some(keys) = pressed_with(exit).filter(|_| !starts) {
            bindings.push(binding(super::decide::binding_of_switch(&exit.id), keys));
        }
    }
    bindings
}

/// The combination a press box waits for, one of its own.
fn pressed_with(exit: &Exit) -> Option<&str> {
    exit.keys
        .as_deref()
        .filter(|keys| exit.on == On::Press && *keys != OTHER_KEY)
}

/// The binding `id` on `keys`, of a box: no name, no other keys to go back
/// to.
fn binding(id: String, keys: &str) -> ShortcutBinding {
    ShortcutBinding {
        id,
        name: String::new(),
        description: String::new(),
        default_binding: keys.to_string(),
        current_binding: keys.to_string(),
    }
}

/// The keys of `circle`, one without a recording other than rest, of the
/// workflow `made` that runs: exactly its press boxes', each combination
/// once. A key that is one at rest too keeps the binding it has there, so
/// that switching doesn't take it off and register it anew, unless it is
/// held back from the app in front there or a letter alone, which rest
/// doesn't register; the same key of two such circles has one binding. A
/// box that starts secretly has none: only a hold shortcut at rest does.
pub fn in_state(
    values: &ProfileValues,
    made: &super::Made,
    circle: u32,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<ShortcutBinding> {
    use crate::key_combo::registration::KeyRegistration::Plain;
    let workflow = &made.workflow;
    let idle = super::without_recording(workflow);
    let at_rest = bindings_at_rest(values, made);
    let mut bindings: Vec<ShortcutBinding> = Vec::new();
    for exit in workflow.exits_from(circle) {
        let secret = exit
            .steps
            .iter()
            .any(|step| step.action == Action::StartSecret);
        let Some(keys) = pressed_with(exit).filter(|_| !secret) else {
            continue;
        };
        if bindings
            .iter()
            .any(|other| identical_press(&other.current_binding, keys))
        {
            continue;
        }
        let rests = at_rest
            .iter()
            .find(|at_rest| identical_press(&at_rest.current_binding, keys))
            .filter(|at_rest| {
                key_registration(&at_rest.id, &at_rest.current_binding, platform, library) == Plain
            });
        if let Some(rests) = rests {
            bindings.push(rests.clone());
            continue;
        }
        let first = workflow
            .exits
            .iter()
            .filter(|other| other.from != REST && idle.contains(&other.from))
            .find(|other| pressed_with(other).is_some_and(|other| identical_press(other, keys)))
            .unwrap_or(exit);
        bindings.push(binding(super::decide::binding_in_state(&first.id), keys));
    }
    bindings
}

/// The keys of the circles without a recording other than rest that a box
/// of a recording that shows presses too: they stay as they are registered
/// while such a recording runs, on Linux too, which registers nothing then
/// that wasn't registered before.
fn states_keys_in_recordings(
    values: &ProfileValues,
    made: &super::Made,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<ShortcutBinding> {
    let workflow = &made.workflow;
    let phases = super::checks::phases_of(workflow);
    let pressed_there = |keys: &str| {
        workflow
            .exits
            .iter()
            .filter(|exit| shows(phases.get(&exit.from)))
            .any(|exit| pressed_with(exit).is_some_and(|other| identical_press(other, keys)))
    };
    let mut bindings: Vec<ShortcutBinding> = Vec::new();
    for circle in workflow.circle_numbers() {
        if circle == REST || phases.get(&circle) != Some(&super::Phase::Idle) {
            continue;
        }
        for binding in in_state(values, made, circle, platform, library) {
            let new = bindings.iter().all(|other| {
                !crate::key_sides::same_press(&other.current_binding, &binding.current_binding)
            });
            if new && pressed_there(&binding.current_binding) {
                bindings.push(binding);
            }
        }
    }
    bindings
}

/// Whether the key of `binding` is a dictation's: a start, hold, end or
/// instruction shortcut's, or a box's own; not one of the whole app's.
fn is_a_dictations(binding_id: &str) -> bool {
    crate::start_keys::is_dictation_binding(binding_id)
        || super::decide::is_exit_binding(binding_id)
        || crate::end_keys::end_id_of(binding_id).is_some()
        || crate::instruction_keys::instruction_id_of(binding_id).is_some()
}

/// `wanted`, with each dictation key of `registered` that is down, one of
/// `held`, as it is registered: a key taken off while it is down never
/// reports its release, and registered under another binding it would be
/// there twice. It is let go of once it goes up. The system's shortcuts
/// report a key without the side it is named with, so either side counts.
pub fn keep_held(
    registered: &BTreeMap<String, ShortcutBinding>,
    mut wanted: BTreeMap<String, ShortcutBinding>,
    held: &[String],
) -> BTreeMap<String, ShortcutBinding> {
    for down in registered.values().filter(|binding| {
        is_a_dictations(&binding.id)
            && held
                .iter()
                .any(|keys| crate::key_sides::same_press(keys, &binding.current_binding))
    }) {
        wanted.retain(|_, other| {
            !crate::key_sides::same_press(&other.current_binding, &down.current_binding)
        });
        wanted.insert(down.id.clone(), down.clone());
    }
    wanted
}

/// `wanted` with each key of the workflow `made` that is down, one of
/// `held`: as [`keep_held`], for whoever keeps no table of what is
/// registered (the fallback while another app holds the keys).
pub fn with_held(
    values: &ProfileValues,
    made: &super::Made,
    mut wanted: BTreeMap<String, ShortcutBinding>,
    held: &[String],
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> BTreeMap<String, ShortcutBinding> {
    if held.is_empty() {
        return wanted;
    }
    let circles = made.workflow.circle_numbers();
    let idle = super::without_recording(&made.workflow);
    let all = bindings_at_rest(values, made)
        .into_iter()
        .chain(
            circles
                .into_iter()
                .filter(|circle| *circle != REST && idle.contains(circle))
                .flat_map(|circle| in_state(values, made, circle, platform, library)),
        )
        .chain(recording_bindings_of(values, made, platform, library));
    for binding in all {
        let down = held
            .iter()
            .any(|keys| crate::key_sides::same_press(keys, &binding.current_binding));
        let there = wanted.values().any(|other| {
            crate::key_sides::same_press(&other.current_binding, &binding.current_binding)
        });
        if down && !there {
            wanted.insert(binding.id.clone(), binding);
        }
    }
    wanted
}

/// The start and hold shortcuts `kept`, the workflow of the keys of
/// `values`, has at rest, in the order of the lists, the starts a person
/// added after them, whether the system registers them or not: the lists'
/// where the workflow doesn't run.
pub fn starts_of(values: &ProfileValues, kept: &Kept) -> Vec<ShortcutBinding> {
    if kept.runs {
        let mut starts = bindings_at_rest(values, &kept.made);
        let others = others_at_rest(&kept.made);
        starts.retain(|start| others.iter().all(|other| other.id != start.id));
        starts
    } else {
        crate::start_keys::bindings_to_register(&values.start_keys, &values.hold_keys)
    }
}

/// [`at_rest_of`] for the start and hold shortcuts of `values` alone.
fn bindings_at_rest(values: &ProfileValues, made: &super::Made) -> Vec<ShortcutBinding> {
    let starting = crate::start_keys::bindings_to_register(&values.start_keys, &values.hold_keys);
    at_rest_of(starting, values, made)
}

/// The start and hold shortcuts of `values` the system registers all along
/// for the workflow `made` that runs ([`at_rest_of`]), as
/// `key_combo::registration` says for each.
fn registered_at_rest(
    values: &ProfileValues,
    made: &super::Made,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<ShortcutBinding> {
    if library == KeyboardImplementation::None {
        return Vec::new();
    }
    bindings_at_rest(values, made)
        .into_iter()
        .filter(|binding| {
            key_registration(&binding.id, &binding.current_binding, platform, library).registers()
        })
        .collect()
}

/// The press exits of the workflow `made` that runs, by their ids, whose
/// keys come to DanyWhere on `platform` with `library`: what the picture
/// draws as heard, the others grey, by the very bindings the app registers
/// ([`registered_now`]). At rest an exit whose start or hold shortcut, or
/// own key, is registered, in another circle without a recording one whose
/// key is one of that circle's ([`in_state`]); in every other circle a key registered all along, and while
/// the recording shows one registered during it. A key of rest pressed in a
/// recording that doesn't show yet is heard only while it is one at rest.
pub fn heard(
    values: &ProfileValues,
    made: &super::Made,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> HashSet<String> {
    let taken = |binding: &ShortcutBinding| library_takes(&binding.current_binding, library);
    let registers = |binding: &ShortcutBinding| {
        key_registration(&binding.id, &binding.current_binding, platform, library).registers()
    };
    let mut at_rest = registered_at_rest(values, made, platform, library);
    at_rest.retain(taken);
    let mut during = recording_bindings_of(values, made, platform, library);
    during.retain(taken);
    let phases = super::checks::phases_of(&made.workflow);
    made.workflow
        .exits
        .iter()
        .filter(|exit| exit.on == On::Press)
        .filter(|exit| {
            let Some(keys) = exit.keys.as_deref().filter(|keys| *keys != OTHER_KEY) else {
                return false;
            };
            let has = |binding: &ShortcutBinding| identical_press(&binding.current_binding, keys);
            if exit.from == REST {
                let own = super::decide::binding_of_switch(&exit.id);
                let id = match made.origins.get(&exit.id) {
                    Some(super::Origin::Starts { binding_id }) => binding_id,
                    _ => &own,
                };
                return at_rest
                    .iter()
                    .any(|binding| binding.id == *id && has(binding));
            }
            if phases.get(&exit.from) == Some(&super::Phase::Idle) {
                let secret = exit
                    .steps
                    .iter()
                    .any(|step| step.action == Action::StartSecret);
                return !secret
                    && in_state(values, made, exit.from, platform, library)
                        .iter()
                        .any(|binding| has(binding) && taken(binding) && registers(binding));
            }
            at_rest.iter().any(has)
                || shows(phases.get(&exit.from))
                    && during
                        .iter()
                        .any(|binding| crate::key_sides::same_press(&binding.current_binding, keys))
        })
        .map(|exit| exit.id.clone())
        .collect()
}

/// The starts a person added at rest that stand for no entry of the lists
/// (W10): each exit at rest the workflow `made` that runs starts under a
/// binding of its own (`decide::binding_of_exit`), as a binding to
/// register with its exit's keys, at rest and during a recording alike, as
/// a start shortcut of the lists is; each binding once.
pub(super) fn starts_of_their_own(made: &super::Made) -> Vec<ShortcutBinding> {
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

/// The cancel shortcut's binding id.
const CANCEL: &str = "cancel";

/// A binding's key combination, for comparing.
fn keys_of(binding: &ShortcutBinding) -> String {
    binding.current_binding.trim().to_lowercase()
}

/// Where a workflow is, for whoever registers its keys.
#[derive(Debug, Clone, Copy)]
pub enum At<'a> {
    /// The circle without a recording it is in.
    Circle(u32),
    /// The state the run by the rules is in, by what it needs registered.
    State(&'a by_state::KeysNow),
}

impl From<u32> for At<'_> {
    fn from(circle: u32) -> Self {
        Self::Circle(circle)
    }
}

/// Every binding the app registers, by its id, while `kept` is the workflow
/// of the keys of `settings`: all along `starting`, the bindings the
/// keyboard library registers at its start (the whole app's shortcuts and
/// the start and hold shortcuts of the lists), as the workflow has its
/// starts at rest ([`at_rest_of`]); and during a `recording` that shows,
/// what the workflow registers in its circles besides
/// ([`recording_bindings_of`]), each where no registered shortcut of the
/// whole app or the cancel shortcut has a combination one press fires with
/// it: those go before every key of a workflow. A workflow with an error
/// doesn't run ([`Kept::runs`]): then every end and instruction key of the
/// lists is registered during a recording ([`list_bindings`]), so that no
/// key is dead.
///
/// `circle` is the one without a recording the workflow is in
/// (`transcription_coordinator::Standing`): in another than rest exactly
/// that circle's keys are registered beside the whole app's shortcuts
/// ([`in_state`]). During a recording it doesn't matter.
///
/// Where the run by the rules decides, `at` has the list of what is
/// registered in the state it is in ([`by_state`]), and that alone holds.
pub fn registered_now<'a>(
    mut starting: Vec<ShortcutBinding>,
    settings: &AppSettings,
    recording: bool,
    at: impl Into<At<'a>>,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    kept: &Kept,
) -> BTreeMap<String, ShortcutBinding> {
    let circle = match at.into() {
        At::Circle(circle) => circle,
        At::State(now) => {
            return by_state::registered(
                starting, settings, recording, now, platform, library, kept,
            )
        }
    };
    let values = ProfileValues::from_settings(settings);
    let in_a_state = kept.runs && !recording && circle != REST;
    if in_a_state {
        starting.retain(|binding| !is_a_dictations(&binding.id));
    } else if kept.runs {
        starting = at_rest_of(starting, &values, &kept.made);
    }
    let mut wanted: BTreeMap<String, ShortcutBinding> = starting
        .into_iter()
        .map(|binding| (binding.id.clone(), binding))
        .collect();
    if !recording && !in_a_state {
        return wanted;
    }
    // What takes its press before a key of the workflow: what is registered
    // on this way of the shortcuts above (a start or hold shortcut that
    // isn't, `key_combo::registration`, is the workflow's to place), and
    // the cancel shortcut.
    let mut taken: Vec<(String, String)> = wanted
        .values()
        .filter(|binding| {
            key_registration(&binding.id, &binding.current_binding, platform, library).registers()
        })
        .chain(settings.bindings.get(CANCEL).filter(|_| recording))
        .map(|binding| (binding.id.clone(), keys_of(binding)))
        .collect();
    let during = if in_a_state {
        in_state(&values, &kept.made, circle, platform, library)
    } else if kept.runs {
        recording_bindings_of(&values, &kept.made, platform, library)
    } else {
        log::error!("The workflow of the keys has errors: the lists' keys are registered");
        list_bindings(&values, platform)
    };
    for binding in during {
        let keys = keys_of(&binding);
        if let Some((id, _)) = taken
            .iter()
            .find(|(_, other)| crate::key_sides::same_press(other, &keys))
        {
            if crate::instruction_keys::is_while_holding(&binding.id) {
                // Not one of the user's own: the other shortcut keeps
                // the combination, without a warning.
                log::debug!(
                    "{}: {} is {id}'s; left to it",
                    binding.id,
                    binding.current_binding
                );
            } else {
                log::warn!(
                    "{}: {} is {id}'s; not registered",
                    binding.id,
                    binding.current_binding
                );
            }
            continue;
        }
        taken.push((binding.id.clone(), keys));
        wanted.insert(binding.id.clone(), binding);
    }
    wanted
}

#[cfg(test)]
pub(super) mod tests {
    thread_local! {
        /// How often this thread read which keys hold a recording
        /// ([`super::holding_modifiers`]), which takes the whole workflow.
        pub(in super::super) static HOLDING_READ: std::cell::Cell<usize> =
            const { std::cell::Cell::new(0) };
    }
}

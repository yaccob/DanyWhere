//! Which combinations the system registers in a circle, and which bindings
//! `shortcut::profile_sync` asks the keyboard library for during a
//! recording, as the workflow says: an end on a start or hold shortcut's
//! combination that this system doesn't register is registered during a
//! recording (as today), and a combination the keyboard library refuses
//! counts as not registered (as today).

use super::super::registration::{recording_bindings, registered_in};
use super::super::run::{step, Event, Position};
use super::super::*;
use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::{KeyboardImplementation, SystemFacts};

/// A new installation's values on `platform`.
fn factory(platform: KeyPlatform) -> ProfileValues {
    let facts = SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    };
    ProfileValues::from_settings(&crate::settings::get_default_settings_for(&facts))
}

/// The factory's values with a hold shortcut F8 alone, which takes a key
/// from typing and so isn't registered with handy-keys on Windows or Linux
/// nor with Tauri anywhere (`key_combo::registration`), and an end or an
/// instruction key on the very same F8.
fn with_f8(platform: KeyPlatform, instruction: bool) -> ProfileValues {
    let mut values = factory(platform);
    let mut hold = values.hold_keys[0].clone();
    hold.id = "hold_f8".to_string();
    hold.shortcut = "f8".to_string();
    values.hold_keys.push(hold);
    if instruction {
        let mut key = values.instruction_keys[0].clone();
        key.id = "instruct_f8".to_string();
        key.shortcut = "f8".to_string();
        values.instruction_keys.push(key);
    } else {
        let mut end = values.end_keys[0].clone();
        end.id = "end_f8".to_string();
        end.shortcut = "f8".to_string();
        values.end_keys.push(end);
    }
    values
}

/// The circle a press of the first start shortcut leads to.
fn recording(workflow: &Workflow, values: &ProfileValues) -> u32 {
    let start = values.start_keys[0].shortcut.as_str();
    let ran = step(workflow, &Position::rest(), Event::Press(start), 0);
    assert!(ran.position.circle != REST, "{start} starts a recording");
    ran.position.circle
}

fn has(registered: &[registration::Registration], combo: &str) -> bool {
    registered
        .iter()
        .any(|registered| crate::key_sides::identical_press(&registered.combo, combo))
}

/// Difference A of the proof, decided as today: an end or instruction key
/// on a start or hold shortcut's combination that this system doesn't
/// register is registered during a recording, and its press ends the
/// recording or goes on to the instruction; not on Linux, where nothing is
/// registered during a recording.
#[test]
fn an_end_on_a_hold_key_this_system_does_not_register_is_registered_while_recording() {
    for (platform, library, during) in [
        (
            KeyPlatform::Windows,
            KeyboardImplementation::HandyKeys,
            true,
        ),
        (KeyPlatform::Windows, KeyboardImplementation::Tauri, true),
        (KeyPlatform::Macos, KeyboardImplementation::Tauri, true),
        (KeyPlatform::Linux, KeyboardImplementation::HandyKeys, false),
        (KeyPlatform::Linux, KeyboardImplementation::Tauri, false),
    ] {
        for instruction in [false, true] {
            let values = with_f8(platform, instruction);
            let workflow = from_lists(&values, 300, platform, library).workflow;
            let what = format!("{platform:?} {library:?} instruction {instruction}");
            assert!(
                !has(&registered_in(&workflow, REST, platform, library), "f8"),
                "{what}: F8 isn't registered at rest"
            );
            let circle = recording(&workflow, &values);
            assert_eq!(
                has(&registered_in(&workflow, circle, platform, library), "f8"),
                during,
                "{what}: F8 while recording"
            );
            let id = if instruction {
                crate::instruction_keys::binding_id("instruct_f8")
            } else {
                crate::end_keys::binding_id("end_f8")
            };
            assert_eq!(
                recording_bindings(&values, &workflow, platform, library)
                    .iter()
                    .any(|binding| binding.id == id && binding.current_binding == "f8"),
                during,
                "{what}: {id} asked for while recording"
            );
            // Its press in the recording does what the key is for.
            let start = values.start_keys[0].shortcut.as_str();
            let pressed = step(&workflow, &Position::rest(), Event::Press(start), 0).position;
            let ran = step(&workflow, &pressed, Event::Press("f8"), 10);
            let action = if instruction {
                Action::StartInstruction
            } else {
                Action::StopRecording
            };
            assert!(
                ran.taken
                    .iter()
                    .any(|exit| exit.steps.iter().any(|step| step.action == action)),
                "{what}: F8's press"
            );
        }
    }
}

/// Difference D of the proof, decided as today: a combination the keyboard
/// library refuses (Tauri's plugin: a side of a modifier, Fn, modifiers
/// alone) counts as not registered, at rest and during a recording, and the
/// checks say so; the backend is still asked for the end's binding, which
/// it refuses, as today.
#[test]
fn a_combination_the_keyboard_library_refuses_counts_as_not_registered() {
    let platform = KeyPlatform::Macos;
    let mut values = factory(platform);
    let mut start = values.start_keys[0].clone();
    start.id = "start_f6".to_string();
    start.shortcut = "ctrl_left+f6".to_string();
    values.start_keys.push(start);
    let mut end = values.end_keys[0].clone();
    end.id = "end_f7".to_string();
    end.shortcut = "ctrl_left+f7".to_string();
    values.end_keys.push(end);
    for (library, takes) in [
        (KeyboardImplementation::HandyKeys, true),
        (KeyboardImplementation::Tauri, false),
    ] {
        let workflow = from_lists(&values, 300, platform, library).workflow;
        let at_rest = registered_in(&workflow, REST, platform, library);
        assert_eq!(has(&at_rest, "ctrl_left+f6"), takes, "{library:?} at rest");
        let circle = recording(&workflow, &values);
        let during = registered_in(&workflow, circle, platform, library);
        assert_eq!(has(&during, "ctrl_left+f7"), takes, "{library:?} recording");
        let f6 = workflow
            .exits_from(REST)
            .find(|exit| exit.keys.as_deref() == Some("ctrl_left+f6"))
            .expect("its exit stays");
        let problems = check(&workflow, &CheckContext::new(platform, library));
        assert_eq!(
            problems.contains(&Problem::NotOnThisSystem {
                exit: f6.id.clone()
            }),
            !takes,
            "{library:?}: {problems:?}"
        );
        assert!(
            recording_bindings(&values, &workflow, platform, library)
                .iter()
                .any(|binding| binding.id == crate::end_keys::binding_id("end_f7")),
            "{library:?}: the end's binding is asked for"
        );
    }
}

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

/// `values`' workflow with the exit `pick` finds moved to `keys`, as the
/// page changes it, with the entries its exits stand for.
fn moved(
    values: &ProfileValues,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    pick: impl Fn(&Exit) -> bool,
    keys: &str,
) -> (Made, String) {
    moved_by(values, platform, library, pick, |exit| {
        super::super::edit::Edit::SetEvent {
            exit: exit.id.clone(),
            on: On::Press,
            keys: Some(keys.to_string()),
        }
    })
}

/// [`moved`] by the change `edit` makes of the exit.
fn moved_by(
    values: &ProfileValues,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    pick: impl Fn(&Exit) -> bool,
    edit: impl Fn(&Exit) -> super::super::edit::Edit,
) -> (Made, String) {
    let lists = from_lists(values, 300, platform, library);
    let exit = lists
        .workflow
        .exits
        .iter()
        .find(|exit| pick(exit))
        .expect("the exit")
        .clone();
    let edited = super::super::change::apply(
        &lists.workflow,
        &edit(&exit),
        &super::super::edit::EditContext {
            checks: CheckContext::new(platform, library),
            lists: &lists,
        },
    )
    .expect("the move is taken");
    let made = super::super::edit::named(
        &edited.workflow,
        &CheckContext::new(platform, library),
        library,
        |_| lists.clone(),
    );
    assert!(made.not_carried_out.is_empty(), "it runs");
    (made, exit.id)
}

#[test]
fn an_end_moved_to_another_key_is_asked_for_with_that_key_during_a_recording() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows] {
        let library = KeyboardImplementation::HandyKeys;
        let values = factory(platform);
        let (made, exit) = moved(
            &values,
            platform,
            library,
            |exit| {
                exit.from != REST
                    && exit.on == On::Press
                    && exit.to == REST
                    && exit.steps.first().map(|step| &step.action) == Some(&Action::StopRecording)
            },
            "f9",
        );
        let Some(Origin::Ends(crate::end_keys::EndChoice::Key(end))) = made.origins.get(&exit)
        else {
            panic!("{platform:?}: the exit ends as an end shortcut");
        };
        let id = crate::end_keys::binding_id(end);
        let during = registration::recording_bindings_of(&values, &made, platform, library);
        assert!(
            during
                .iter()
                .any(|binding| binding.id == id && binding.current_binding == "f9"),
            "{platform:?}: {during:?}"
        );
        assert_eq!(
            during.iter().filter(|binding| binding.id == id).count(),
            1,
            "{platform:?}"
        );
    }
}

/// What of the keys the page "Workflow" uses in its diagram
/// (`usePictureKeys.ts`) a dictation has first, since the system hands a
/// registered key to DanyWhere and never to the window: Tab, the factory's
/// instruction key, during a recording, on Linux none. (Escape, the cancel
/// key, is registered with a recording on macOS and Windows,
/// `shortcut::register_cancel_shortcut`.)
#[test]
fn of_the_diagram_s_keys_a_recording_takes_the_tab_key_alone_and_none_on_linux() {
    const PICTURE: [&str; 15] = [
        "tab",
        "shift+tab",
        "enter",
        "space",
        "n",
        "backspace",
        "delete",
        "home",
        "left",
        "right",
        "up",
        "down",
        "plus",
        "minus",
        "0",
    ];
    for (platform, library) in [
        (KeyPlatform::Macos, KeyboardImplementation::HandyKeys),
        (KeyPlatform::Windows, KeyboardImplementation::HandyKeys),
        (KeyPlatform::Windows, KeyboardImplementation::Tauri),
        (KeyPlatform::Linux, KeyboardImplementation::Tauri),
        (KeyPlatform::Linux, KeyboardImplementation::HandyKeys),
    ] {
        let values = factory(platform);
        let workflow = from_lists(&values, 300, platform, library).workflow;
        let taken = |circle: u32| -> Vec<&str> {
            let registered = registered_in(&workflow, circle, platform, library);
            let is = |key: &&str| has(&registered, key);
            PICTURE.into_iter().filter(is).collect()
        };
        assert_eq!(taken(REST), Vec::<&str>::new(), "{platform:?} {library:?}");
        let during: &[&str] = match platform {
            KeyPlatform::Linux => &[],
            _ => &["tab"],
        };
        let circle = recording(&workflow, &values);
        assert_eq!(taken(circle), during, "{platform:?} {library:?}");
    }
}

/// Return or Space alone as a hold shortcut is registered at rest only on
/// macOS with handy-keys, which hands a tap on (`tap_through`): there a tap
/// of Return still reaches the diagram and a long press dictates.
#[test]
fn return_or_space_alone_is_a_hold_shortcut_at_rest_on_macos_only() {
    for key in ["enter", "space"] {
        for (platform, library, expected) in [
            (KeyPlatform::Macos, KeyboardImplementation::HandyKeys, true),
            (KeyPlatform::Macos, KeyboardImplementation::Tauri, false),
            (
                KeyPlatform::Windows,
                KeyboardImplementation::HandyKeys,
                false,
            ),
            (KeyPlatform::Windows, KeyboardImplementation::Tauri, false),
            (KeyPlatform::Linux, KeyboardImplementation::HandyKeys, false),
            (KeyPlatform::Linux, KeyboardImplementation::Tauri, false),
        ] {
            let mut values = factory(platform);
            values.hold_keys[0].shortcut = key.to_string();
            let workflow = from_lists(&values, 300, platform, library).workflow;
            let at_rest = registered_in(&workflow, REST, platform, library);
            assert_eq!(
                has(&at_rest, key),
                expected,
                "{key} {platform:?} {library:?}"
            );
        }
    }
}

#[test]
fn nothing_moved_asks_for_what_the_lists_ask_for() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let library = KeyboardImplementation::HandyKeys;
        let values = factory(platform);
        let made = from_lists(&values, 300, platform, library);
        assert_eq!(
            registration::recording_bindings_of(&values, &made, platform, library),
            recording_bindings(&values, &made.workflow, platform, library),
            "{platform:?}"
        );
        let before = crate::start_keys::bindings_to_register(&values.start_keys, &values.hold_keys);
        let bindings = registration::at_rest_of(before.clone(), &values, &made);
        assert_eq!(bindings, before, "{platform:?}");
    }
}

#[test]
fn a_start_moved_to_another_key_is_registered_with_that_key_at_rest() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let library = KeyboardImplementation::HandyKeys;
        let values = factory(platform);
        // Its key is renamed in every exit, its release's and its time's
        // too, as the page does it.
        let (made, exit) = moved_by(
            &values,
            platform,
            library,
            |exit| {
                exit.from == REST
                    && exit.on == On::Press
                    && exit.steps.first().map(|step| &step.action) == Some(&Action::StartRecording)
            },
            |exit| super::super::edit::Edit::RenameKey {
                from: exit.keys.clone().unwrap_or_default(),
                to: "f10".to_string(),
            },
        );
        let Some(Origin::Starts { binding_id }) = made.origins.get(&exit).cloned() else {
            panic!("{platform:?}: the exit starts");
        };
        let bindings =
            crate::start_keys::bindings_to_register(&values.start_keys, &values.hold_keys);
        assert!(bindings.iter().any(|binding| binding.id == binding_id));
        let bindings = registration::at_rest_of(bindings, &values, &made);
        let start = bindings
            .iter()
            .find(|binding| binding.id == binding_id)
            .unwrap();
        assert_eq!(start.current_binding, "f10", "{platform:?}");
    }
}

/// The factory's workflow on `platform` with `keys` added at rest as a
/// start of its own, whose next press ends as the factory's press end
/// does: a change of the page, checked, with the entries its exits stand
/// for. Gives the binding the start runs under.
fn with_own_start(platform: KeyPlatform, keys: &str) -> (ProfileValues, Made, String) {
    use super::super::edit::{named, Edit, EditContext, Target};
    use crate::workflow::change::apply;
    let library = KeyboardImplementation::HandyKeys;
    let values = factory(platform);
    let lists = from_lists(&values, 300, platform, library);
    let press_end = lists
        .workflow
        .exits
        .iter()
        .find(|exit| {
            exit.on == On::Press
                && exit.from != REST
                && crate::workflow::complete::testing::rests(&lists.workflow.exits, exit.to)
                && exit.steps.first().map(|step| &step.action) == Some(&Action::StopRecording)
        })
        .unwrap()
        .clone();
    let edit = Edit::Several {
        edits: vec![
            Edit::AddExit {
                from: Target::Circle(REST),
                on: On::Press,
                keys: Some(keys.to_string()),
                ms: None,
                to: Target::New(1),
                steps: vec![Step::of(Action::StartRecording)],
                like: None,
            },
            Edit::AddExit {
                from: Target::New(1),
                on: On::Press,
                keys: Some(keys.to_string()),
                ms: None,
                to: Target::Circle(REST),
                steps: press_end.steps.clone(),
                like: Some(press_end.id.clone()),
            },
        ],
    };
    let edited = apply(
        &lists.workflow,
        &edit,
        &EditContext {
            checks: CheckContext::new(platform, library),
            lists: &lists,
        },
    )
    .expect("the start is taken")
    .workflow;
    let made = named(
        &edited,
        &CheckContext::new(platform, library),
        library,
        |_| lists.clone(),
    );
    assert!(made.not_carried_out.is_empty(), "it runs");
    let start = made
        .workflow
        .exits_from(REST)
        .find(|exit| exit.keys.as_deref() == Some(keys))
        .unwrap()
        .id
        .clone();
    (values, made, super::super::decide::binding_of_exit(&start))
}

#[test]
fn a_start_added_at_rest_is_registered_under_a_binding_of_its_own_as_a_start_is() {
    for (platform, keys) in [
        (KeyPlatform::Macos, "f9"),
        (KeyPlatform::Windows, "ctrl+f9"),
        (KeyPlatform::Linux, "ctrl+f9"),
    ] {
        let (_, made, binding) = with_own_start(platform, keys);
        let own = registration::starts_of_their_own(&made);
        assert_eq!(own.len(), 1, "{platform:?}: {own:?}");
        assert_eq!(own[0].id, binding, "{platform:?}");
        assert_eq!(own[0].current_binding, keys, "{platform:?}");
        // It registers as a start of the lists with those keys would.
        assert_eq!(
            crate::key_combo::registration::key_registration(
                &binding,
                keys,
                platform,
                KeyboardImplementation::HandyKeys
            ),
            crate::key_combo::registration::key_registration(
                "start_key:any",
                keys,
                platform,
                KeyboardImplementation::HandyKeys
            ),
            "{platform:?}"
        );
    }
}

#[test]
fn the_lists_workflow_has_no_start_of_its_own() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let made = from_lists(
            &factory(platform),
            300,
            platform,
            KeyboardImplementation::HandyKeys,
        );
        assert!(registration::starts_of_their_own(&made).is_empty());
    }
}

/// A key that starts a spoken instruction at rest, as the templates have
/// one, stands for no entry of the lists either: it is registered under a
/// binding of its own, the one its recording runs under.
#[test]
fn a_key_that_starts_an_instruction_at_rest_is_registered_under_a_binding_of_its_own() {
    use super::super::decide::{of_exit, Decision};
    use super::super::stored;
    use super::super::templates::{Template, INSTRUCTION_FROM_REST};
    use crate::profiles::DEFAULT_PROFILE_ID;
    // A template's lists are checked with the rules of the system the tests
    // run on, and only Linux has one the others haven't.
    let systems = match crate::settings::system_platform() {
        KeyPlatform::Linux => vec![KeyPlatform::Linux],
        _ => vec![KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux],
    };
    for platform in systems {
        for library in [
            KeyboardImplementation::HandyKeys,
            KeyboardImplementation::Tauri,
        ] {
            for template in Template::ALL {
                let mut settings = crate::settings::get_default_settings_for(&SystemFacts {
                    platform: Some(platform),
                    ..SystemFacts::default()
                });
                settings.keyboard_implementation = library;
                settings.default_values = Some(ProfileValues::from_settings(&settings));
                stored::apply_template(&mut settings, DEFAULT_PROFILE_ID, template, platform)
                    .unwrap();
                stored::settle(&mut settings, platform, None);
                let made = KeptWorkflows::default()
                    .of(&settings, platform, library)
                    .made
                    .clone();
                let exit = made
                    .workflow
                    .exits_from(REST)
                    .find(|exit| exit.keys.as_deref() == Some(INSTRUCTION_FROM_REST))
                    .expect("the template's key at rest");
                let decided = of_exit(&made, exit).unwrap();
                let [Decision::StartInstruction { binding_id }] = decided.as_slice() else {
                    panic!("{platform:?} {template:?}: it starts an instruction");
                };
                let own: Vec<(String, String)> = registration::starts_of_their_own(&made)
                    .into_iter()
                    .map(|binding| (binding.id, binding.current_binding))
                    .collect();
                assert_eq!(
                    own,
                    [(binding_id.clone(), INSTRUCTION_FROM_REST.to_string())],
                    "{platform:?} {library:?} {template:?}"
                );
            }
        }
    }
}

#[test]
fn a_binding_of_an_exit_is_told_apart_from_every_other() {
    use super::super::decide::{binding_of_exit, is_exit_binding};
    assert!(is_exit_binding(&binding_of_exit("w3")));
    for other in ["workflow:", "start_key:start", "hold_key:x", "cancel", "w3"] {
        assert!(!is_exit_binding(other), "{other}");
    }
}

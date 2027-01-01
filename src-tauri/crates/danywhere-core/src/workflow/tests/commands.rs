//! The commands from outside as the workflow has them
//! (`workflow::commands`).

use super::super::commands::{remote, toggle, Toggle};
use super::super::complete::complete;
use super::super::diagram::{diagram, that_happens, WorkflowDiagram};
use super::super::from_lists::Origin;
use super::super::kept::make;
use super::super::{from_lists, Exit, On, REST, TOGGLE, TOGGLE_POST_PROCESS};
use crate::append_text::KeyPlatform;
use crate::end_keys::EndChoice;
use crate::profiles::ProfileValues;
use crate::settings::{KeyboardImplementation, SystemFacts};

fn factory(platform: KeyPlatform) -> ProfileValues {
    let facts = SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    };
    ProfileValues::from_settings(&crate::settings::get_default_settings_for(&facts))
}

/// Where only a command from outside leads to a state of the factory's picture,
/// it stands there without a line into it, since no command is drawn: on Linux
/// the wait for a hold key that is down as the command ends its dictation.
#[test]
fn a_state_without_a_line_into_it_is_one_a_command_leads_to() {
    let without = |drawn: &WorkflowDiagram| -> Vec<u32> {
        let led_to = |at: u32| drawn.transitions.iter().any(|way| way.to == Some(at));
        let states = (0u32..).zip(&drawn.states).skip(1);
        let loose = states.filter(|(at, _)| !led_to(*at));
        loose.map(|(_, state)| state.circle).collect()
    };
    for (platform, many) in [
        (KeyPlatform::Macos, 0),
        (KeyPlatform::Windows, 0),
        (KeyPlatform::Linux, 1),
    ] {
        let library = KeyboardImplementation::HandyKeys;
        let lists = from_lists(&factory(platform), 500, platform, library).workflow;
        let workflow = complete(&lists);
        let loose = without(&diagram(&workflow));
        assert_eq!(loose.len(), many, "{platform:?}");
        let with_commands = that_happens(&workflow, true);
        assert_eq!(without(&with_commands), Vec::<u32>::new(), "{platform:?}");
        let mut circles = with_commands.states.iter().map(|state| state.circle);
        assert!(loose.iter().all(|one| circles.any(|circle| circle == *one)));
    }
}

/// A state only a command leads to and nothing leads out of stands in the
/// picture once, without a line, behind all the others.
#[test]
fn a_state_only_a_command_leads_to_stands_in_the_picture_by_itself() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let lists = from_lists(&factory(platform), 500, platform, library).workflow;
    let mut workflow = complete(&lists);
    let before = diagram(&workflow);
    let mut commands = workflow.exits.iter().filter(|exit| exit.on == On::Command);
    let command = commands.next().expect("a command").clone();
    for (id, from) in [("one", command.from), ("two", before.states[1].circle)] {
        let (id, to) = (id.to_string(), 99);
        let exit = Exit {
            id,
            from,
            to,
            ..command.clone()
        };
        workflow.exits.insert(0, exit);
    }
    let after = diagram(&workflow);
    let circles = |drawn: &WorkflowDiagram| -> Vec<u32> {
        drawn.states.iter().map(|state| state.circle).collect()
    };
    assert_eq!(circles(&after), [circles(&before), vec![99]].concat());
    assert_eq!(after.transitions, before.transitions);
}

/// The factory's commands, on each system with each library, are the
/// lists' (`start_keys::remote_toggle`).
#[test]
fn the_factory_s_commands_are_the_lists() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let values = factory(platform);
        for library in [
            KeyboardImplementation::HandyKeys,
            KeyboardImplementation::Tauri,
            KeyboardImplementation::None,
        ] {
            let made = from_lists(&values, 500, platform, library);
            for (name, post_process) in [(TOGGLE, false), (TOGGLE_POST_PROCESS, true)] {
                let lists = crate::start_keys::remote_toggle(&values, post_process)
                    .map(|(binding_id, end)| Toggle { binding_id, end });
                assert_eq!(
                    toggle(&made, name),
                    lists,
                    "{platform:?} {library:?} {name}"
                );
            }
        }
    }
}

/// What a command ends with is what the workflow's exits stand for, not
/// what the lists say: an exit that ends otherwise ends otherwise.
#[test]
fn a_command_ends_as_the_workflow_s_exit_stands_for() {
    let values = factory(KeyPlatform::Macos);
    let mut kept = make(
        &values,
        500,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    assert!(kept.runs);
    let other = EndChoice::Key("end_from_the_workflow".to_string());
    let ending: Vec<String> = kept
        .made
        .workflow
        .exits
        .iter()
        .filter(|exit| exit.on == On::Command && exit.from != REST)
        .map(|exit| exit.id.clone())
        .collect();
    assert!(!ending.is_empty());
    for id in ending {
        kept.made.origins.insert(id, Origin::Ends(other.clone()));
    }
    let toggled = remote(&kept, &values, false).expect("the command toggles");
    assert_eq!(toggled.end, other);
}

/// A workflow with an error doesn't run: the command toggles as the lists
/// say, never with nothing.
#[test]
fn a_workflow_with_an_error_leaves_the_command_to_the_lists() {
    let values = factory(KeyPlatform::Macos);
    let mut kept = make(
        &values,
        500,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    kept.runs = false;
    kept.made.origins.clear();
    for post_process in [false, true] {
        let lists = crate::start_keys::remote_toggle(&values, post_process)
            .map(|(binding_id, end)| Toggle { binding_id, end });
        assert!(lists.is_some());
        assert_eq!(remote(&kept, &values, post_process), lists);
    }
}

/// Without a start or hold shortcut, a command starts nothing.
#[test]
fn without_a_start_or_hold_key_a_command_toggles_nothing() {
    let mut values = factory(KeyPlatform::Macos);
    values.start_keys.clear();
    values.hold_keys.clear();
    let made = from_lists(
        &values,
        500,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    assert_eq!(toggle(&made, TOGGLE), None);
}

/// A start shortcut without a combination, or with one that doesn't read,
/// registers nothing, but a command from outside still starts under it and
/// ends as it says, as the lists always did: on Wayland the desktop hands
/// out the keys and runs `--toggle-transcription`, and the app's own start
/// shortcut may well be empty. With and without a hold shortcut, on each
/// system with each library.
#[test]
fn a_start_key_without_a_usable_combination_still_takes_the_commands() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        for shortcut in ["", "   ", "!!??"] {
            for with_hold in [false, true] {
                let mut values = factory(platform);
                values.start_keys[0].shortcut = shortcut.to_string();
                if !with_hold {
                    values.hold_keys.clear();
                }
                for library in [
                    KeyboardImplementation::HandyKeys,
                    KeyboardImplementation::Tauri,
                    KeyboardImplementation::None,
                ] {
                    let made = from_lists(&values, 500, platform, library);
                    for (name, post_process) in [(TOGGLE, false), (TOGGLE_POST_PROCESS, true)] {
                        let lists = crate::start_keys::remote_toggle(&values, post_process)
                            .map(|(binding_id, end)| Toggle { binding_id, end });
                        assert!(lists.is_some());
                        assert_eq!(
                            toggle(&made, name),
                            lists,
                            "{platform:?} {shortcut:?} hold {with_hold} {library:?} {name}"
                        );
                    }
                }
            }
        }
    }
}

//! The commands from outside as the workflow has them
//! (`workflow::commands`).

use super::super::change::apply;
use super::super::commands::{remote, toggle, Toggle};
use super::super::complete::complete;
use super::super::complete::testing::switched_on;
use super::super::diagram::{diagram, that_happens, WorkflowDiagram};
use super::super::edit::EditContext;
use super::super::from_lists::{Made, Origin};
use super::super::kept::make;
use super::super::templates::tests::values_of;
use super::super::templates::Template;
use super::super::{from_lists, On, REST, TOGGLE, TOGGLE_POST_PROCESS};
use super::every_context;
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

/// The circles of `drawn` but rest that no line leads into.
fn without_a_line(drawn: &WorkflowDiagram) -> Vec<u32> {
    let led_to = |at: u32| drawn.transitions.iter().any(|way| way.to == Some(at));
    let states = (0u32..).zip(&drawn.states).skip(1);
    let loose = states.filter(|(at, _)| !led_to(*at));
    loose.map(|(_, state)| state.circle).collect()
}

/// A line leads into every state of what DanyWhere makes itself, the factory's
/// workflow and each template's, on every system with every library: a command
/// that ends a recording with a key down leads to a state one of its lines
/// leads to, since no command is drawn.
#[test]
fn a_line_leads_into_every_state_danywhere_makes() {
    let mut looked_at = 0;
    for context in every_context() {
        let (platform, library) = (context.platform, context.library);
        let lists_make = |values: &ProfileValues| from_lists(values, 300, platform, library);
        let made = lists_make(&factory(platform));
        let mut all = vec![("factory".to_string(), complete(&made.workflow))];
        for template in Template::ALL {
            let made = lists_make(&values_of(template, platform));
            let extra = template.extra(&made);
            let workflow = complete(&made.workflow);
            let made = Made { workflow, ..made };
            // Without a keyboard library there is no instruction to send by.
            if let Some(extra) = extra {
                let lists = &made;
                let checks = context.clone();
                let context = EditContext { checks, lists };
                let with_extra = switched_on(|| apply(&made.workflow, &extra, &context));
                let with_extra = with_extra.unwrap().workflow;
                all.push((format!("{template:?} with its own key"), with_extra));
            }
            all.push((format!("{template:?}"), made.workflow));
        }
        for (name, workflow) in all {
            let name = format!("{name} on {platform:?} with {library:?}");
            let loose = without_a_line(&diagram(&workflow));
            assert_eq!(loose, Vec::<u32>::new(), "{name}");
            looked_at += 1;
        }
    }
    assert_eq!(looked_at, 3 * (2 * 7 + 4));
}

/// A person's own lists can still make one: where no key of the picture ends a
/// recording while the hold key is down, only a command leads to the state that
/// waits for it to go up, and that one is drawn like every box of the file.
#[test]
fn a_state_without_a_line_into_it_is_one_a_command_leads_to() {
    let platform = KeyPlatform::Linux;
    let mut values = factory(platform);
    values.start_keys.clear();
    values.hold_keys.truncate(1);
    values.end_keys.clear();
    values.instruction_keys.clear();
    values.hold_keys[0].shortcut = "ctrl+f9".to_string();
    let library = KeyboardImplementation::HandyKeys;
    let workflow = complete(&from_lists(&values, 500, platform, library).workflow);
    let loose = without_a_line(&diagram(&workflow));
    assert_eq!(loose.len(), 1);
    let with_commands = that_happens(&workflow, true);
    assert_eq!(without_a_line(&with_commands), Vec::<u32>::new());
    let mut circles = with_commands.states.iter().map(|state| state.circle);
    assert!(circles.any(|circle| circle == loose[0]));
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

//! What a run's exits come to in the coordinator's terms
//! (`workflow::decide`).

use super::super::decide::{decisions, of_exit, Decision, Unnamed};
use super::super::run::{step, Event, Position};
use super::super::{from_lists, Made};
use crate::append_text::KeyPlatform;
use crate::end_keys::EndChoice;
use crate::profiles::ProfileValues;
use crate::settings::{KeyboardImplementation, SystemFacts};

const HOLD_MS: u64 = 300;

fn factory(platform: KeyPlatform) -> ProfileValues {
    let facts = SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    };
    ProfileValues::from_settings(&crate::settings::get_default_settings_for(&facts))
}

/// Feeds `events` at their moments into `made` from rest, and gives what
/// each event decided.
fn run(made: &Made, events: &[(Event, u64)]) -> Vec<Vec<Decision>> {
    let mut position = Position::rest();
    events
        .iter()
        .map(|(event, at)| {
            let ran = step(&made.workflow, &position, *event, *at);
            position = ran.position.clone();
            decisions(made, &ran.taken).expect("every exit names its entry")
        })
        .collect()
}

/// The factory's start combination on macOS, held past the hold time:
/// it starts under its binding and ends as its hold shortcut's release.
#[test]
fn a_held_start_key_starts_under_its_binding_and_ends_as_its_hold() {
    let values = factory(KeyPlatform::Macos);
    let start = values.start_keys[0].clone();
    let hold = values
        .hold_keys
        .iter()
        .find(|hold| crate::key_sides::identical_press(&hold.shortcut, &start.shortcut))
        .expect("the factory holds on its start combination")
        .clone();
    for library in [
        KeyboardImplementation::HandyKeys,
        KeyboardImplementation::Tauri,
    ] {
        let made = from_lists(&values, HOLD_MS, KeyPlatform::Macos, library);
        let keys = start.shortcut.as_str();
        let decided = run(
            &made,
            &[(Event::Press(keys), 0), (Event::Release(keys), 1000)],
        );
        assert_eq!(
            decided,
            vec![
                vec![Decision::Start {
                    binding_id: crate::start_keys::start_binding_id(&start.id)
                }],
                vec![Decision::Stop(EndChoice::Held(hold.id.clone()))],
            ],
            "{library:?}"
        );
    }
}

/// Tapped, the same key locks the recording; an end shortcut's press ends
/// it as that end shortcut, and an instruction shortcut's press cuts it to
/// that instruction, whose release ends it as the instruction.
#[test]
fn an_end_key_ends_as_itself_and_an_instruction_key_cuts_to_itself() {
    let mut values = factory(KeyPlatform::Macos);
    let start = values.start_keys[0].shortcut.clone();
    // The factory's only end shortcut lies on its start combination; one
    // of its own beside it.
    let end = crate::end_keys::EndKey {
        id: "end_1795307930035".to_string(),
        shortcut: "f19".to_string(),
        ..values.end_keys[0].clone()
    };
    values.end_keys.push(end.clone());
    let made = from_lists(
        &values,
        HOLD_MS,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    let decided = run(
        &made,
        &[
            (Event::Press(&start), 0),
            (Event::Release(&start), 50),
            (Event::Press(&end.shortcut), 500),
        ],
    );
    assert_eq!(decided[1], Vec::new());
    assert_eq!(
        decided[2],
        vec![Decision::Stop(EndChoice::Key(end.id.clone()))]
    );

    let instruction = values.instruction_keys[0].clone();
    let decided = run(
        &made,
        &[
            (Event::Press(&start), 0),
            (Event::Release(&start), 50),
            (Event::Press(&instruction.shortcut), 500),
            (Event::Release(&instruction.shortcut), 2000),
        ],
    );
    assert_eq!(
        decided[2],
        vec![Decision::Instruction {
            id: instruction.id.clone()
        }]
    );
    assert_eq!(
        decided[3],
        vec![Decision::Stop(EndChoice::Instruction(
            instruction.id.clone()
        ))]
    );
}

/// An exit that starts or ends and stands for no entry can't be carried
/// out, and says which it is.
#[test]
fn an_exit_that_stands_for_nothing_is_named() {
    let mut made = from_lists(
        &factory(KeyPlatform::Windows),
        HOLD_MS,
        KeyPlatform::Windows,
        KeyboardImplementation::Tauri,
    );
    made.origins.clear();
    let starts = made
        .workflow
        .exits
        .iter()
        .find(|exit| exit.from == super::super::REST)
        .expect("an exit at rest")
        .clone();
    assert_eq!(
        of_exit(&made, &starts),
        Err(Unnamed {
            exit: starts.id.clone()
        })
    );
}

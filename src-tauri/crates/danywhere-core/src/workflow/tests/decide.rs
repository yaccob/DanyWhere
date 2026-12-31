//! What a run's exits come to in the coordinator's terms
//! (`workflow::decide`).

use super::super::decide::{decisions, of_exit, pieces_at_instruction_start, Decision, Unnamed};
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

// ---- A spoken instruction from rest ---------------------------------------

/// A workflow built by hand: F8 starts a spoken instruction at rest, its
/// next press (tapped) or its release (held) sends it, and the command
/// `toggle` does both; `origins` as given.
fn instruction_from_rest(origins: &[(&str, super::super::Origin)]) -> Made {
    use super::super::{Action, On, Step, Workflow};
    use super::exit;
    let send = || {
        [
            Action::StopRecording,
            Action::Recognize,
            Action::PostProcessWithInstruction,
            Action::History,
            Action::Insert,
        ]
        .into_iter()
        .map(Step::of)
        .collect::<Vec<_>>()
    };
    let start = || vec![Step::of(Action::StartInstruction)];
    let mut workflow = Workflow::new(HOLD_MS);
    workflow.exits = vec![
        exit("i1", 0, On::Press, Some("f8"), 1, start()),
        exit("i2", 1, On::Release, Some("f8"), 2, vec![]),
        exit("i3", 1, On::Time, Some("f8"), 3, vec![]),
        exit("i4", 2, On::Press, Some("f8"), 0, send()),
        exit("i5", 3, On::Release, Some("f8"), 0, send()),
        exit("c1", 0, On::Command, Some("toggle"), 4, start()),
        exit("c2", 4, On::Command, Some("toggle"), 0, send()),
    ];
    Made {
        workflow,
        left_out: Vec::new(),
        not_carried_out: Default::default(),
        registered_by: (KeyPlatform::Macos, KeyboardImplementation::HandyKeys),
        origins: origins
            .iter()
            .map(|(id, origin)| (id.to_string(), origin.clone()))
            .collect(),
    }
}

#[test]
fn an_instruction_at_rest_starts_under_the_binding_its_exit_stands_for() {
    use super::super::Origin;
    let made = instruction_from_rest(&[
        (
            "i1",
            Origin::Starts {
                binding_id: "start_key:instruction".to_string(),
            },
        ),
        ("i4", Origin::Ends(EndChoice::Key("end_1".to_string()))),
        ("i5", Origin::Ends(EndChoice::Held("hold_1".to_string()))),
    ]);
    let tapped = run(
        &made,
        &[
            (Event::Press("f8"), 0),
            (Event::Release("f8"), 100),
            (Event::Press("f8"), 2000),
        ],
    );
    assert_eq!(
        tapped,
        vec![
            vec![Decision::StartInstruction {
                binding_id: "start_key:instruction".to_string()
            }],
            vec![],
            vec![Decision::Stop(EndChoice::Key("end_1".to_string()))],
        ]
    );
    let held = run(
        &made,
        &[(Event::Press("f8"), 0), (Event::Release("f8"), 1000)],
    );
    assert_eq!(
        held,
        vec![
            vec![Decision::StartInstruction {
                binding_id: "start_key:instruction".to_string()
            }],
            vec![Decision::Stop(EndChoice::Held("hold_1".to_string()))],
        ]
    );
}

#[test]
fn an_instruction_at_rest_that_stands_for_no_entry_runs_under_its_exit_s_name() {
    let made = instruction_from_rest(&[]);
    let start = made
        .workflow
        .exits
        .iter()
        .find(|exit| exit.id == "c1")
        .unwrap()
        .clone();
    assert_eq!(
        of_exit(&made, &start),
        Ok(vec![Decision::StartInstruction {
            binding_id: "workflow:c1".to_string()
        }])
    );
    // Its end stands for no entry: it can't be carried out yet.
    let end = made
        .workflow
        .exits
        .iter()
        .find(|exit| exit.id == "c2")
        .unwrap()
        .clone();
    assert_eq!(
        of_exit(&made, &end),
        Err(Unnamed {
            exit: "c2".to_string()
        })
    );
}

#[test]
fn a_command_at_rest_starts_the_instruction_and_its_next_command_sends_it() {
    use super::super::Origin;
    let made = instruction_from_rest(&[
        (
            "c1",
            Origin::Starts {
                binding_id: "start_key:instruction".to_string(),
            },
        ),
        (
            "c2",
            Origin::Ends(EndChoice::Start("instruction".to_string())),
        ),
    ]);
    let decided = run(
        &made,
        &[
            (Event::Command("toggle"), 0),
            (Event::Command("toggle"), 2000),
        ],
    );
    assert_eq!(
        decided,
        vec![
            vec![Decision::StartInstruction {
                binding_id: "start_key:instruction".to_string()
            }],
            vec![Decision::Stop(EndChoice::Start("instruction".to_string()))],
        ]
    );
    // The command's toggle is the one the app sends (`commands::command`).
    let toggle = super::super::commands::toggle(&made, "toggle").expect("a toggle");
    assert_eq!(toggle.binding_id, "start_key:instruction");
}

#[test]
fn an_instruction_at_rest_takes_the_pieces_as_its_starting_exit_says() {
    use super::super::{Origin, PiecesOverride, RuleOverride};
    let mut made = instruction_from_rest(&[(
        "i1",
        Origin::Starts {
            binding_id: "start_key:instruction".to_string(),
        },
    )]);
    let without_text = PiecesOverride {
        text: Some(RuleOverride {
            along: Some(false),
            ..RuleOverride::default()
        }),
        ..PiecesOverride::default()
    };
    for exit in &mut made.workflow.exits {
        if exit.id == "i1" || exit.id == "c1" {
            exit.pieces = Some(without_text.clone());
        }
    }
    // The exit that stands for an entry, by its entry's binding.
    let pieces = pieces_at_instruction_start(&made, "start_key:instruction");
    assert!(!pieces.text.along);
    assert_eq!(pieces.context, made.workflow.default_pieces().context);
    // The exit that stands for none, by the binding named after it.
    assert!(!pieces_at_instruction_start(&made, "workflow:c1").text.along);
    // Where its exit changes nothing, the workflow's defaults hold.
    for exit in &mut made.workflow.exits {
        exit.pieces = None;
    }
    assert!(
        pieces_at_instruction_start(&made, "start_key:instruction")
            .text
            .along
    );
    // A binding no exit at rest starts an instruction under: the defaults.
    assert_eq!(
        pieces_at_instruction_start(&made, "start_key:other"),
        made.workflow.default_pieces()
    );
}

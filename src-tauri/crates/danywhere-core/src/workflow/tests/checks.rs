//! Each check, with a workflow that breaks it and nothing else.

use super::super::*;
use super::{ending, exit, on_macos};
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;

/// ⌃Space: tapped, the recording runs until ⌃Space again; held, it ends
/// at the release.
fn base() -> Workflow {
    let mut workflow = Workflow::new(300);
    workflow.exits = vec![
        exit(
            "x1",
            0,
            On::Press,
            Some("ctrl+space"),
            1,
            vec![Step::of(Action::StartRecording)],
        ),
        exit("x2", 1, On::Release, Some("ctrl+space"), 2, vec![]),
        exit("x3", 1, On::Time, Some("ctrl+space"), 3, vec![]),
        exit("x4", 2, On::Press, Some("ctrl+space"), 0, ending()),
        exit("x5", 3, On::Release, Some("ctrl+space"), 0, ending()),
    ];
    workflow
}

/// The problems of the base with `change` made.
fn problems_with(change: impl FnOnce(&mut Workflow)) -> Vec<Problem> {
    let mut workflow = base();
    change(&mut workflow);
    check(&workflow, &on_macos())
}

#[test]
fn the_base_passes_every_check() {
    assert_eq!(check(&base(), &on_macos()), vec![]);
}

#[test]
fn a_key_twice_in_a_circle() {
    let problems = problems_with(|w| {
        w.exits.push(exit(
            "x6",
            2,
            On::Press,
            Some("ctrl_left+space"),
            0,
            ending(),
        ))
    });
    assert_eq!(
        problems,
        vec![Problem::KeyTwice {
            circle: 2,
            exits: ["x4".to_string(), "x6".to_string()],
        }]
    );
    assert_eq!(problems[0].code(), "key-twice");
}

#[test]
fn a_release_without_a_press() {
    let problems = problems_with(|w| {
        w.exits
            .push(exit("x6", 2, On::Release, Some("f5"), 2, vec![]))
    });
    assert_eq!(
        problems,
        vec![Problem::ReleaseWithoutPress {
            exit: "x6".to_string()
        }]
    );
}

#[test]
fn time_where_no_key_is_down() {
    let problems = problems_with(|w| {
        w.exits
            .push(exit("x6", 2, On::Time, Some("ctrl+space"), 2, vec![]))
    });
    assert_eq!(
        problems,
        vec![Problem::TimeWhereNoneRuns {
            exit: "x6".to_string()
        }]
    );
}

#[test]
fn time_at_rest() {
    let problems = problems_with(|w| {
        w.exits
            .push(exit("x6", 0, On::Time, Some("ctrl+space"), 0, vec![]))
    });
    assert_eq!(
        problems,
        vec![Problem::TimeWhereNoneRuns {
            exit: "x6".to_string()
        }]
    );
}

#[test]
fn a_circle_without_a_way_to_rest() {
    let problems = problems_with(|w| {
        w.exits
            .push(exit("x6", 2, On::Press, Some("f6"), 4, vec![]));
    });
    assert_eq!(problems, vec![Problem::NoWayToRest { circle: 4 }]);
}

#[test]
fn a_circle_no_way_reaches() {
    let problems = problems_with(|w| {
        w.exits
            .push(exit("x6", 5, On::Press, Some("f7"), 0, vec![]));
    });
    assert_eq!(problems, vec![Problem::Unreachable { circle: 5 }]);
}

#[test]
fn a_step_without_what_it_needs() {
    let problems = problems_with(|w| {
        w.exits.push(exit(
            "x6",
            2,
            On::Press,
            Some("f8"),
            2,
            vec![Step::with_key(Action::SendKey, "Enter")],
        ))
    });
    assert_eq!(
        problems,
        vec![Problem::StepNeeds {
            exit: "x6".to_string(),
            step: 0,
            need: Need::Inserted,
        }]
    );
}

#[test]
fn two_ways_into_a_circle_in_different_phases() {
    let problems = problems_with(|w| {
        w.exits
            .push(exit("x6", 0, On::Press, Some("f9"), 2, vec![]))
    });
    assert_eq!(problems, vec![Problem::PhaseConflict { circle: 2 }]);
}

#[test]
fn a_way_to_rest_that_leaves_the_recording_running() {
    let problems = problems_with(|w| {
        w.exits
            .push(exit("x6", 2, On::Press, Some("f9"), 0, vec![]))
    });
    assert_eq!(
        problems,
        vec![Problem::RecordingLeftRunning {
            exit: "x6".to_string()
        }]
    );
}

/// Also into another circle no recording runs in (⌃F9 leads there and
/// back): the box that takes the recording along is named, not the circle.
#[test]
fn a_way_to_another_circle_without_a_recording_that_leaves_one_running() {
    let problems = problems_with(|w| {
        w.exits.extend([
            exit("x6", 0, On::Press, Some("ctrl+f9"), 4, vec![]),
            exit("x7", 4, On::Press, Some("ctrl+f9"), 0, vec![]),
            exit("x8", 2, On::Press, Some("ctrl+f9"), 4, vec![]),
        ])
    });
    assert_eq!(
        problems,
        vec![Problem::RecordingLeftRunning {
            exit: "x8".to_string()
        }]
    );
}

/// A circle of a recording entered from rest without one, whose own box
/// needs none and only leads on to where the recording ends.
#[test]
fn a_way_without_a_recording_into_a_circle_before_the_one_that_ends_it() {
    let problems = problems_with(|w| {
        w.exits.extend([
            exit("x6", 0, On::Press, Some("ctrl+f9"), 4, vec![]),
            exit("x7", 4, On::Press, Some("ctrl+f8"), 2, vec![]),
            exit("x8", 2, On::Press, Some("ctrl+f8"), 4, vec![]),
        ])
    });
    assert_eq!(
        problems,
        vec![
            Problem::PhaseConflict { circle: 2 },
            Problem::PhaseConflict { circle: 4 }
        ]
    );
}

#[test]
fn a_press_without_a_key() {
    let problems = problems_with(|w| w.exits.push(exit("x6", 2, On::Press, None, 2, vec![])));
    assert_eq!(
        problems,
        vec![Problem::MissingKey {
            exit: "x6".to_string()
        }]
    );
}

#[test]
fn an_event_this_version_doesn_t_know() {
    let problems = problems_with(|w| {
        w.exits.push(exit(
            "x6",
            2,
            On::Unknown("double_tap".to_string()),
            Some("f9"),
            2,
            vec![],
        ))
    });
    assert_eq!(
        problems,
        vec![Problem::UnknownEvent {
            exit: "x6".to_string()
        }]
    );
}

#[test]
fn an_action_this_version_doesn_t_know() {
    let problems = problems_with(|w| {
        w.exits.push(exit(
            "x6",
            2,
            On::Press,
            Some("f9"),
            2,
            vec![Step::of(Action::Unknown("speak_aloud".to_string()))],
        ))
    });
    assert_eq!(
        problems,
        vec![Problem::UnknownStep {
            exit: "x6".to_string(),
            step: 0
        }]
    );
}

/// What step `step` of an exit from circle `from` with `steps` to `to`
/// lacks, in a base with a secret recording on F1 beside it.
fn needs(from: u32, steps: Vec<Step>, to: u32, context: CheckContext) -> Vec<Need> {
    let mut workflow = base();
    workflow.exits.extend([
        exit(
            "s1",
            0,
            On::Press,
            Some("f1"),
            4,
            vec![Step::of(Action::StartSecret)],
        ),
        exit(
            "s2",
            4,
            On::Time,
            Some("f1"),
            3,
            vec![Step::of(Action::RevealRecording)],
        ),
        exit(
            "s3",
            4,
            On::Release,
            Some("f1"),
            0,
            vec![Step::of(Action::DiscardRecording)],
        ),
        exit("x6", from, On::Press, Some("f9"), to, steps),
    ]);
    // The base's held circle 3 is reached with F1 down as well.
    workflow
        .exits
        .push(exit("s4", 3, On::Release, Some("f1"), 0, ending()));
    check(&workflow, &context)
        .into_iter()
        .filter(|problem| problem.is_error() || matches!(problem, Problem::StepNeeds { .. }))
        .map(|problem| match problem {
            Problem::StepNeeds { exit, need, .. } if exit == "x6" => need,
            other => panic!("another problem: {other:?}"),
        })
        .collect()
}

fn steps(actions: &[Action]) -> Vec<Step> {
    actions.iter().cloned().map(Step::of).collect()
}

#[test]
fn each_action_needs_what_table_1a_says() {
    use Action::*;
    let mac = on_macos();
    let cases: Vec<(u32, Vec<Step>, u32, Vec<Need>)> = vec![
        (2, steps(&[StartRecording]), 2, vec![Need::NoRecording]),
        (2, steps(&[RevealRecording]), 2, vec![Need::SecretRecording]),
        (0, steps(&[DiscardRecording]), 0, vec![Need::AnyRecording]),
        (
            4,
            vec![Step::with_key(PassKey, "f1")],
            4,
            vec![Need::Discarded],
        ),
        (
            4,
            vec![Step::of(DiscardRecording), Step::of(PassKey)],
            0,
            vec![Need::Parameter("key")],
        ),
        (
            4,
            steps(&[StopRecording, Recognize, History]),
            0,
            vec![Need::ShownRecording],
        ),
        (2, steps(&[Recognize]), 2, vec![Need::Stopped]),
        (
            2,
            steps(&[StopRecording, Recognize, Recognize, History]),
            0,
            vec![Need::Once],
        ),
        (2, steps(&[StopRecording]), 0, vec![Need::Recognize]),
        (
            2,
            steps(&[StopRecording, Recognize, Insert]),
            0,
            vec![Need::History],
        ),
        (
            2,
            steps(&[
                StopRecording,
                Recognize,
                PostProcessWithInstruction,
                History,
            ]),
            0,
            vec![Need::InstructionRecording],
        ),
        (
            2,
            steps(&[StopRecording, Recognize, History, Insert, Clipboard]),
            0,
            vec![Need::InsertOrClipboard],
        ),
        (
            2,
            steps(&[StopRecording, Recognize, History, Clipboard])
                .into_iter()
                .chain([Step::with_key(SendKey, "Enter")])
                .collect(),
            0,
            vec![Need::Inserted],
        ),
        (
            2,
            steps(&[StopRecording, Recognize, History, TypeText]),
            0,
            vec![Need::Delivered, Need::Parameter("text")],
        ),
        (2, steps(&[PostProcess]), 2, vec![Need::Recognized]),
    ];
    for (from, steps, to, expected) in cases {
        let what = format!("{steps:?}");
        assert_eq!(needs(from, steps, to, mac.clone()), expected, "{what}");
    }
}

#[test]
fn a_key_before_the_text_and_a_text_between_keys_are_freer_orders() {
    use Action::*;
    let mac = on_macos();
    let recognized = || steps(&[StopRecording, Recognize, History]);
    let freer: Vec<Vec<Step>> = vec![
        // Tab, then the text.
        recognized()
            .into_iter()
            .chain([Step::with_key(SendKey, "Tab"), Step::of(Insert)])
            .collect(),
        // The text, a key, a text, a key.
        recognized()
            .into_iter()
            .chain([
                Step::of(Insert),
                Step::with_key(SendKey, "Tab"),
                Step::type_text("Kind regards"),
                Step::with_key(SendKey, "Enter"),
            ])
            .collect(),
        // A text before the clipboard's text.
        recognized()
            .into_iter()
            .chain([Step::type_text("> "), Step::of(Clipboard)])
            .collect(),
    ];
    for steps in freer {
        let what = format!("{steps:?}");
        assert_eq!(
            needs(2, steps, 0, mac.clone()),
            Vec::<Need>::new(),
            "{what}"
        );
    }
    // A key before the clipboard's text is still none: it goes only where
    // a text goes in.
    let before_clipboard = recognized()
        .into_iter()
        .chain([Step::with_key(SendKey, "Tab"), Step::of(Clipboard)])
        .collect();
    assert_eq!(needs(2, before_clipboard, 0, mac), vec![Need::Inserted]);
}

#[test]
fn nothing_of_the_text_s_way_after_going_on_to_the_instruction() {
    use Action::*;
    let mut workflow = base();
    workflow.exits.extend([
        exit(
            "x6",
            2,
            On::Press,
            Some("tab"),
            6,
            steps(&[StopRecording, Recognize, StartInstruction, History]),
        ),
        exit(
            "x7",
            6,
            On::Press,
            Some("return"),
            0,
            steps(&[
                StopRecording,
                Recognize,
                PostProcessWithInstruction,
                History,
                Insert,
            ]),
        ),
    ]);
    assert_eq!(
        check(&workflow, &on_macos()),
        vec![Problem::StepNeeds {
            exit: "x6".to_string(),
            step: 3,
            need: Need::NotOnToInstruction,
        }]
    );
}

#[test]
fn a_secret_recording_that_goes_to_rest_neither_shown_nor_discarded() {
    assert_eq!(
        needs(4, vec![], 0, on_macos()),
        vec![Need::RevealedOrDiscarded]
    );
}

#[test]
fn a_key_goes_on_only_where_the_system_hands_it_on() {
    let pass = vec![
        Step::of(Action::DiscardRecording),
        Step::with_key(Action::PassKey, "f1"),
    ];
    assert_eq!(needs(4, pass.clone(), 0, on_macos()), vec![]);
    for (platform, library) in [
        (KeyPlatform::Windows, KeyboardImplementation::HandyKeys),
        (KeyPlatform::Macos, KeyboardImplementation::Tauri),
        (KeyPlatform::Linux, KeyboardImplementation::HandyKeys),
    ] {
        assert_eq!(
            needs(4, pass.clone(), 0, CheckContext::new(platform, library)),
            vec![Need::PassingKeys],
            "{platform:?} {library:?}"
        );
        // A hint: nothing hands the key on here, and the rest runs.
        let problem = Problem::StepNeeds {
            exit: "x4".to_string(),
            step: 1,
            need: Need::PassingKeys,
        };
        assert!(!problem.is_error());
    }
}

#[test]
fn every_problem_has_its_code() {
    let problem = Problem::StepNeeds {
        exit: "x4".to_string(),
        step: 2,
        need: Need::History,
    };
    assert_eq!(problem.code(), "step-needs");
    assert_eq!(
        Problem::UnknownPieceRule { exit: None }.code(),
        "unknown-piece-rule"
    );
}

#[test]
fn an_exit_s_id_twice() {
    let problems = problems_with(|w| {
        w.exits
            .push(exit("x4", 2, On::Command, Some(TOGGLE), 0, ending()))
    });
    assert_eq!(
        problems,
        vec![Problem::ExitTwice {
            exit: "x4".to_string()
        }]
    );
}

#[test]
fn a_circle_whose_way_to_rest_needs_a_key_that_isn_t_down() {
    // The command leads into circle 3, whose only way out is ⌃Space's
    // release, while no key is down.
    let problems = problems_with(|w| {
        w.exits.push(exit(
            "x6",
            0,
            On::Command,
            Some(TOGGLE),
            3,
            vec![Step::of(Action::StartRecording)],
        ))
    });
    assert_eq!(problems, vec![Problem::NoWayToRest { circle: 3 }]);
}

#[test]
fn a_key_that_doesn_t_read_as_a_combination() {
    for (on, keys) in [
        (On::Press, "shift+nokey"),
        (On::Release, OTHER_KEY),
        (On::Time, "ctrl+banana"),
    ] {
        let problems = problems_with(|w| {
            w.exits
                .push(exit("x6", 2, on.clone(), Some(keys), 2, vec![]))
        });
        assert_eq!(
            problems,
            vec![Problem::UnreadableKey {
                exit: "x6".to_string()
            }],
            "{on:?} {keys}"
        );
    }
}

#[test]
fn a_command_this_version_doesn_t_know() {
    let problems = problems_with(|w| {
        w.exits.push(exit(
            "x6",
            2,
            On::Command,
            Some("toggle_twice"),
            0,
            ending(),
        ))
    });
    assert_eq!(
        problems,
        vec![Problem::UnknownCommand {
            exit: "x6".to_string()
        }]
    );
}

#[test]
fn a_piece_rule_this_version_doesn_t_know() {
    let archived = || After::Unknown("archived".to_string());
    let problems =
        problems_with(|w| w.defaults.pieces.context.as_mut().unwrap().after = Some(archived()));
    assert_eq!(problems, vec![Problem::UnknownPieceRule { exit: None }]);
    let problems = problems_with(|w| {
        w.exits[3].pieces = Some(PiecesOverride {
            text: Some(RuleOverride {
                after: Some(archived()),
                ..RuleOverride::default()
            }),
            ..PiecesOverride::default()
        })
    });
    assert_eq!(
        problems,
        vec![Problem::UnknownPieceRule {
            exit: Some("x4".to_string())
        }]
    );
}

#[test]
fn a_prompt_the_library_doesn_t_hold() {
    let mut workflow = base();
    workflow.exits[3].steps.insert(
        2,
        Step {
            prompt_id: Some("mail_reply".to_string()),
            ..Step::of(Action::PostProcess)
        },
    );
    let mut context = on_macos();
    assert_eq!(check(&workflow, &context), vec![], "prompts unchecked");
    context.prompts = Some(["mail_reply".to_string()].into());
    assert_eq!(check(&workflow, &context), vec![]);
    context.prompts = Some(["summary".to_string()].into());
    assert_eq!(
        check(&workflow, &context),
        vec![Problem::UnknownPrompt {
            exit: "x4".to_string(),
            step: 2
        }]
    );
}

#[test]
fn a_held_key_s_modifier_may_go_up_and_its_main_key_may_not_go_down_again() {
    // In circle 3 ⌃Space is down: ⌃ may come up (an exit that waits for
    // it is fine), and ↩ may go down without ⌃.
    let problems = problems_with(|w| {
        w.exits
            .push(exit("x6", 3, On::Release, Some("ctrl"), 3, vec![]));
        w.exits
            .push(exit("x7", 3, On::Press, Some("return"), 0, ending()));
    });
    assert_eq!(problems, vec![]);
    // Space can't go down again while it is down: the exit is never taken,
    // and its circle never reached.
    let problems = problems_with(|w| {
        w.exits
            .push(exit("x6", 3, On::Press, Some("shift+space"), 4, vec![]));
        w.exits
            .push(exit("x7", 4, On::Release, Some("shift+space"), 3, vec![]));
    });
    assert_eq!(problems, vec![Problem::Unreachable { circle: 4 }]);
}

#[test]
fn what_the_checks_let_through_the_run_takes() {
    // Second review 6: right ⌃+F6 pressed, the only exit waits for left
    // ⌃+F6 to go up. The checks and the run compare keys alike: the main
    // key F6 goes up, so the exit is taken, and nothing hangs.
    let mut workflow = Workflow::new(300);
    workflow.exits = vec![
        exit(
            "x1",
            0,
            On::Press,
            Some("ctrl_right+f6"),
            1,
            vec![Step::of(Action::StartRecording)],
        ),
        exit("x2", 1, On::Release, Some("ctrl_left+f6"), 0, ending()),
    ];
    assert_eq!(check(&workflow, &on_macos()), vec![]);
    let taken = super::sequences::play1(
        &workflow,
        &[
            super::sequences::Key::Down(0, "ctrl_right+f6"),
            super::sequences::Key::Up(500, "ctrl_right+f6"),
        ],
    );
    assert_eq!(taken.last().map(|taken| taken.to), Some(REST), "{taken:?}");
    assert_eq!(taken.len(), 2);
}

#[test]
fn the_text_inserted_before_it_is_post_processed_is_a_hint() {
    // Second review 16.
    let problems = problems_with(|w| {
        w.exits[3].steps = [
            Action::StopRecording,
            Action::Recognize,
            Action::History,
            Action::Insert,
            Action::PostProcess,
        ]
        .into_iter()
        .map(Step::of)
        .collect()
    });
    assert_eq!(
        problems,
        vec![Problem::InsertBeforePostProcess {
            exit: "x4".to_string(),
            step: 4
        }]
    );
    assert_eq!(problems[0].code(), "insert-before-post-process");
    assert_eq!(errors(&problems), Vec::<&Problem>::new());
}

#[test]
fn a_hint_lets_the_workflow_run_and_an_error_doesn_t() {
    // Second review 7: a prompt that is gone, a key this system doesn't
    // register, an insert before the post-processing and pieces' rules
    // written in part are hints; everything else is an error.
    let hints = [
        Problem::UnknownPrompt {
            exit: "x4".to_string(),
            step: 2,
        },
        Problem::NotOnThisSystem {
            exit: "x4".to_string(),
        },
        Problem::InsertBeforePostProcess {
            exit: "x4".to_string(),
            step: 4,
        },
        Problem::PiecesInPart,
        // A person may take every box away; "Back to Rest" leads out.
        Problem::NoWayToRest { circle: 1 },
        Problem::TimeNotAlways {
            exit: "x4".to_string(),
        },
    ];
    for hint in &hints {
        assert_eq!(hint.severity(), Severity::Hint, "{hint:?}");
        assert!(!hint.is_error());
    }
    let some_errors = [
        Problem::KeyTwice {
            circle: 1,
            exits: ["a".to_string(), "b".to_string()],
        },
        Problem::Unreachable { circle: 1 },
        Problem::TimeWhereNoneRuns {
            exit: "x4".to_string(),
        },
        Problem::UnknownStep {
            exit: "x4".to_string(),
            step: 0,
        },
    ];
    for error in &some_errors {
        assert_eq!(error.severity(), Severity::Error, "{error:?}");
    }
    let all: Vec<Problem> = hints.iter().chain(&some_errors).cloned().collect();
    assert_eq!(errors(&all).len(), some_errors.len());
}

#[test]
fn a_key_this_system_doesn_t_register_is_a_hint_and_stays() {
    // Second review 5: F8 alone starts on Windows with handy-keys, which
    // doesn't register a key without Ctrl, Alt or Win there at rest. In the
    // recording, where its press ends, it is registered as the end on its
    // combination is today (A239, 1).
    let mut workflow = base();
    for exit in &mut workflow.exits {
        if exit.keys.as_deref() == Some("ctrl+space") {
            exit.keys = Some("f8".to_string());
        }
    }
    let windows = CheckContext::new(KeyPlatform::Windows, KeyboardImplementation::HandyKeys);
    assert_eq!(
        check(&workflow, &windows),
        vec![Problem::NotOnThisSystem {
            exit: "x1".to_string()
        },]
    );
    assert_eq!(check(&workflow, &on_macos()), vec![]);
}

#[test]
fn a_steps_own_value_must_be_a_known_parameter_of_its_action_and_its_kind() {
    use super::super::step_values::Wrong;
    use serde_json::json;
    // x4's steps: stop, recognize, history, insert.
    let with = |step: usize, name: &str, value: serde_json::Value| {
        let mut workflow = base();
        workflow.exits[3].steps[step]
            .values
            .insert(name.to_string(), value);
        check(&workflow, &on_macos())
    };
    let problem = |step: usize, name: &str, wrong: Wrong| Problem::StepValue {
        exit: "x4".to_string(),
        step,
        name: name.to_string(),
        wrong,
    };
    assert_eq!(with(1, "selected_model", json!("parakeet-ultra")), vec![]);
    assert_eq!(with(3, "paste_method", json!("direct")), vec![]);
    assert_eq!(with(0, "audio_feedback", json!(false)), vec![]);
    for (step, name, value, wrong) in [
        (
            1,
            "selected_modell",
            json!("parakeet-ultra"),
            Wrong::Unknown,
        ),
        (1, "post_process_mode", json!("always"), Wrong::Unknown),
        (1, "end_keys", json!([]), Wrong::Unknown),
        (
            3,
            "selected_model",
            json!("parakeet-ultra"),
            Wrong::NotOfAction,
        ),
        (1, "paste_method", json!("direct"), Wrong::NotOfAction),
        (2, "done_sound", json!(true), Wrong::NotOfAction),
        (3, "paste_method", json!("sideways"), Wrong::Kind),
        (1, "spoken_languages", json!("de"), Wrong::Kind),
        (1, "language_detection_window_secs", json!(-1), Wrong::Kind),
    ] {
        let problems = with(step, name, value);
        assert_eq!(problems, vec![problem(step, name, wrong.clone())], "{name}");
        assert!(problems[0].is_error(), "{name}");
    }
    assert_eq!(
        with(1, "selected_modell", json!(1))[0].code(),
        "unknown-step-value"
    );
    assert_eq!(
        with(3, "selected_model", json!("x"))[0].code(),
        "step-value-not-of-action"
    );
    assert_eq!(
        with(3, "paste_method", json!(1))[0].code(),
        "step-value-of-wrong-kind"
    );
}

#[test]
fn a_prompt_or_earlier_dictations_only_on_a_step_that_post_processes() {
    use super::super::step_values::Wrong;
    let mut workflow = base();
    workflow.exits[3].steps[3].prompt_id = Some("diktat_de".to_string());
    workflow.exits[3].steps[1].earlier_dictations = Some(true);
    let problems = check(&workflow, &on_macos());
    assert_eq!(
        problems,
        vec![
            Problem::StepValue {
                exit: "x4".to_string(),
                step: 1,
                name: "earlier_dictations".to_string(),
                wrong: Wrong::NotOfAction,
            },
            Problem::StepValue {
                exit: "x4".to_string(),
                step: 3,
                name: "prompt_id".to_string(),
                wrong: Wrong::NotOfAction,
            },
        ]
    );
    assert!(problems.iter().all(Problem::is_error));
}

// ---- A spoken instruction from rest (A8 without a dictation before) -------

/// F8 starts the spoken instruction at rest: tapped, its next press sends
/// it; held, its release does.
fn instruction_from_rest(ending_with: Action) -> Workflow {
    instruction_from_rest_on("f8", ending_with)
}

/// [`instruction_from_rest`] on `key` instead of F8.
fn instruction_from_rest_on(key: &str, ending_with: Action) -> Workflow {
    use Action::*;
    let send = || {
        steps(&[
            StopRecording,
            Recognize,
            ending_with.clone(),
            History,
            Insert,
        ])
    };
    let mut workflow = base();
    workflow.exits.extend([
        exit("i1", 0, On::Press, Some(key), 6, steps(&[StartInstruction])),
        exit("i2", 6, On::Release, Some(key), 7, vec![]),
        exit("i3", 6, On::Time, Some(key), 8, vec![]),
        exit("i4", 7, On::Press, Some(key), 0, send()),
        exit("i5", 8, On::Release, Some(key), 0, send()),
    ]);
    workflow
}

#[test]
fn a_spoken_instruction_may_start_at_rest() {
    let workflow = instruction_from_rest(Action::PostProcessWithInstruction);
    for context in super::every_context() {
        let errors: Vec<Problem> = check(&workflow, &context)
            .into_iter()
            .filter(Problem::is_error)
            .collect();
        assert_eq!(errors, vec![], "{context:?}");
    }
    assert_eq!(check(&workflow, &on_macos()), vec![]);
    assert_eq!(
        super::super::checks::phases_of(&workflow).get(&6),
        Some(&Phase::Instruction)
    );
}

#[test]
fn an_instruction_from_rest_is_never_post_processed_without_it() {
    // A9 needs a recording of a text: there is none.
    let problems = check(&instruction_from_rest(Action::PostProcess), &on_macos());
    assert_eq!(
        problems,
        vec![
            Problem::StepNeeds {
                exit: "i4".to_string(),
                step: 2,
                need: Need::TextRecording,
            },
            Problem::StepNeeds {
                exit: "i5".to_string(),
                step: 2,
                need: Need::TextRecording,
            },
        ]
    );
}

#[test]
fn a_second_instruction_after_one_from_rest_is_an_error() {
    use Action::*;
    let mut workflow = instruction_from_rest(PostProcessWithInstruction);
    workflow.exits.extend([
        exit(
            "i6",
            7,
            On::Press,
            Some("tab"),
            9,
            steps(&[StopRecording, Recognize, StartInstruction]),
        ),
        exit("i7", 9, On::Press, Some("tab"), 0, ending()),
    ]);
    let errors: Vec<Problem> = check(&workflow, &on_macos())
        .into_iter()
        .filter(Problem::is_error)
        .collect();
    assert!(
        errors.contains(&Problem::StepNeeds {
            exit: "i6".to_string(),
            step: 2,
            need: Need::TextRecording,
        }),
        "{errors:?}"
    );
}

#[test]
fn an_instruction_from_rest_is_started_only_where_nothing_records() {
    use Action::*;
    let mut workflow = instruction_from_rest(PostProcessWithInstruction);
    // A press during the base's recording that starts an instruction
    // without stopping and recognizing the text first.
    workflow.exits.extend([
        exit(
            "i6",
            2,
            On::Press,
            Some("f9"),
            10,
            steps(&[StartInstruction]),
        ),
        exit("i7", 10, On::Press, Some("f9"), 0, ending()),
    ]);
    let errors: Vec<Problem> = check(&workflow, &on_macos())
        .into_iter()
        .filter(Problem::is_error)
        .collect();
    assert!(
        errors.contains(&Problem::StepNeeds {
            exit: "i6".to_string(),
            step: 0,
            need: Need::Recognized,
        }),
        "{errors:?}"
    );
}

#[test]
fn an_instruction_from_rest_in_a_profile_that_never_post_processes_is_a_hint() {
    let workflow = instruction_from_rest(Action::PostProcessWithInstruction);
    let context = on_macos().never_post_processing();
    let problems = check(&workflow, &context);
    assert_eq!(
        problems,
        vec![Problem::InstructionAsDictation {
            exit: "i1".to_string()
        }]
    );
    assert_eq!(problems[0].code(), "instruction-as-dictation");
    assert_eq!(problems[0].severity(), Severity::Hint);
    // The lists' workflow never starts an instruction at rest.
    assert!(!check(&base(), &context)
        .iter()
        .any(|problem| matches!(problem, Problem::InstructionAsDictation { .. })));
}

#[test]
fn on_linux_the_instruction_from_rest_ends_by_its_own_key_and_a_key_only_a_recording_registers_is_a_hint(
) {
    use crate::append_text::KeyPlatform::Linux;
    use crate::settings::KeyboardImplementation::{HandyKeys, Tauri};
    let workflow = instruction_from_rest_on("alt+shift+i", Action::PostProcessWithInstruction);
    for library in [HandyKeys, Tauri] {
        let context = CheckContext::new(Linux, library);
        // F8 is registered at rest, so its press during the instruction is
        // too.
        let i4 = workflow.exits.iter().find(|exit| exit.id == "i4").unwrap();
        assert!(
            super::super::registration::registers(&workflow, i4, Linux, library),
            "{library:?}"
        );
        assert_eq!(check(&workflow, &context), vec![], "{library:?}");
    }
    // An end on Return alone: nothing registers it during a recording on
    // Linux. The checks say so as a hint; Escape still ends the recording.
    let mut on_return = workflow.clone();
    for exit in &mut on_return.exits {
        if exit.id == "i4" {
            exit.keys = Some("return".to_string());
        }
    }
    assert_eq!(
        check(&on_return, &CheckContext::new(Linux, HandyKeys)),
        vec![Problem::NotOnThisSystem {
            exit: "i4".to_string()
        }]
    );
}

#[test]
fn the_names_are_checked_right_after_the_recognition_and_nowhere_else() {
    use Action::*;
    let right = problems_with(|w| {
        w.exits[3].steps = steps(&[StopRecording, Recognize, CheckNames, History, Insert])
    });
    assert_eq!(right, vec![]);
    for (actions, step) in [
        (
            &[StopRecording, Recognize, History, CheckNames, Insert][..],
            3,
        ),
        (
            &[StopRecording, CheckNames, Recognize, History, Insert][..],
            1,
        ),
        (
            &[
                StopRecording,
                Recognize,
                CheckNames,
                CheckNames,
                History,
                Insert,
            ][..],
            3,
        ),
    ] {
        let problems = problems_with(|w| w.exits[3].steps = steps(actions));
        assert_eq!(
            problems,
            vec![Problem::CheckNamesPlace {
                exit: "x4".to_string(),
                step
            }],
            "{actions:?}"
        );
        assert_eq!(problems[0].code(), "check-names-place");
        assert!(problems[0].is_error());
    }
}

#[test]
fn the_names_are_never_checked_beside_a_post_processing() {
    use Action::*;
    let problems = problems_with(|w| {
        w.exits[3].steps = steps(&[
            StopRecording,
            Recognize,
            CheckNames,
            PostProcess,
            History,
            Insert,
        ])
    });
    assert_eq!(
        problems,
        vec![Problem::CheckNamesBesidePostProcess {
            exit: "x4".to_string(),
            step: 2
        }]
    );
    assert_eq!(problems[0].code(), "check-names-beside-post-process");
    assert!(problems[0].is_error());
}

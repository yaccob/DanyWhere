//! A box that doesn't run where its state is come to isn't there: its key goes
//! to the app in front, and every other box runs on.

use super::*;
use crate::workflow::TOGGLE;

/// F7 starts a recording as it is let go of, and ends it; F8 starts one too,
/// and its release is drawn during the recording.
fn dictation(more: &[Exit]) -> Workflow {
    let start = || vec![Step::of(Action::StartRecording)];
    let mut exits = vec![
        exit("f7 starts", 0, On::Press, Some("f7"), 1, start()),
        exit("f7 up", 1, On::Release, Some("f7"), 2, Vec::new()),
        exit("f8 starts", 0, On::Press, Some("f8"), 2, start()),
        exit("f7 ends", 2, On::Press, Some("f7"), 3, ending()),
        exit(
            "f7 up at the end",
            3,
            On::Release,
            Some("f7"),
            0,
            Vec::new(),
        ),
    ];
    exits.extend_from_slice(more);
    workflow_of(exits)
}

fn run(more: &[Exit]) -> Run {
    let workflow = dictation(more);
    let mut run = Run::of(&workflow);
    let runnable = Arc::new(Runnable::of(&workflow));
    run.evaluator = run.evaluator.where_they_run(runnable);
    run
}

const DEAD_END: u32 = 9;

#[test]
fn the_press_of_a_box_that_leaves_its_key_down_at_rest_goes_to_the_app_in_front() {
    let mut run = run(&[exit("x", 2, On::Press, Some("f9"), 0, ending())]);
    run.press("f7");
    run.release("f7");
    let answer = run.press("f9");
    assert_eq!((acts(&answer), answer.to_app), (Vec::new(), true));
    assert_eq!(run.place.state, 2, "the recording goes on");
    run.release("f9");
    assert_eq!(run.press("f7").taken, ["f7 ends"]);
}

#[test]
fn a_hold_time_a_release_and_a_command_into_a_dead_end_lead_nowhere() {
    let mut held = run(&[exit("x", 1, On::Time, Some("f7"), DEAD_END, Vec::new())]);
    held.press("f7");
    assert_eq!(held.place.state, 1);
    assert_eq!(held.hold("f7").taken, Vec::<String>::new(), "the hold time");
    assert_eq!(held.release("f7").taken, ["f7 up"]);

    let x = exit("x", 2, On::Release, Some("f8"), DEAD_END, Vec::new());
    let mut let_go = run(&[x]);
    let_go.press("f8");
    assert_eq!(
        let_go.release("f8").taken,
        Vec::<String>::new(),
        "the release"
    );
    assert_eq!(let_go.press("f7").taken, ["f7 ends"]);

    let x = exit("x", 2, On::Command, Some(TOGGLE), DEAD_END, Vec::new());
    let mut commanded = run(&[x]);
    commanded.press("f7");
    commanded.release("f7");
    let answer = commanded.does(Happening::Command(TOGGLE.to_string()));
    assert_eq!(answer.taken, Vec::<String>::new(), "the command");
    assert_eq!(commanded.press("f7").taken, ["f7 ends"]);
}

/// With F8 still down the end by F7 would leave it down at rest, or wait there
/// for ever.
#[test]
fn a_box_runs_on_the_way_it_comes_to_rest_and_not_on_the_other() {
    let f8_up = |state| {
        exit(
            if state == 2 { "f8 up" } else { "f8 up later" },
            state,
            On::Release,
            Some("f8"),
            state,
            Vec::new(),
        )
    };
    let mut run = run(&[f8_up(2), f8_up(3)]);
    run.press("f8");
    assert!(run.press("f7").to_app, "while F8 is down");
    run.release("f7");
    run.release("f8");
    assert_eq!(run.press("f7").taken, ["f7 ends"]);
    run.release("f7");
    assert_eq!(run.place.state, REST);
}

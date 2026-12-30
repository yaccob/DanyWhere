//! The neighbours of a state two ways lead into: ways taken away, more than one
//! with a recording, an end that stays in the state, a cancel.

use super::*;
use crate::workflow::rules::Recording;

fn without(workflow: &Workflow, ids: &[&str]) -> Workflow {
    let mut left = workflow.clone();
    let before = left.exits.len();
    left.exits.retain(|exit| !ids.contains(&exit.id.as_str()));
    assert_eq!(left.exits.len() + ids.len(), before, "setup: {ids:?}");
    left
}

fn with(workflow: &Workflow, boxes: &[Drawn]) -> Workflow {
    let mut more = workflow.clone();
    more.exits.extend(flow(boxes).exits);
    more
}

fn run_of(workflow: &Workflow) -> Evaluator {
    Evaluator::of(workflow).where_they_run(Arc::new(Runnable::of(workflow)))
}

/// The number each drawn state of `circle` is called by, by its recording.
fn numbers(workflow: &Workflow, circle: u32) -> Vec<(StatePhase, u32)> {
    let drawn = diagram(workflow);
    let states = states(&drawn, circle).into_iter();
    let mut found: Vec<_> = states
        .map(|state| (state.phase, state.number.unwrap_or(circle)))
        .collect();
    found.sort_by_key(|(phase, _)| *phase as u8);
    found
}

/// The key of the end is the app's in front where nothing is recorded.
#[test]
fn a_key_is_the_workflows_only_on_the_way_it_does_something_on() {
    let workflow = both_ways(START);
    let evaluator = run_of(&workflow);
    let takes = |place: &Place, keys: &str| {
        let exit = evaluator.pressed_exit(place, keys, |_| false);
        exit.map(|exit| exit.id.clone())
    };
    let (_, records) = taps(&workflow, &["f1", "f2"]);
    let (_, rests) = taps(&workflow, &["f1", "f3"]);
    assert_eq!((records.state, rests.state), (4, 4));
    assert_eq!(takes(&records, "f4").as_deref(), Some("4 press f4"));
    assert_eq!(takes(&records, "f5"), None);
    assert_eq!(takes(&rests, "f4"), None);
    assert_eq!(takes(&rests, "f5").as_deref(), Some("4 press f5"));
}

/// One of the two ways is taken away: the state is there once, and what only
/// the other way needed says that it doesn't run.
#[test]
fn a_way_taken_away_leaves_the_state_of_the_other_one() {
    let workflow = both_ways(START);
    for (gone, phase, dead) in [
        (["2 press f3", "5 release f3"], Text, "4 press f5"),
        (["2 press f2", "3 release f2"], Idle, "4 press f4"),
    ] {
        let mut left = without(&workflow, &gone);
        keep_seen(&workflow, &mut left);
        assert_eq!(phases(&diagram(&left), 4), [phase], "{gone:?}");
        let dead_there = not_running(&left).into_iter();
        let mut dead_there = dead_there.filter(|(id, _)| id.starts_with("4 "));
        assert_eq!(dead_there.next(), Some((dead.to_string(), phase)));
        assert_eq!(dead_there.next(), None, "{gone:?}");
        let before = numbers(&workflow, 4);
        assert!(
            before.contains(&numbers(&left, 4)[0]),
            "{gone:?}: {before:?}"
        );
    }
}

/// An end that leads back into the state it leaves: recorded once, then the
/// state is the one without a recording.
#[test]
fn an_end_that_stays_in_its_state_ends_once() {
    let workflow = without(&both_ways(START), &["4 press f4"]);
    let workflow = with(&workflow, &[(4, On::Press, "f4", 4, END)]);
    let (taken, place) = taps(&workflow, &["f1", "f2", "f4", "f4"]);
    let ended = taken.iter().filter(|id| *id == "4 press f4").count();
    assert_eq!(ended, 1, "{taken:?}");
    assert_eq!((place.state, place.recording), (4, Recording::None));
    let (taken, place) = taps(&workflow, &["f1", "f2", "f4", "f5", "f4"]);
    assert!(taken.contains(&"8 press f4".to_string()), "{taken:?}");
    assert_eq!(place, Place::rest());
}

/// Two keys lead in with a recording of the text: one state for both.
#[test]
fn two_ways_with_the_same_recording_are_one_state() {
    let workflow = with(
        &both_ways(START),
        &[
            (2, On::Press, "f6", 9, START),
            (9, On::Release, "f6", 4, NOTHING),
        ],
    );
    assert_eq!(phases(&diagram(&workflow), 4), [Idle, Text]);
    for begins in ["f2", "f6"] {
        let (taken, place) = taps(&workflow, &["f1", begins, "f4"]);
        assert!(taken.contains(&"4 press f4".to_string()), "{taken:?}");
        assert_eq!(place, Place::rest(), "{begins}");
    }
}

/// The text on one way, the spoken instruction on the other.
#[test]
fn a_state_with_the_text_or_the_instruction_has_the_ends_of_each() {
    let spoken: &[Action] = &[
        Action::StopRecording,
        Action::Recognize,
        Action::PostProcessWithInstruction,
        Action::History,
        Action::Insert,
    ];
    let workflow = without(&both_ways(START), &["2 press f3"]);
    let workflow = with(
        &workflow,
        &[
            (2, On::Press, "f3", 5, &[Action::StartInstruction]),
            (4, On::Press, "f7", 9, spoken),
            (9, On::Release, "f7", 0, NOTHING),
        ],
    );
    assert_eq!(phases(&diagram(&workflow), 4), [Text, Instruction]);
    let (text, place) = taps(&workflow, &["f1", "f2", "f7"]);
    assert!(!text.contains(&"4 press f7".to_string()), "{text:?}");
    assert_eq!((place.state, place.recording), (4, Recording::Text));
    let (instruction, place) = taps(&workflow, &["f1", "f3", "f7"]);
    assert!(instruction.contains(&"4 press f7".to_string()));
    assert_eq!(place, Place::rest());
}

/// Cancelled in the state, the run is where the recording began, and nothing
/// is recorded there or on the next way into the state.
#[test]
fn a_cancel_in_the_state_leaves_no_recording_behind() {
    let workflow = both_ways(START);
    let evaluator = run_of(&workflow);
    let (_, records) = taps(&workflow, &["f1", "f2"]);
    let mut place = evaluator.step(&records, &Happening::Cancel, 9_000).place;
    assert_eq!((place.state, place.recording), (2, Recording::None));
    for (event, at_ms) in [
        (Happening::Press("f3".to_string()), 10_000),
        (Happening::Release("f3".to_string()), 10_050),
    ] {
        place = evaluator.step(&place, &event, at_ms).place;
    }
    assert_eq!((place.state, place.recording), (4, Recording::None));
    let answer = evaluator.step(&place, &Happening::Press("f4".to_string()), 11_000);
    assert!(answer.taken.is_empty() && answer.to_app, "{answer:?}");
}

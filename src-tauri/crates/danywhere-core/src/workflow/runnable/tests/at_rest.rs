//! A press that stays at rest and records nothing: its own key doesn't count as
//! down there, so it needs no state in between. The place of the run says it is
//! down, which must change nothing for any other box.

use super::*;
use crate::workflow::model::PRESSED_KEY;

const F9: Drawn = (0, On::Press, "f9", 0, SEND);
/// Its step presses the key of its exit ([`with_its_key`]).
const SEND: &[Action] = &[Action::SendKey];

/// `boxes`, each that sends a key sending its own.
fn with_its_key(boxes: &[Drawn]) -> Workflow {
    let mut workflow = flow(boxes);
    let steps = workflow.exits.iter_mut().flat_map(|exit| &mut exit.steps);
    for step in steps.filter(|step| step.action == Action::SendKey) {
        step.key = Some(PRESSED_KEY.to_string());
    }
    workflow
}

fn lacking(workflow: &Workflow) -> Vec<(String, Vec<Lacks>)> {
    let found = Runnable::of(workflow);
    let told = found.not_running().iter();
    told.map(|one| (one.id.clone(), one.lacks.clone()))
        .collect()
}

/// Whether the box `name` runs in its state while F9 is down, held so long.
fn runs_beside_f9(workflow: &Workflow, name: &str, held: bool) -> bool {
    let exit = workflow.exits.iter().find(|exit| exit.id == name).unwrap();
    let f9 = KeyDown {
        keys: "f9".to_string(),
        reported: "f9".to_string(),
        since_ms: 0,
        held,
        other: false,
        held_back: false,
        began: false,
        shows: false,
    };
    let place = Place {
        state: exit.from,
        down: vec![f9],
        ..Place::rest()
    };
    Runnable::of(workflow).runs(&place, exit.triggers().next().unwrap())
}

#[test]
fn a_press_that_stays_at_rest_and_records_nothing_runs() {
    let workflow = with_its_key(&[F9]);
    assert_eq!(lacking(&workflow), []);
    // Beside a dictation too, whose boxes go on as they are.
    let workflow = with_its_key(&[&DICTATION[..], &[F9]].concat());
    assert_eq!(lacking(&workflow), []);
}

// Nothing would end it: at rest no recording runs.
#[test]
fn a_press_that_stays_at_rest_and_records_doesnt_run() {
    for start in [
        Action::StartRecording,
        Action::StartSecret,
        Action::StartInstruction,
    ] {
        let steps = &[start.clone()][..];
        let workflow = flow(&[(0, On::Press, "f9", 0, steps)]);
        let told = [("0 press f9".to_string(), vec![no_end(0, &[])])];
        assert_eq!(lacking(&workflow), told, "{start:?}");
    }
    // Over before anybody could speak, it still lacks the state in between.
    let at_once = [START, END].concat();
    let dropped = [START, DISCARD].concat();
    for steps in [&at_once, &dropped] {
        let workflow = flow(&[(0, On::Press, "f9", 0, steps)]);
        let down = down_at_rest("f9", "0 press f9");
        let told = [("0 press f9".to_string(), vec![down])];
        assert_eq!(lacking(&workflow), told, "{steps:?}");
    }
}

// The exception is that press alone: one that comes to rest from a state leaves
// its key down there, whether it records or not.
#[test]
fn a_press_into_rest_from_a_state_still_lacks_the_state_in_between() {
    let boxes = [
        (0, On::Command, "toggle", 1, NOTHING),
        (1, On::Press, "f9", 0, SEND),
        (1, On::Command, "toggle", 0, NOTHING),
    ];
    let down = down_at_rest("f9", "1 press f9");
    let told = [("1 press f9".to_string(), vec![down])];
    assert_eq!(lacking(&with_its_key(&boxes)), told);
}

// F9 doesn't count as down at rest, so neither its release nor its hold time
// comes there. The picture says so, and the run must not do it all the same: a
// recording that began there would have no end.
#[test]
fn what_waits_at_rest_for_its_key_never_comes_and_never_runs() {
    for (on, held) in [(On::Release, false), (On::Release, true), (On::Time, false)] {
        let waits = (0, on.clone(), "f9", 1, START);
        let workflow = with_its_key(&[F9, waits]);
        let id = name(0, &on, "f9");
        assert_eq!(
            lacking(&workflow),
            [(id.clone(), vec![Lacks::NeverHappens])]
        );
        assert!(!runs_beside_f9(&workflow, &id, held), "{id}, held: {held}");
    }
}

// With a box at rest for its release F9 is asked for there, and what lacks its
// end must lack it beside F9 too.
#[test]
fn another_key_runs_beside_it_only_where_it_runs_alone() {
    let boxes = [
        F9,
        (0, On::Release, "f9", 0, SEND),
        (0, On::Press, "f7", 3, START),
        (0, On::Press, "f8", 0, SEND),
    ];
    let workflow = with_its_key(&[&DICTATION[..], &boxes].concat());
    for (id, runs) in [
        ("0 press f5", true),
        ("0 press f7", false),
        ("0 press f8", true),
    ] {
        assert_eq!(runs_beside_f9(&workflow, id, false), runs, "{id}");
    }
}

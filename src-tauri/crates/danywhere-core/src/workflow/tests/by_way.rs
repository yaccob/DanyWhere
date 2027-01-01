//! One state two ways lead into, one with a recording and one without: it is
//! drawn once for each, and a box runs on the way on which it comes to an end.

use std::sync::Arc;

use serde_json::json;
use sha2::{Digest, Sha256};

use super::exit;
use crate::append_text::KeyPlatform;
use crate::end_steps::append_typed;
use crate::settings::KeyboardImplementation;
use crate::workflow::diagram::{diagram, WorkflowDiagram, WorkflowState};
use crate::workflow::evaluator::{Evaluator, Happening, Place};
use crate::workflow::kept::make;
use crate::workflow::keys_at::StatePhase::{self, Idle, Instruction, Text};
use crate::workflow::model::{Action, On, Step, Workflow};
use crate::workflow::numbers::drawn::{keep_seen, DRAWN};
use crate::workflow::runnable::Runnable;

mod review;

const END: &[Action] = &[
    Action::StopRecording,
    Action::Recognize,
    Action::History,
    Action::Insert,
];
const START: &[Action] = &[Action::StartRecording];
const NOTHING: &[Action] = &[];

/// A box: the state it leaves, its event, its key, where it leads, its steps.
type Drawn<'a> = (u32, On, &'a str, u32, &'a [Action]);

/// Each box named as `4 press f6`.
fn flow(boxes: &[Drawn]) -> Workflow {
    let mut workflow = Workflow::new(300);
    for (from, on, keys, to, steps) in boxes {
        let steps = steps.iter().cloned().map(Step::of).collect();
        let id = format!("{from} {} {keys}", on.name());
        let made = exit(&id, *from, on.clone(), Some(keys), *to, steps);
        workflow.exits.push(made);
    }
    workflow
}

/// F2 leads to state 4 with the recording `begins` starts, F3 without one;
/// there F4 ends a recording and F5 begins one of the text, which F4 ends too.
fn both_ways(begins: &[Action]) -> Workflow {
    flow(&[
        (0, On::Press, "f1", 1, NOTHING),
        (1, On::Release, "f1", 2, NOTHING),
        (2, On::Press, "f2", 3, begins),
        (3, On::Release, "f2", 4, NOTHING),
        (2, On::Press, "f3", 5, NOTHING),
        (5, On::Release, "f3", 4, NOTHING),
        (4, On::Press, "f4", 6, END),
        (6, On::Release, "f4", 0, NOTHING),
        (4, On::Press, "f5", 7, START),
        (7, On::Release, "f5", 8, NOTHING),
        (8, On::Press, "f4", 6, END),
    ])
}

fn states(drawn: &WorkflowDiagram, circle: u32) -> Vec<&WorkflowState> {
    let states = drawn.states.iter();
    states.filter(|state| state.circle == circle).collect()
}

fn phases(drawn: &WorkflowDiagram, circle: u32) -> Vec<StatePhase> {
    let states = states(drawn, circle).into_iter();
    let mut phases: Vec<StatePhase> = states.map(|state| state.phase).collect();
    phases.sort_by_key(|phase| *phase as u8);
    phases
}

/// The boxes that don't run, each with what is recorded where it doesn't.
fn not_running(workflow: &Workflow) -> Vec<(String, StatePhase)> {
    let runnable = Runnable::of(workflow);
    let boxes = runnable.not_running().iter();
    let mut found: Vec<_> = boxes.map(|one| (one.id.clone(), one.phase)).collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// The boxes the taps of `keys` take from rest, and where they lead.
fn taps(workflow: &Workflow, keys: &[&str]) -> (Vec<String>, Place) {
    let runnable = Arc::new(Runnable::of(workflow));
    taps_in(&Evaluator::of(workflow).where_they_run(runnable), keys)
}

/// [`taps`] in the workflow `evaluator` was made for.
pub(in crate::workflow) fn taps_in(evaluator: &Evaluator, keys: &[&str]) -> (Vec<String>, Place) {
    let (mut place, mut taken) = (Place::rest(), Vec::new());
    for (nr, keys) in (1u64..).zip(keys) {
        for (event, at_ms) in [
            (Happening::Press(keys.to_string()), nr * 1_000),
            (Happening::Release(keys.to_string()), nr * 1_000 + 50),
        ] {
            let answer = evaluator.step(&place, &event, at_ms);
            taken.extend(answer.taken);
            place = answer.place;
        }
    }
    (taken, place)
}

#[test]
fn a_state_with_and_without_a_recording_is_drawn_twice_and_runs_by_its_way() {
    for (begins, phase) in [(START, Text), (&[Action::StartInstruction], Instruction)] {
        let workflow = both_ways(begins);
        let drawn = diagram(&workflow);
        assert_eq!(phases(&drawn, 4), [Idle, phase]);
        let both = states(&drawn, 4);
        assert!(both.iter().all(|state| state.held.is_empty()));
        let numbers: Vec<u32> = both.iter().map(|state| state.number.unwrap_or(4)).collect();
        assert!(
            numbers.contains(&4) && numbers[0] != numbers[1],
            "{numbers:?}"
        );
        // Both have both boxes, and those lead to one state each.
        for box_ in ["4 press f4", "4 press f5"] {
            let ways = drawn.transitions.iter();
            let ways = ways.filter(|way| way.exit.as_deref() == Some(box_));
            let to: Vec<_> = ways.map(|way| (way.from, way.to)).collect();
            assert_eq!(to.len(), 2, "{box_}: {to:?}");
            assert_eq!(to[0].1, to[1].1, "{box_}");
        }
        for circle in [6, 8] {
            assert_eq!(states(&drawn, circle).len(), 1, "{circle}");
        }

        let wanted = [("4 press f4", Idle), ("4 press f5", phase)];
        let wanted = wanted.map(|(id, phase)| (id.to_string(), phase));
        assert_eq!(not_running(&workflow), wanted);

        // With the recording F4 ends it, and F5 is the app's.
        let (taken, place) = taps(&workflow, &["f1", "f2", "f5", "f4"]);
        assert_eq!(taken.last().unwrap(), "6 release f4");
        assert!(taken.contains(&"4 press f4".to_string()), "{taken:?}");
        assert_eq!(place.state, 0);
        // Without one F4 is the app's, and F5 begins one.
        let (taken, place) = taps(&workflow, &["f1", "f3", "f4", "f5", "f4"]);
        assert!(!taken.contains(&"4 press f4".to_string()), "{taken:?}");
        assert!(taken.contains(&"8 press f4".to_string()), "{taken:?}");
        assert_eq!(place.state, 0);
    }
}

/// F2 begins a recording and leads back into the state it leaves, where F3
/// ends it.
#[test]
fn a_recording_that_leads_back_into_its_state_ends_there() {
    let workflow = flow(&[
        (0, On::Press, "f1", 1, NOTHING),
        (1, On::Release, "f1", 2, NOTHING),
        (2, On::Press, "f2", 3, START),
        (3, On::Release, "f2", 2, NOTHING),
        (2, On::Press, "f3", 4, END),
        (4, On::Release, "f3", 0, NOTHING),
    ]);
    let drawn = diagram(&workflow);
    assert_eq!(phases(&drawn, 2), [Idle, Text]);
    assert_eq!(drawn.states.len(), 6);
    let wanted = [("2 press f2", Text), ("2 press f3", Idle)];
    let wanted = wanted.map(|(id, phase)| (id.to_string(), phase));
    assert_eq!(not_running(&workflow), wanted);
    let (taken, place) = taps(&workflow, &["f1", "f3", "f2", "f2", "f3"]);
    let once = |id: &str| taken.iter().filter(|taken| *taken == id).count();
    assert_eq!((once("2 press f2"), once("2 press f3")), (1, 1));
    assert_eq!(place.state, 0);
}

/// Drawn in another order, each of the two is called as it was, and the file
/// says which is which only where that is needed.
#[test]
fn the_two_states_of_one_circle_keep_their_numbers() {
    let called = |workflow: &Workflow| {
        let drawn = diagram(workflow);
        let called = states(&drawn, 4).into_iter();
        let mut called: Vec<_> = called
            .map(|state| (state.phase as u8, state.number))
            .collect();
        called.sort_unstable();
        called
    };
    let was = both_ways(START);
    let mut now = was.clone();
    now.exits[2..6].rotate_left(2);
    assert_ne!(
        called(&now),
        called(&was),
        "setup: the other one comes first"
    );
    keep_seen(&was, &mut now);
    assert_eq!(called(&now), called(&was));
    let notes = now.extra[DRAWN].as_array().unwrap();
    let said: Vec<_> = notes.iter().map(|note| &note["phase"]).collect();
    assert_eq!(said.len(), 2);
    assert!(said.contains(&&json!("idle")) && said.contains(&&json!("text")));
    let read = Workflow::from_json(&now.to_json()).unwrap();
    assert_eq!(called(&read), called(&was), "read again");
}

/// The pictures of the workflows the app makes, but for what is recorded in
/// each state and for the presses that do nothing and stay, as they were before
/// those were drawn; and with what each end does since then, append what was
/// typed meanwhile.
#[test]
fn the_pictures_of_the_apps_own_workflows_stay_as_they_were() {
    let on = |platform| super::view::settings_on(platform).default_values.unwrap();
    let told = |with_typed: bool| -> String {
        let mut told = Sha256::new();
        for (platform, values) in [
            (KeyPlatform::Macos, on(KeyPlatform::Macos)),
            (KeyPlatform::Windows, on(KeyPlatform::Windows)),
            (KeyPlatform::Linux, on(KeyPlatform::Linux)),
            (KeyPlatform::Macos, super::users_keys::users_keys()),
        ] {
            let kept = make(&values, 300, platform, KeyboardImplementation::HandyKeys);
            let mut workflow = kept.made.workflow.clone();
            if !with_typed {
                for exit in &mut workflow.exits {
                    append_typed(&mut exit.steps, false);
                }
            }
            let mut drawn = diagram(&workflow);
            let ignored = super::ignored_presses::ignored(&workflow);
            let is_one = |exit: &str| ignored.iter().any(|one| one.id == exit);
            let count = drawn.transitions.len();
            let stays = |exit: Option<&str>| !exit.is_some_and(is_one);
            drawn.transitions.retain(|way| stays(way.exit.as_deref()));
            assert_eq!(count - drawn.transitions.len(), ignored.len());
            let mut drawn = serde_json::to_value(drawn).unwrap();
            for state in drawn["states"].as_array_mut().unwrap() {
                state.as_object_mut().unwrap().remove("phase");
            }
            told.update(drawn.to_string());
        }
        let told = told.finalize();
        told.iter().map(|byte| format!("{byte:02x}")).collect()
    };
    assert_eq!(
        told(false),
        "bb538fcb83390c05ed45fc198cef382419aa9e87e2cc04d28e6d8b902ac84b56"
    );
    assert_eq!(
        told(true),
        "cc293e10b73d33c07a042d5704a8f16eb575a89c6ae63722faa615b2b2a39ec1"
    );
}

//! Which presses and releases the compact picture draws as one box, at small
//! workflows made for one rule each.

use super::super::diagram;
use super::*;
use crate::workflow::model::{Action, On, Step, Workflow};
use crate::workflow::runnable::Runnable;
use crate::workflow::tests::exit;

/// A box: the state it leaves, its event, its key, where it leads, its steps.
type Drawn<'a> = (u32, On, &'a str, u32, &'a [Action]);

const START: &[Action] = &[Action::StartRecording];
const END: &[Action] = &[
    Action::StopRecording,
    Action::Recognize,
    Action::History,
    Action::Insert,
];
const NOTHING: &[Action] = &[];

/// F7 tapped: it ends the recording of state 2 as it goes up.
const TAPPED_END: [Drawn; 2] = [
    (2, On::Press, "f7", 3, NOTHING),
    (3, On::Release, "f7", 0, END),
];

/// The taps of the workflow of `boxes`, each as its boxes read: "0 press f6".
fn taps_of(boxes: &[Drawn]) -> Vec<String> {
    let mut workflow = Workflow::new(300);
    for (from, on, keys, to, steps) in boxes {
        let steps = steps.iter().cloned().map(Step::of).collect();
        let id = format!("{from} {} {keys}", on.name());
        let made = exit(&id, *from, on.clone(), Some(keys), *to, steps);
        workflow.exits.push(made);
    }
    let drawn = diagram(&workflow);
    let said = |way: &u32| drawn.transitions[*way as usize].exit.clone().unwrap();
    taps(&drawn, Runnable::of(&workflow).not_running())
        .iter()
        .map(|tap| {
            let ways = tap.presses.iter().chain([&tap.release]).chain(&tap.hold);
            ways.map(said).collect::<Vec<_>>().join(", ")
        })
        .collect()
}

fn with_end<'a>(boxes: &[Drawn<'a>]) -> Vec<Drawn<'a>> {
    [boxes, &TAPPED_END].concat()
}

const END_TAP: &str = "2 press f7, 3 release f7";

#[test]
fn a_press_that_does_nothing_and_its_release_are_a_tap() {
    let boxes = with_end(&[
        (0, On::Press, "shift+f6", 1, NOTHING),
        (1, On::Release, "shift+f6", 2, START),
    ]);
    let start = "0 press shift+f6, 1 release shift+f6";
    assert_eq!(taps_of(&boxes), [start, END_TAP]);
}

#[test]
fn the_hold_time_of_the_key_goes_along() {
    let boxes = with_end(&[
        (0, On::Press, "f6", 1, NOTHING),
        (1, On::Release, "f6", 2, START),
        (1, On::Time, "f6", 4, START),
        (4, On::Release, "f6", 0, END),
    ]);
    let start = "0 press f6, 1 release f6, 1 time f6";
    assert_eq!(taps_of(&boxes), [start, END_TAP]);
}

#[test]
fn another_way_out_of_the_state_in_between_keeps_them_apart() {
    let boxes = with_end(&[
        (0, On::Press, "f6", 1, NOTHING),
        (1, On::Release, "f6", 2, START),
        (1, On::Press, "f7", 5, NOTHING),
        (5, On::Release, "f7", 1, NOTHING),
    ]);
    assert_eq!(taps_of(&boxes), [END_TAP]);
}

#[test]
fn a_press_that_does_something_is_no_tap() {
    let boxes = with_end(&[
        (0, On::Press, "f6", 1, START),
        (1, On::Release, "f6", 2, NOTHING),
    ]);
    assert_eq!(taps_of(&boxes), [END_TAP]);
}

/// F6 leads from rest and from state 2 to the one state in between.
#[test]
fn two_presses_into_one_state_are_two_taps_or_none() {
    let silent = [
        (0, On::Press, "f6", 1, NOTHING),
        (1, On::Release, "f6", 2, NOTHING),
        (2, On::Press, "f6", 1, NOTHING),
        (2, On::Press, "f8", 3, NOTHING),
        (3, On::Release, "f8", 0, NOTHING),
    ];
    let both = "0 press f6, 2 press f6, 1 release f6";
    assert_eq!(taps_of(&silent), [both, "2 press f8, 3 release f8"]);
    // The first one does something: the state in between stays, for both.
    let one_acts = with_end(&[
        (0, On::Press, "f6", 1, START),
        (1, On::Release, "f6", 2, NOTHING),
        (2, On::Press, "f6", 1, NOTHING),
    ]);
    assert_eq!(taps_of(&one_acts), [END_TAP]);
}

/// Neither runs, since F7 would end a recording that isn't there: each stays
/// where the picture says what it lacks.
#[test]
fn a_box_that_does_not_run_stays_a_box_of_its_own() {
    let boxes = [
        (0, On::Press, "f7", 1, NOTHING),
        (1, On::Release, "f7", 0, END),
    ];
    assert_eq!(taps_of(&boxes), Vec::<String>::new());
}

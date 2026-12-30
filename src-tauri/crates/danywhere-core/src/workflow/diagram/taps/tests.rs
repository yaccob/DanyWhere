//! Which presses and releases the compact picture draws as one box, at small
//! workflows made for one rule each. Most stand in `cases.json`, which the page's
//! tests hold their stand-in for the core to
//! (`src/components/settings/workflow/compactForm.test.tsx`).

use serde::Deserialize;

use super::super::diagram;
use super::*;
use crate::workflow::model::{Action, Step, Workflow};
use crate::workflow::runnable::Runnable;
use crate::workflow::tests::exit;

/// A box reads "0 press f6 1 start_recording": the state it leaves, its event,
/// its key, where it leads, its steps; one of a tap "0 press f6".
#[derive(Deserialize)]
struct Case {
    what: String,
    boxes: Vec<String>,
    /// The state that has a name.
    named: Option<u32>,
    taps: Vec<String>,
}

fn workflow_of(boxes: &[impl AsRef<str>]) -> Workflow {
    let mut workflow = Workflow::new(300);
    for one in boxes {
        let words: Vec<&str> = one.as_ref().split(' ').collect();
        let [from, on, keys, to, steps @ ..] = words.as_slice() else {
            panic!("no box: {words:?}");
        };
        let steps = steps
            .iter()
            .map(|name| Step::of(Action::from(name.to_string())));
        let made = exit(
            &format!("{from} {on} {keys}"),
            from.parse().unwrap(),
            On::from(on.to_string()),
            Some(keys),
            to.parse().unwrap(),
            steps.collect(),
        );
        workflow.exits.push(made);
    }
    workflow
}

/// The taps of `workflow`, each as its boxes read.
fn taps_of(workflow: &Workflow) -> Vec<String> {
    let drawn = diagram(workflow);
    let said = |way: &u32| drawn.transitions[*way as usize].exit.clone().unwrap();
    let not_running = Runnable::of(workflow);
    taps(workflow, &drawn, not_running.not_running())
        .iter()
        .map(|tap| {
            let ways = tap.presses.iter().chain([&tap.release]).chain(&tap.hold);
            ways.map(said).collect::<Vec<_>>().join(", ")
        })
        .collect()
}

#[test]
fn the_table_of_taps_is_what_the_core_says() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("cases.json")).unwrap();
    let mut wrong = Vec::new();
    for case in &cases {
        let mut workflow = workflow_of(&case.boxes);
        let named = case.named.map(|circle| (circle, "Held".to_string()));
        workflow.circle_names.extend(named);
        let found = taps_of(&workflow);
        if found != case.taps {
            wrong.push(format!("{}: {found:?}", case.what));
        }
    }
    assert_eq!(wrong, Vec::<String>::new(), "of {}", cases.len());
}

/// Neither runs, since F7 would end a recording that isn't there: each stays
/// where the picture says what it lacks.
#[test]
fn a_box_that_does_not_run_stays_a_box_of_its_own() {
    let boxes = [
        "0 press f7 1",
        "1 release f7 0 stop_recording recognize history insert",
    ];
    assert_eq!(taps_of(&workflow_of(&boxes)), Vec::<String>::new());
}

/// No picture draws a key that does nothing: with the state in between it could
/// be found nowhere. A command from outside isn't looked for in a picture.
#[test]
fn a_key_that_does_nothing_in_between_keeps_them_apart_and_a_command_does_not() {
    let boxes = ["0 press f6 1", "1 release f6 2 start_recording"];
    let boxes = [
        &boxes[..],
        &[
            "2 press f7 3",
            "3 release f7 0 stop_recording recognize history insert",
        ],
    ];
    let with = |more: &str| taps_of(&workflow_of(&[&boxes.concat()[..], &[more]].concat()));
    let end = "2 press f7, 3 release f7";
    assert_eq!(with("1 press f8 1"), [end]);
    assert_eq!(
        with("1 command toggle 1"),
        ["0 press f6, 1 release f6", end]
    );
}

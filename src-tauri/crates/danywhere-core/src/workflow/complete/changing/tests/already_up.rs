//! Rows of changes to a small complete workflow after which another end waits
//! for a key that is up already: every dictation comes to rest all the same,
//! and the next one begins.

use serde_json::json;

use super::*;
use crate::workflow::complete::as_it_runs;
use crate::workflow::evaluator::{Evaluator, Happening, Place};

fn record() -> Vec<Step> {
    vec![Step::of(Action::StartRecording)]
}

fn small(exits: serde_json::Value) -> Workflow {
    let exits: Vec<Exit> = serde_json::from_value(exits).expect("its exits");
    let workflow = Workflow {
        exits,
        ..Workflow::new(300)
    };
    switched_on(|| whole(&workflow))
}

fn ending() -> Vec<Step> {
    let steps = [Action::StopRecording, Action::Recognize, Action::Insert];
    steps.into_iter().map(Step::of).collect()
}

/// Held to speak: letting go ends, and Enter ends while the key is held.
fn held_to_speak() -> Workflow {
    small(json!([
        { "id": "a1", "from": 0, "on": "press", "keys": "f9", "to": 1, "steps": record() },
        { "id": "a2", "from": 1, "on": "release", "keys": "f9", "to": 0, "steps": ending() },
        { "id": "a3", "from": 1, "on": "press", "keys": "return", "to": 0, "steps": ending() }
    ]))
}

/// Two starts whose ways join once their key is up.
fn two_starts() -> Workflow {
    small(json!([
        { "id": "a1", "from": 0, "on": "press", "keys": "f9", "to": 1, "steps": record() },
        { "id": "a4", "from": 0, "on": "press", "keys": "f8", "to": 2, "steps": record() },
        { "id": "a2", "from": 1, "on": "release", "keys": "f9", "to": 3, "steps": [] },
        { "id": "a5", "from": 2, "on": "release", "keys": "f8", "to": 3, "steps": [] },
        { "id": "a6", "from": 1, "on": "press", "keys": "return", "to": 0, "steps": ending() },
        { "id": "a7", "from": 2, "on": "press", "keys": "return", "to": 0, "steps": ending() },
        { "id": "a3", "from": 3, "on": "press", "keys": "return", "to": 0, "steps": ending() },
        { "id": "a8", "from": 3, "on": "press", "keys": "f9", "to": 0, "steps": ending() }
    ]))
}

/// One start, whose key may still be down as Enter ends.
fn one_start() -> Workflow {
    small(json!([
        { "id": "a1", "from": 0, "on": "press", "keys": "f9", "to": 1, "steps": record() },
        { "id": "a2", "from": 1, "on": "press", "keys": "return", "to": 0, "steps": ending() },
        { "id": "a3", "from": 1, "on": "release", "keys": "f9", "to": 2, "steps": [] },
        { "id": "a4", "from": 2, "on": "press", "keys": "return", "to": 0, "steps": ending() }
    ]))
}

enum Change {
    Make(Edit),
    /// Back to the workflow after as many changes.
    Undo(usize),
    /// The app starts anew and reads the file.
    Restart,
}

fn after(base: Workflow, changes: &[Change]) -> Workflow {
    let mut all = vec![base];
    for change in changes {
        let last = all.last().unwrap();
        let make = |edit: &Edit| {
            let made = switched_on(|| made_to(last, edit, Macos));
            made.unwrap_or_else(|why| panic!("{edit:?}: {why}"))
                .workflow
        };
        let next = match change {
            Change::Restart => {
                let read = Workflow::from_json(&last.to_json()).unwrap();
                switched_on(|| whole(&read))
            }
            Change::Make(edit) => make(edit),
            Change::Undo(to) => {
                let undo = json!({ "op": "replace", "workflow": all[*to].to_json() });
                make(&serde_json::from_value(undo).unwrap())
            }
        };
        all.push(next);
    }
    all.pop().unwrap()
}

/// Plays `keys` (+ down, - up, ~ the hold time passes): one text comes of them,
/// and at rest `start` begins the next dictation.
fn dictates(workflow: &Workflow, keys: &str, start: &str, what: &str) -> Result<(), String> {
    let evaluator = Evaluator::of(&as_it_runs(workflow));
    let (mut place, mut now, mut acts) = (Place::rest(), 10_000, Vec::new());
    for word in keys.split_whitespace() {
        let (event, more) = match word.split_at(1) {
            ("+", keys) => (Happening::Press(keys.to_string()), 20),
            ("-", keys) => (Happening::Release(keys.to_string()), 20),
            _ => (Happening::TimePassed, 5_000),
        };
        now += more;
        let answer = evaluator.step(&place, &event, now);
        acts.extend(answer.acts.into_iter().map(|act| act.step.action));
        place = answer.place;
    }
    let state = place.state;
    let next = evaluator.step(&place, &Happening::Press(start.to_string()), now + 20);
    let begins = |act: &Action| *act == Action::StartRecording;
    let begun = next.acts.iter().any(|act| begins(&act.step.action));
    let texts = acts.iter().filter(|act| **act == Action::Insert).count();
    match (state, begun, texts) {
        (REST, true, 1) => Ok(()),
        _ => Err(format!(
            "{what}, {keys}: in {state}, {texts} texts, the next one begins: {begun}"
        )),
    }
}

/// The user's own change (second reader, 2026-12-29): letting go of the key no
/// longer ends the dictation, so the end by Enter comes with that key up.
#[test]
fn an_end_whose_waits_are_over_comes_to_rest_after_any_row_of_changes() {
    use Change::{Make, Restart, Undo};
    let remove = |id: &str| {
        let exit = id.to_string();
        Make(Edit::RemoveExit { exit })
    };
    let key = |id: &str, keys: &str| {
        Make(Edit::ChangeKey {
            exits: vec![id.to_string()],
            keys: keys.to_string(),
        })
    };
    let rows = [
        (
            "letting go taken away",
            after(held_to_speak(), &[remove("a2")]),
            vec![
                ("+f9 -f9 +return -return", "f9"),
                ("+f9 +return -return -f9", "f9"),
                ("+f9 +return -f9 -return", "f9"),
                ("+f9 ~ +return -return -f9", "f9"),
            ],
        ),
        (
            "taken away, a restart, another end key",
            after(held_to_speak(), &[remove("a2"), Restart, key("a3", "f6")]),
            vec![("+f9 -f9 +f6 -f6", "f9"), ("+f9 +f6 -f6 -f9", "f9")],
        ),
        (
            "another start key, undone, taken away, the start key again",
            after(
                held_to_speak(),
                &[key("a1", "f7"), Undo(0), remove("a2"), key("a1", "f7")],
            ),
            vec![
                ("+f7 -f7 +return -return", "f7"),
                ("+f7 +return -return -f7", "f7"),
            ],
        ),
        (
            "two starts, one letting go taken away",
            after(two_starts(), &[remove("a2")]),
            vec![
                ("+f9 -f9 +return -return", "f9"),
                ("+f8 -f8 +return -return", "f8"),
                ("+f8 +return -return -f8", "f9"),
            ],
        ),
    ];
    let second = |from: u32, on: On, to: u32, steps: Vec<Step>| {
        Make(adds(
            Target::Circle(from),
            on,
            "f8",
            Target::Circle(to),
            steps,
        ))
    };
    let another_start = [
        second(REST, On::Press, 1, record()),
        second(1, On::Release, 2, vec![]),
        remove("a1"),
    ];
    // The end by Enter waits for F9 and Enter: F9 is down there no more.
    let rows = rows.into_iter().chain([(
        "another start, the first taken away",
        after(one_start(), &another_start),
        vec![
            ("+f8 +return -return -f8", "f8"),
            ("+f8 +return -f8 -return", "f8"),
            ("+f8 -f8 +return -return", "f8"),
        ],
    )]);
    let rows: Vec<_> = rows.collect();
    let mut wrong = Vec::new();
    for (what, workflow, ways) in &rows {
        assert!(!made(workflow).is_empty(), "{what}: no state that waits");
        let came = ways
            .iter()
            .map(|(keys, start)| dictates(workflow, keys, start, what));
        wrong.extend(came.filter_map(Result::err));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

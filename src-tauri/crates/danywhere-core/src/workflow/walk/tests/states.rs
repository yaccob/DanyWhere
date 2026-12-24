//! The same comparison for workflows with circles without a recording beside
//! rest, which a person draws: keys lead from one to another, by a press,
//! while held or after a hold time, and dictations start in any of them and
//! end in any. And for runs of the app itself, key after key in any order,
//! each going on in another workflow after every key, as where the app in
//! front brings another profile along.

use super::*;
use crate::workflow::run::{note_edge, step, Event};
use crate::workflow::{without_recording, TOGGLE};

/// Keys that share a main key or modifiers, some of one side only.
const KEYS: [&str; 10] = [
    "ctrl+a",
    "a",
    "option_right+a",
    "option_right",
    "option_left+b",
    "ctrl+shift",
    "shift+b",
    "ctrl",
    "shift",
    "ctrl+shift+c",
];

/// A workflow with two or three circles without a recording and one to
/// three with one, on two to four keys, put together at random.
fn drawn(numbers: &mut Numbers) -> Workflow {
    let mut workflow = Workflow::new(300);
    let idle = 2 + numbers.below(2);
    let circles = idle + 1 + numbers.below(3);
    let (first, keys) = (numbers.below(KEYS.len()), 2 + numbers.below(3));
    for index in 0..8 + numbers.below(14) {
        // Every circle is left once at least, and rest first.
        let from = if index < circles {
            index
        } else {
            numbers.below(circles)
        };
        let to = numbers.below(circles);
        let mut key = KEYS[(first + numbers.below(keys)) % KEYS.len()];
        let on = match numbers.below(20) {
            0 => {
                key = TOGGLE;
                On::Command
            }
            1 => {
                key = OTHER_KEY;
                On::Press
            }
            2..=11 => On::Press,
            12..=16 => On::Release,
            _ => On::Time,
        };
        let steps = match (from < idle, to < idle) {
            (true, false) => vec![Step::of(match numbers.below(8) {
                0 => Action::StartInstruction,
                1 => Action::StartSecret,
                _ => Action::StartRecording,
            })],
            (false, true) => ending(),
            _ => Vec::new(),
        };
        let added = exit(
            &format!("e{index}"),
            from as u32,
            on,
            Some(key),
            to as u32,
            steps,
        );
        workflow.exits.push(added);
    }
    workflow
}

/// Where the app's run through `workflow` is after each of `events` events:
/// presses, also of keys that are down already or that `workflow` doesn't
/// know, releases, hold times and commands.
fn a_run(numbers: &mut Numbers, workflow: &Workflow, events: usize) -> Vec<Position> {
    let mut position = Position {
        circle: REST,
        held: Vec::new(),
    };
    let mut now = 1000;
    let mut been: Vec<Position> = Vec::new();
    for _ in 0..events {
        now += numbers.below(200) as u64;
        let named = &workflow.exits[numbers.below(workflow.exits.len())].keys;
        let named = named.as_deref().filter(|keys| Keys::of(keys).is_some());
        let key = match numbers.below(5) {
            0 => KEYS[numbers.below(KEYS.len())],
            _ => named.unwrap_or(KEYS[0]),
        };
        let down = position.held.len();
        let event = match numbers.below(12) {
            0 => Event::Command(TOGGLE),
            1 | 2 => {
                now += 400;
                Event::Tick
            }
            3..=5 if down > 0 => {
                let up = position.held[numbers.below(down)].keys.clone();
                position = step(workflow, &position, Event::Release(&up), now).position;
                been.push(position.clone());
                continue;
            }
            _ => Event::Press(key),
        };
        let pressed = matches!(event, Event::Press(_));
        position = step(workflow, &position, event, now).position;
        if pressed && numbers.below(2) == 0 {
            // Down, though nothing here waits for it.
            note_edge(&mut position, key, true, now);
        }
        been.push(position.clone());
    }
    been
}

#[test]
fn workflows_with_more_circles_without_a_recording_read_as_from_every_state() {
    let mut compared = Compared::default();
    let mut numbers = Numbers(0x5eed_2026_1226);
    let mut before = Plain::of(drawn(&mut numbers));
    let (mut with_states, mut two_down) = (0, 0);
    for case in 0..cases(150) {
        let workflow = Plain::of(drawn(&mut numbers));
        let name = format!("states {case}: {:?}", workflow.workflow.exits);
        compared.compare(&name, &workflow, &workflow, 6);
        compared.compare(&name, &before, &workflow, 6);
        with_states += usize::from(without_recording(&workflow.workflow).len() > 1);
        for position in a_run(&mut numbers, &before.workflow, 12) {
            two_down += usize::from(position.held.len() > 1);
            compared.moves_on(&name, &before.workflow, &position, &workflow);
        }
        before = workflow;
    }
    eprintln!("{compared:?}, {with_states} with states, {two_down} with two keys down");
    assert!(
        with_states > 50 && two_down > 100,
        "{with_states}, {two_down}"
    );
    assert!(
        compared.moved > 100 && compared.several > 20,
        "{compared:?}"
    );
}

/// `keys` keys that lead from rest into a circle of their own and back, in
/// each of which one key dictates.
fn many_states(keys: usize) -> Workflow {
    let mut workflow = Workflow::new(300);
    let mut add = |from: usize, on: On, key: &str, to: usize, steps: Vec<Step>| {
        let id = format!("e{}", workflow.exits.len());
        let added = exit(&id, from as u32, on, Some(key), to as u32, steps);
        workflow.exits.push(added);
    };
    for index in 1..=keys {
        let with = ["ctrl", "ctrl+shift", "ctrl+option"][index / 12];
        let key = format!("{with}+f{}", index % 12 + 1);
        let start = || vec![Step::of(Action::StartRecording)];
        add(0, On::Press, &key, index, Vec::new());
        add(index, On::Press, &key, 0, Vec::new());
        add(index, On::Press, "a", keys + index, start());
        add(keys + index, On::Press, "a", index, ending());
        add(keys + index, On::Press, "ctrl+space", index, ending());
    }
    workflow
}

#[test]
fn the_steps_grow_with_the_states_too_and_never_double_with_each() {
    let counted: Vec<usize> = [6, 12, 24]
        .into_iter()
        .map(|keys| steps(&many_states(keys)))
        .collect();
    eprintln!("steps with 6, 12 and 24 states: {counted:?}");
    assert!(counted[1] <= 3 * counted[0], "{counted:?}");
    assert!(counted[2] <= 3 * counted[1], "{counted:?}");
}

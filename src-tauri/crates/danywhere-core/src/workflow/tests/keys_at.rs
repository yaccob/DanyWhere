//! The keys down in each state, for workflows small enough to know the
//! answer by hand, and the file the component tests read
//! (`src/components/settings/workflow/testdata/keysAt.json`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::json;

use super::super::diagram::main_key;
use super::super::evaluator::{Evaluator, Happening, Place};
use super::super::keys_at::{keys_at, KeyDownAt, KeysAt};
use super::*;

fn of(exits: Vec<Exit>) -> Workflow {
    Workflow {
        exits,
        ..Workflow::new(300)
    }
}

fn press(from: u32, keys: &str, to: u32, steps: Vec<Step>) -> Exit {
    exit(
        &format!("p{from}-{keys}"),
        from,
        On::Press,
        Some(keys),
        to,
        steps,
    )
}

fn release(from: u32, keys: &str, to: u32, steps: Vec<Step>) -> Exit {
    exit(
        &format!("r{from}-{keys}"),
        from,
        On::Release,
        Some(keys),
        to,
        steps,
    )
}

fn time(from: u32, keys: &str, to: u32, steps: Vec<Step>) -> Exit {
    exit(
        &format!("t{from}-{keys}"),
        from,
        On::Time,
        Some(keys),
        to,
        steps,
    )
}

fn start() -> Vec<Step> {
    vec![Step::of(Action::StartRecording)]
}

/// ⌥ Space pressed and let go of, then Space holds a recording.
fn space_after_option_space() -> Workflow {
    of(vec![
        press(0, "alt+space", 1, vec![]),
        release(1, "alt+space", 2, vec![]),
        press(2, "space", 3, start()),
        release(3, "space", 0, ending()),
    ])
}

fn at(workflow: &Workflow, circle: u32) -> KeysAt {
    let all = keys_at(workflow);
    all.into_iter().find(|at| at.circle == circle).unwrap()
}

fn down(keys: &str, always: bool, held: bool, pressable: bool) -> KeyDownAt {
    KeyDownAt {
        keys: keys.to_string(),
        main_key: main_key(keys),
        always,
        held,
        pressable,
    }
}

/// The very values the drawing and the form were promised.
#[test]
fn a_key_is_down_between_its_press_and_its_release() {
    assert_eq!(
        serde_json::to_value(keys_at(&space_after_option_space())).unwrap(),
        json!([
            { "circle": 0, "down": [] },
            { "circle": 1, "down": [{
                "keys": "alt+space", "main_key": "space",
                "always": true, "held": false, "pressable": false,
            }] },
            { "circle": 2, "down": [] },
            { "circle": 3, "down": [{
                "keys": "space", "main_key": "space",
                "always": true, "held": false, "pressable": false,
            }] },
        ])
    );
}

/// A tap or a hold leads to 2; after the hold the key's time has passed.
#[test]
fn a_hold_time_has_passed_only_after_its_box() {
    let workflow = of(vec![
        press(0, "f9", 1, vec![Step::of(Action::StartSecret)]),
        time(1, "f9", 2, vec![Step::of(Action::RevealRecording)]),
        release(1, "f9", 0, vec![Step::of(Action::DiscardRecording)]),
        release(2, "f9", 0, ending()),
    ]);
    assert_eq!(at(&workflow, 1).down, [down("f9", true, false, false)]);
    assert_eq!(at(&workflow, 2).down, [down("f9", true, true, false)]);
}

/// 3 is come to with F9 down or, by F8, without it.
#[test]
fn a_key_down_on_some_ways_only_can_be_pressed() {
    let workflow = of(vec![
        press(0, "f9", 3, start()),
        press(0, "f8", 1, vec![]),
        release(1, "f8", 2, vec![]),
        press(2, "f7", 3, start()),
        release(3, "f9", 4, vec![]),
        release(3, "f7", 4, vec![]),
        press(4, "f6", 5, ending()),
        release(5, "f6", 0, vec![]),
    ]);
    assert_eq!(
        at(&workflow, 3).down,
        [
            down("f9", false, false, true),
            down("f7", false, false, true)
        ]
    );
}

/// F5 is held on the only way to 1, and its release has no exit there: a tap
/// that stays there is no other way there, whether F5 is still down or not. A
/// release that stays there is one: F5 is up then.
#[test]
fn an_exit_back_into_its_own_state_is_no_other_way_there() {
    let tapped = [
        press(1, "tab", 1, vec![Step::with_key(Action::SendKey, "Enter")]),
        release(1, "tab", 1, vec![]),
    ];
    for tapped in [&tapped[..1], &tapped] {
        let mut exits = vec![press(0, "f5", 1, start()), release(1, "f9", 0, ending())];
        exits.extend_from_slice(tapped);
        let down_in_1 = at(&of(exits), 1).down;
        assert_eq!(down_in_1[0], down("f5", true, false, true));
        assert_eq!(down_in_1[1..], [down("tab", false, false, true)]);
    }
    let stays = of(vec![
        press(0, "f5", 1, start()),
        release(1, "f5", 1, vec![Step::with_key(Action::SendKey, "Enter")]),
        press(1, "f9", 0, ending()),
    ]);
    assert_eq!(at(&stays, 1).down[0], down("f5", false, false, true));
}

/// A press without steps back to its own state says that the state ignores
/// the key.
#[test]
fn a_key_a_state_ignores_is_not_down_there() {
    let workflow = of(vec![
        press(0, "f9", 1, start()),
        press(1, "tab", 1, vec![]),
        release(1, "f9", 0, ending()),
    ]);
    assert_eq!(at(&workflow, 1).down, [down("f9", true, false, false)]);
    assert_eq!(at(&workflow, 0).down, []);
}

/// Without an exit for its release a secret recording goes when its key goes
/// up: whoever is in its state holds the key.
#[test]
fn the_key_of_a_secret_recording_is_down_as_long_as_it_runs() {
    let secret = vec![Step::of(Action::StartSecret)];
    let workflow = of(vec![
        press(0, "f9", 1, secret),
        time(1, "f9", 2, vec![Step::of(Action::RevealRecording)]),
        release(2, "f9", 0, ending()),
    ]);
    assert_eq!(at(&workflow, 1).down, [down("f9", true, false, false)]);
}

/// Space is down in 3 on either way, ⌃ Space on one, ⌥ Space on the other:
/// nobody can press it, whichever it is.
#[test]
fn a_main_key_down_by_one_combination_or_another_cannot_be_pressed() {
    let workflow = of(vec![
        press(0, "ctrl+space", 3, start()),
        press(0, "alt+space", 3, start()),
        release(3, "space", 0, ending()),
    ]);
    assert_eq!(
        at(&workflow, 3).down,
        [
            down("ctrl+space", false, false, false),
            down("alt+space", false, false, false)
        ]
    );
}

/// The states of `factory-macos.json` say beside them what they are; every
/// one is just that.
#[test]
fn the_factory_s_states_are_what_its_file_says_of_them() {
    let factory: serde_json::Value =
        serde_json::from_str(include_str!("../factory-macos.json")).unwrap();
    let workflow = Workflow::from_json(&factory).unwrap();
    let (states, phases) = (keys_at(&workflow), phases_of(&workflow));
    let said: BTreeMap<u32, String> = factory["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|state| {
            let nr = state["nr"].as_u64().unwrap() as u32;
            (nr, state["is"].as_str().unwrap().to_string())
        })
        .collect();
    assert_eq!(said.len(), 15);
    let is = |at: &KeysAt| {
        assert!(at.down.iter().all(|key| key.always && !key.pressable));
        let down: Vec<String> = at
            .down
            .iter()
            .map(|key| format!("{}{}", key.main_key, if key.held { " held" } else { "" }))
            .collect();
        let phase = match phases[&at.circle] {
            Phase::Idle => "none",
            Phase::Secret => "secret",
            Phase::Text => "text",
            Phase::Instruction => "instruction",
        };
        let down = match down.as_slice() {
            [] => "-".to_string(),
            down => down.join(", "),
        };
        (at.circle, format!("{phase} | {down}"))
    };
    let found: BTreeMap<u32, String> = states.iter().map(is).collect();
    assert_eq!(found, said);
}

/// `keysAt.json`: the factory's workflow on macOS with every release a box
/// of its own (`factory-macos.json`) and the example above, each with what
/// this says of it.
#[test]
fn the_component_tests_read_what_this_says() {
    let factory: serde_json::Value =
        serde_json::from_str(include_str!("../factory-macos.json")).unwrap();
    let mut now = BTreeMap::new();
    for (name, workflow) in [
        ("space-after-option-space", space_after_option_space()),
        ("factory-macos", Workflow::from_json(&factory).unwrap()),
    ] {
        now.insert(
            name,
            json!({ "exits": workflow.exits, "keys_at": keys_at(&workflow) }),
        );
    }
    let text = serde_json::to_string(&now).unwrap() + "\n";
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/components/settings/workflow/testdata/keysAt.json");
    if std::env::var_os("DANYWHERE_WRITE_WORKFLOW_VIEWS").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    assert!(
        std::fs::read_to_string(&path).unwrap_or_default() == text,
        "{} is not what the program says; write it anew with DANYWHERE_WRITE_WORKFLOW_VIEWS=1",
        path.display()
    );
}

/// A key pressed into a state nothing leads out of yet is down there: its
/// release is what comes next (user, 2026-12-27). Let go of there, it can be
/// pressed again, and the run takes that press.
#[test]
fn a_key_is_down_in_a_state_that_has_no_exit_yet() {
    let mut workflow = Workflow::new(500);
    workflow.exits = vec![exit("a", REST, On::Press, Some("alt+space"), 1, vec![])];
    let states = keys_at(&workflow);
    let down = &states.iter().find(|state| state.circle == 1).unwrap().down;
    let says = |key: &KeyDownAt| (key.keys.clone(), key.always, key.held, key.pressable);
    let down: Vec<_> = down.iter().map(says).collect();
    assert_eq!(down, [("alt+space".to_string(), true, false, true)]);

    // The evaluator says the same: down as the state is come to, up without
    // an exit, and pressed again.
    let again = exit("b", 1, On::Press, Some("alt+space"), 2, vec![]);
    workflow.exits.push(again);
    let evaluator = Evaluator::of(&workflow);
    let mut place = Place::rest();
    let key = || "alt+space".to_string();
    let events = [
        (Happening::Press(key()), 1, 1),
        (Happening::Release(key()), 1, 0),
        (Happening::Press(key()), 2, 1),
    ];
    for (now_ms, (event, state, down)) in (1000..).step_by(10).zip(events) {
        place = evaluator.step(&place, &event, now_ms).place;
        assert_eq!((place.state, place.down.len()), (state, down));
    }
}

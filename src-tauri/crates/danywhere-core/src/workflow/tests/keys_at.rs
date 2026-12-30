//! The keys down in each state, for workflows small enough to know the
//! answer by hand, and the file the component tests read
//! (`src/components/settings/workflow/testdata/keysAt.json`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::json;

use super::super::diagram::{diagram, main_key};
use super::super::evaluator::{Evaluator, Happening, Place};
use super::super::keys_at::StatePhase::{self, Idle, Text};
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

/// What is said of `circle`, which is drawn once.
fn at(workflow: &Workflow, circle: u32) -> KeysAt {
    let all = keys_at(workflow).into_iter();
    let mut found = all.filter(|at| at.circle == circle);
    let at = found.next().unwrap();
    assert_eq!(found.next(), None, "drawn twice");
    at
}

/// The keys down in each drawing of `circle`.
fn each(workflow: &Workflow, circle: u32) -> Vec<Vec<KeyDownAt>> {
    let states = keys_at(workflow).into_iter();
    let states = states.filter(|state| state.circle == circle);
    states.map(|state| state.down).collect()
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

/// 3 is come to with F9 down or, by F8, without it: one state, as long as it
/// has no exit for their releases, and one for each key then.
#[test]
fn a_key_down_on_some_ways_only_can_be_pressed() {
    let mut exits = vec![
        press(0, "f9", 3, start()),
        press(0, "f8", 1, vec![]),
        release(1, "f8", 2, vec![]),
        press(2, "f7", 3, start()),
        press(3, "f6", 0, ending()),
    ];
    let workflow = of(exits.clone());
    assert_eq!(
        at(&workflow, 3).down,
        [
            down("f9", false, false, true),
            down("f7", false, false, true)
        ]
    );
    exits.push(release(3, "f9", 4, vec![]));
    exits.push(release(3, "f7", 4, vec![]));
    let wanted = [says(Text, "f7", "f7"), says(Text, "f9", "f9")];
    assert_eq!(drawn_down(&of(exits), 3), wanted);
}

/// F5 is held on the only way to 1, and its release has no exit there: a tap
/// that stays there is no other way there, whether F5 is still down or not, and
/// whether the state is drawn once more with that key down. A release that
/// stays there is one: F5 is up then.
#[test]
fn an_exit_back_into_its_own_state_is_no_other_way_there() {
    let tapped = [
        press(1, "tab", 1, vec![Step::with_key(Action::SendKey, "Enter")]),
        release(1, "tab", 1, vec![]),
    ];
    let begins = [press(0, "f5", 1, start()), release(1, "f9", 0, ending())];
    let f5 = down("f5", true, false, true);
    let pressed = of([&begins[..], &tapped[..1]].concat());
    let wanted = [f5.clone(), down("tab", false, false, true)];
    assert_eq!(at(&pressed, 1).down, wanted);
    let wanted = [vec![f5.clone()], vec![f5, down("tab", true, false, false)]];
    assert_eq!(each(&of([&begins[..], &tapped].concat()), 1), wanted);
    let stays = of(vec![
        press(0, "f5", 1, start()),
        release(1, "f5", 1, vec![Step::with_key(Action::SendKey, "Enter")]),
        press(1, "f9", 0, ending()),
    ]);
    let wanted = [vec![down("f5", true, false, false)], vec![]];
    assert_eq!(each(&stays, 1), wanted);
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

/// Space is down in 3 on either way, ⌃ Space on one, ⌥ Space on the other,
/// which are two drawings: nobody can press it, whichever it is.
#[test]
fn a_main_key_down_by_one_combination_or_another_cannot_be_pressed() {
    let workflow = of(vec![
        press(0, "ctrl+space", 3, start()),
        press(0, "alt+space", 3, start()),
        release(3, "space", 0, ending()),
    ]);
    let sure = |keys| vec![down(keys, true, false, false)];
    let wanted = [sure("ctrl+space"), sure("alt+space")];
    assert_eq!(each(&workflow, 3), wanted);
    // Without that release it is one drawing, and it may be up again.
    let open = of(workflow.exits[..2].to_vec());
    assert_eq!(
        at(&open, 3).down,
        [
            down("ctrl+space", false, false, true),
            down("alt+space", false, false, true)
        ]
    );
}

/// What is said of each drawing of `circle`: what records in it, the keys the
/// picture names there and those said to be down, one down on some ways only
/// with a "?"; none where nothing is said of that drawing.
fn drawn_down(workflow: &Workflow, circle: u32) -> Vec<(StatePhase, String, Option<String>)> {
    let said = serde_json::to_value(keys_at(workflow)).unwrap();
    let keys = |down: &serde_json::Value| -> String {
        let down = down.as_array().unwrap().iter().map(|key| {
            let sure = if key["always"] == true { "" } else { "?" };
            format!("{}{sure}", key["keys"].as_str().unwrap())
        });
        down.collect::<Vec<_>>().join(" ")
    };
    let states = diagram(workflow).states.into_iter();
    let states = states.filter(|state| state.circle == circle);
    let mut found: Vec<_> = states
        .map(|state| {
            let number = serde_json::to_value(state.number).unwrap();
            let mut said = said.as_array().unwrap().iter();
            let at = said.find(|at| at["circle"] == circle && at["number"] == number);
            let down = at.map(|at| keys(&at["down"]));
            (state.phase, state.held.join(" "), down)
        })
        .collect();
    found.sort_by_key(|(phase, held, _)| (*phase as u8, held.clone()));
    found
}

/// One line of what [`drawn_down`] says.
fn says(phase: StatePhase, held: &str, down: &str) -> (StatePhase, String, Option<String>) {
    (phase, held.to_string(), Some(down.to_string()))
}

/// F8 is held into 1 and starts a recording there, a tap of F9 leads into it
/// without either: drawn twice, F8 is down in the one alone, also where the
/// state has no exit for its release yet.
#[test]
fn a_state_drawn_twice_by_its_recording_has_the_key_down_only_where_it_is_held() {
    let mut exits = vec![
        press(0, "f8", 1, start()),
        press(0, "f9", 2, vec![]),
        release(2, "f9", 1, vec![]),
        press(1, "f7", 0, ending()),
    ];
    let open = of(exits.clone());
    let wanted = [says(Idle, "", ""), says(Text, "", "f8")];
    assert_eq!(drawn_down(&open, 1), wanted);
    exits.push(release(1, "f8", 0, ending()));
    let wanted = [says(Idle, "", ""), says(Text, "f8", "f8")];
    assert_eq!(drawn_down(&of(exits), 1), wanted);
}

/// The same without a recording: 1 is drawn twice, since it waits for the
/// release of F8.
#[test]
fn a_state_drawn_twice_by_its_keys_has_each_of_them_down_where_it_is_drawn() {
    let workflow = of(vec![
        press(0, "f8", 1, vec![]),
        press(0, "f9", 2, vec![]),
        release(2, "f9", 1, vec![]),
        press(1, "f7", 0, vec![]),
        release(1, "f8", 0, vec![]),
    ]);
    let wanted = [says(Idle, "", ""), says(Idle, "f8", "f8")];
    assert_eq!(drawn_down(&workflow, 1), wanted);
}

/// F2 begins a recording and leads back into 2, which a tap of F1 leads to: it
/// is down in the drawing with the recording, which is come to by that press.
#[test]
fn a_recording_that_leads_back_into_its_state_is_another_way_there() {
    let workflow = of(vec![
        press(0, "f1", 1, vec![]),
        release(1, "f1", 2, vec![]),
        press(2, "f2", 2, start()),
        press(2, "f3", 0, ending()),
    ]);
    let wanted = [says(Idle, "", ""), says(Text, "", "f2")];
    assert_eq!(drawn_down(&workflow, 2), wanted);
}

/// The picture draws no command from outside. One that begins what F8 begins
/// too leads into the same drawing, where F8 is down on one of the two ways;
/// where the state is drawn with F8 up as well, it leads there.
#[test]
fn a_command_leads_into_the_drawing_that_shows_what_it_does() {
    let by_command = exit("c", 0, On::Command, Some("toggle"), 1, start());
    let held = [
        press(0, "f8", 1, start()),
        release(1, "f8", 0, ending()),
        by_command,
    ];
    let wanted = [says(Text, "f8", "f8?")];
    assert_eq!(drawn_down(&of(held.to_vec()), 1), wanted);
    let mut both = held.to_vec();
    both.push(press(0, "f9", 2, start()));
    both.push(release(2, "f9", 1, vec![]));
    let wanted = [says(Text, "", ""), says(Text, "f8", "f8")];
    assert_eq!(drawn_down(&of(both.clone()), 1), wanted);
    // The tap without a recording: no key leads there with one and F8 up.
    both[3].steps.clear();
    let wanted = [says(Idle, "", ""), says(Text, "f8", "f8?")];
    assert_eq!(drawn_down(&of(both), 1), wanted);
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

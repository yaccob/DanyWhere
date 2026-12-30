//! A key pressed beside one that is still down does the same before and after a
//! change at another box, whichever boxes its state has.

use serde_json::json;

use crate::append_text::KeyPlatform;
use crate::settings::{KeyboardImplementation, SystemFacts};
use crate::workflow::change::apply;
use crate::workflow::edit::{Edit, EditContext, Target};
use crate::workflow::evaluator::{Evaluator, Happening, Place};
use crate::workflow::{from_lists, CheckContext, Exit, Made, On, Workflow};

const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];

/// The factory's workflow, and beside it: F7 leads to 80 while it is down and
/// to 81 once it is up, where F8 records while it is down; F10 records at rest
/// while it is down.
fn with_states(platform: KeyPlatform) -> (Made, CheckContext) {
    let library = KeyboardImplementation::HandyKeys;
    let facts = SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    };
    let values = crate::settings::loaded_for(&facts, json!({})).default_values;
    let mut made = from_lists(&values.unwrap(), 300, platform, library);
    let end = json!([
        { "do": "stop_recording" }, { "do": "recognize" }, { "do": "history" }, { "do": "insert" }
    ]);
    let start = json!([{ "do": "start_recording" }]);
    let more = json!([
        { "id": "a1", "from": 0, "on": "press", "keys": "f7", "steps": [], "to": 80 },
        { "id": "a2", "from": 80, "on": "release", "keys": "f7", "steps": [], "to": 81 },
        { "id": "a3", "from": 81, "on": "press", "keys": "f8", "steps": start, "to": 82 },
        { "id": "a4", "from": 82, "on": "release", "keys": "f8", "steps": end, "to": 0 },
        { "id": "a5", "from": 81, "on": "press", "keys": "f7", "steps": [], "to": 0 },
        { "id": "a7", "from": 81, "on": "press", "keys": "f9", "steps": [], "to": 0 },
        { "id": "b1", "from": 0, "on": "press", "keys": "f10", "steps": start, "to": 90 },
        { "id": "b2", "from": 90, "on": "release", "keys": "f10", "steps": end, "to": 0 },
    ]);
    let more: Vec<Exit> = serde_json::from_value(more).expect("the exits");
    made.workflow.exits.extend(more);
    (made, CheckContext::new(platform, library))
}

/// F7 down again where it is down already, which never comes.
fn never_comes() -> Exit {
    let exit = json!({ "id": "a6", "from": 80, "on": "press", "keys": "f7", "steps": [], "to": 0 });
    serde_json::from_value(exit).unwrap()
}

fn changed(made: &Made, checks: &CheckContext, edit: &Edit) -> Workflow {
    let context = EditContext {
        checks: checks.clone(),
        lists: made,
    };
    apply(&made.workflow, edit, &context)
        .expect("the change")
        .workflow
}

/// The exits each event takes, one after the other from rest.
fn taken(workflow: &Workflow, events: &[Happening]) -> Vec<Vec<String>> {
    let evaluator = Evaluator::of(workflow);
    let (mut place, mut now) = (Place::rest(), 1_000);
    let each = events.iter().map(|event| {
        now += if *event == Happening::TimePassed {
            5_000
        } else {
            20
        };
        let answer = evaluator.step(&place, event, now);
        place = answer.place;
        answer.taken
    });
    each.collect()
}

fn press(keys: &str) -> Happening {
    Happening::Press(keys.to_string())
}

fn release(keys: &str) -> Happening {
    Happening::Release(keys.to_string())
}

/// What F8 pressed while F7 is still down takes.
fn f8_beside_f7(workflow: &Workflow) -> Vec<String> {
    let all = taken(workflow, &[press("f7"), press("f8")]);
    assert_eq!(all[0], ["a1"]);
    all[1].clone()
}

fn removed(exit: &str) -> Edit {
    let exit = exit.to_string();
    Edit::RemoveExit { exit }
}

/// F9 in the state F7 leads to while it is down.
fn one_more(on: On, keys: &str) -> Edit {
    Edit::AddExit {
        from: Target::Circle(80),
        on,
        keys: Some(keys.to_string()),
        ms: None,
        to: Target::Circle(0),
        steps: Vec::new(),
        like: None,
    }
}

#[test]
fn a_start_goes_on_beside_a_key_still_down_whatever_else_its_state_has() {
    for platform in SYSTEMS {
        let (mut made, checks) = with_states(platform);
        let on = ["a2", "a3"];
        assert_eq!(
            f8_beside_f7(&made.workflow),
            on,
            "{platform:?}, one that waits"
        );
        let more = changed(&made, &checks, &one_more(On::Press, "f9"));
        assert_eq!(f8_beside_f7(&more), on, "{platform:?}, a box more");
        made.workflow.exits.push(never_comes());
        assert_eq!(
            f8_beside_f7(&made.workflow),
            on,
            "{platform:?}, one that never comes"
        );
        let less = changed(&made, &checks, &removed("a6"));
        assert_eq!(f8_beside_f7(&less), on, "{platform:?}, a box less");
        let to = Target::Circle(80);
        let exit = "a7".to_string();
        let led = changed(&made, &checks, &Edit::SetTarget { exit, to });
        assert_eq!(f8_beside_f7(&led), on, "{platform:?}, a box led there");
    }
}

/// A key's own box in the state comes first.
#[test]
fn a_box_of_its_own_beside_a_key_still_down_is_taken_there() {
    let (made, checks) = with_states(KeyPlatform::Macos);
    let own = changed(&made, &checks, &one_more(On::Press, "f8"));
    let new = f8_beside_f7(&own);
    assert_eq!(new.len(), 1);
    assert!(!made.workflow.exits.iter().any(|exit| exit.id == new[0]));
}

/// The two boxes of a state drawn in either order: every row of three presses
/// and releases does the same, and a start pressed before the release isn't lost.
#[test]
fn the_order_two_boxes_of_a_state_are_drawn_in_makes_no_difference() {
    let (mut made, checks) = with_states(KeyPlatform::Macos);
    made.workflow.exits.retain(|exit| exit.id != "a2");
    let drawn = |edits: [Edit; 2]| {
        let mut made = made.clone();
        for edit in &edits {
            made.workflow = changed(&made, &checks, edit);
        }
        made.workflow
    };
    let (up, more) = (one_more(On::Release, "f7"), one_more(On::Press, "f9"));
    let orders = [[up.clone(), more.clone()], [more, up]].map(drawn);
    let keys = ["f7", "f8", "f9", "f10"];
    let events: Vec<Happening> = keys
        .iter()
        .flat_map(|keys| [press(keys), release(keys)])
        .collect();
    let does = |workflow: &Workflow, row: &[Happening]| -> Vec<Vec<String>> {
        // The two have ids of their own, by the order they were drawn in.
        let what = |id: &String| {
            let mut exits = workflow.exits.iter();
            let exit = exits.find(|exit| exit.id == *id).expect("an exit");
            // One out of a state that only waits is part of the box before it.
            let drawn = [0, 80, 81, 82, 90].contains(&exit.from);
            drawn.then(|| format!("{} {:?} {:?}", exit.from, exit.on, exit.keys))
        };
        let rows = taken(workflow, row).into_iter();
        rows.map(|ids| ids.iter().filter_map(what).collect())
            .collect()
    };
    for a in &events {
        for b in &events {
            for c in &events {
                let row = [press("f7"), a.clone(), b.clone(), c.clone()];
                assert_eq!(does(&orders[0], &row), does(&orders[1], &row), "{row:?}");
            }
        }
    }
    let quick = taken(&orders[0], &[press("f7"), press("f10")]);
    assert_eq!(quick[1].last().map(String::as_str), Some("b1"), "{quick:?}");
}

/// Shift held for a state of its own begins nothing with a key that starts
/// without it.
#[test]
fn a_modifier_held_beside_a_start_begins_no_recording() {
    let (made, _) = with_states(KeyPlatform::Macos);
    let mut workflow = made.workflow.clone();
    for exit in &mut workflow.exits {
        if exit.keys.as_deref() == Some("f7") && exit.id != "a5" {
            exit.keys = Some("shift".to_string());
        }
    }
    workflow.exits.push(
        serde_json::from_value(
            json!({ "id": "a8", "from": 80, "on": "press", "keys": "f9", "steps": [], "to": 0 }),
        )
        .unwrap(),
    );
    for start in ["shift+f8", "shift+f10"] {
        let all = taken(&workflow, &[press("shift"), press(start)]);
        assert_eq!(all, [vec!["a1".to_string()], Vec::new()], "{start}");
    }
}

/// F10 held, F7 tapped beside it, F10 up and pressed again: the dictation comes
/// to rest and a second one begins, also once F7's own box is gone, or on
/// another key.
#[test]
fn a_held_dictation_comes_to_rest_and_a_second_begins_without_the_box_of_a_key_tapped_beside_it() {
    for platform in SYSTEMS {
        let (made, checks) = with_states(platform);
        let row = [
            press("f10"),
            Happening::TimePassed,
            press("f7"),
            release("f7"),
            release("f10"),
            press("f10"),
        ];
        let was = taken(&made.workflow, &row);
        let alone = |all: &[Vec<String>]| all.concat() == ["b1", "b2", "b1"];
        assert!(alone(&was), "{was:?}");
        let exit = "a1".to_string();
        let (on, keys) = (On::Press, Some("f9".to_string()));
        for edit in [removed("a1"), Edit::SetEvent { exit, on, keys }] {
            let after = changed(&made, &checks, &edit);
            assert_eq!(taken(&after, &row), was, "{platform:?} {edit:?}");
        }
    }
}

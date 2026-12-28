//! What a change is turned down for because it can't be, on the factory's
//! workflow with every release a box of its own, and on an older one that
//! breaks some of it already.

use super::super::edit::{apply, EditContext, Target};
use super::super::keys_at::StatePhase;
use super::super::tests::{ending, exit, on_macos};
use super::super::{from_lists, Action, Exit, Step, REST};
use super::*;

/// The factory's workflow on macOS, complete.
fn factory() -> Workflow {
    let stored = serde_json::from_str(include_str!("../factory-macos.json")).unwrap();
    Workflow::from_json(&stored).unwrap()
}

/// What `edit` of `workflow` is refused with; empty where it isn't for what
/// can't be.
fn refused(workflow: &Workflow, edit: Edit) -> String {
    let checks = on_macos();
    let values = crate::settings::loaded_for(
        &crate::settings::SystemFacts {
            platform: Some(checks.platform),
            ..Default::default()
        },
        serde_json::json!({}),
    );
    let values = values.default_values.unwrap();
    let lists = &from_lists(&values, 300, checks.platform, checks.library);
    let refused = apply(workflow, &edit, &EditContext { checks, lists }).err();
    let code = refused.map(|refused| refused.code).unwrap_or_default();
    let ours = [STILL_DOWN, ALREADY_HELD, REST_WITH_KEY, OTHER_NOT_HERE];
    if ours.iter().any(|one| code.starts_with(one)) {
        code
    } else {
        String::new()
    }
}

fn add(from: u32, on: On, keys: &str, to: u32, steps: Vec<Step>) -> Edit {
    Edit::AddExit {
        from: Target::Circle(from),
        on,
        keys: Some(keys.to_string()),
        ms: None,
        to: Target::Circle(to),
        steps,
        like: None,
    }
}

/// A press, a release into a state of its own, and the way back.
fn tap(from: u32, keys: &str) -> Edit {
    let new = Target::New(1);
    let mut press = add(from, On::Press, keys, REST, vec![]);
    let mut release = add(REST, On::Release, keys, REST, vec![]);
    if let Edit::AddExit { to, .. } = &mut press {
        *to = new;
    }
    if let Edit::AddExit { from, .. } = &mut release {
        *from = new;
    }
    Edit::Several {
        edits: vec![press, release],
    }
}

#[test]
fn nothing_in_the_factory_s_workflow_can_t_be() {
    assert_eq!(impossible(&factory()), []);
}

#[test]
fn a_key_that_is_down_is_not_pressed_once_more() {
    // 1 is come to with Space down, 13 as well, with nothing recorded.
    for from in [1, 13] {
        let again = add(from, On::Press, "alt+space", 12, vec![]);
        assert_eq!(refused(&factory(), again), "key-still-down:alt+space");
    }
    assert_eq!(refused(&factory(), tap(REST, "f9")), "");
}

/// The same by changing a box: its key, its event or where it leads.
#[test]
fn a_box_is_not_changed_into_one_that_can_t_be() {
    let press = |keys: &str| Edit::SetEvent {
        exit: "x10".to_string(),
        on: On::Press,
        keys: Some(keys.to_string()),
    };
    assert_eq!(refused(&factory(), press("space")), "key-still-down:space");
    assert_eq!(refused(&factory(), press("f9")), "");
    let to_rest = |exit: &str| Edit::SetTarget {
        exit: exit.to_string(),
        to: Target::Circle(REST),
    };
    assert_eq!(
        refused(&factory(), to_rest("x6")),
        "rest-with-key-down:ctrl+space"
    );
}

#[test]
fn a_key_that_was_held_is_not_held_once_more() {
    // 2 is come to once Space was held.
    let again = add(2, On::Time, "ctrl+space", 5, vec![]);
    assert_eq!(refused(&factory(), again), "key-already-held:ctrl+space");
}

#[test]
fn rest_is_not_come_to_with_a_key_down() {
    let end = add(3, On::Press, "f9", REST, ending());
    assert_eq!(refused(&factory(), end), "rest-with-key-down:f9");
    let command = add(1, On::Command, "toggle", REST, vec![]);
    let mut workflow = factory();
    workflow.exits.retain(|exit| exit.id != "x8");
    assert_eq!(refused(&workflow, command), "rest-with-key-down:ctrl+space");
}

/// An older file ends with a key down; it may get another such end, but no
/// press that can't be.
#[test]
fn what_an_older_file_has_keeps_nobody_from_changing_it() {
    let record = vec![Step::of(Action::StartRecording)];
    let older = Workflow {
        exits: vec![
            exit("start", 0, On::Press, Some("space"), 1, record),
            exit("up", 1, On::Release, Some("space"), 2, vec![]),
            exit("end", 2, On::Press, Some("space"), 0, ending()),
        ],
        ..Workflow::new(300)
    };
    let codes: Vec<&str> = impossible(&older).iter().map(|one| one.code).collect();
    assert_eq!(codes, [REST_WITH_KEY]);
    assert_eq!(refused(&older, add(2, On::Press, "f9", 0, ending())), "");
    let again = add(1, On::Press, "space", 2, vec![]);
    assert_eq!(refused(&older, again), "key-still-down:space");
}

/// An undo brings back what was there, whatever it says.
#[test]
fn an_undo_is_never_turned_down_for_it() {
    let mut broken = factory();
    let again: Exit = exit("again", 1, On::Press, Some("space"), 12, vec![]);
    broken.exits.push(again);
    let undo = Edit::Replace {
        workflow: broken.to_json(),
        entries: Vec::new(),
        follows: false,
        noted: Default::default(),
    };
    assert_eq!(refused(&factory(), undo), "");
}

/// Taking a box away never makes another one impossible, and never brings a
/// key to rest: for every box of the factory's workflow and every two.
#[test]
fn no_box_taken_away_is_turned_down_for_it() {
    let workflow = factory();
    let without = |workflow: &Workflow, at: usize| {
        let mut less = workflow.clone();
        less.exits.remove(at);
        less
    };
    for first in 0..workflow.exits.len() {
        let one = without(&workflow, first);
        assert_eq!(impossible(&one), [], "{}", workflow.exits[first].id);
        for second in first..one.exits.len() {
            assert_eq!(impossible(&without(&one, second)), [], "{first}, {second}");
        }
    }
}

/// Any other key may be a box only where a recording shows: at rest and in a
/// state without a recording nobody could type any more.
#[test]
fn any_other_key_is_taken_only_where_a_recording_shows() {
    let ends = || {
        [
            Action::StopRecording,
            Action::Recognize,
            Action::History,
            Action::Insert,
        ]
        .map(Step::of)
        .to_vec()
    };
    let workflow = factory();
    let evaluator = Evaluator::of(&workflow);
    let mut seen = std::collections::BTreeMap::new();
    for circle in workflow.circle_numbers() {
        let phase = evaluator.records(circle);
        let steps = match phase {
            StatePhase::Idle => vec![],
            _ => ends(),
        };
        let code = refused(&workflow, add(circle, On::Press, OTHER_KEY, REST, steps));
        // Where a key is down it may be turned down for that first.
        let down = code.starts_with(REST_WITH_KEY);
        let not_here = code == "other-key-not-here:other";
        match phase {
            StatePhase::Text | StatePhase::Instruction => {
                assert!(code.is_empty() || down, "in {circle}, {phase:?}: {code}")
            }
            _ => assert!(not_here || down, "in {circle}, {phase:?}: {code}"),
        }
        assert!(circle != REST || not_here, "at rest: {code}");
        *seen.entry(format!("{phase:?}")).or_insert(0) += 1;
    }
    assert!(seen.len() >= 3, "{seen:?}");
}

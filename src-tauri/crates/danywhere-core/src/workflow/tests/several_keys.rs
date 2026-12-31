//! One transition on several keys: its file form, how the picture draws it and
//! how the page changes it. What it does with keys on a keyboard is in
//! `transcription_coordinator/workflow_several_keys_tests.rs`.

use super::super::change::apply;
use super::super::diagram::{diagram, taps, WorkflowDiagram, WorkflowMoves};
use super::super::edit::{Edit, EditContext};
use super::super::runnable::Runnable;
use super::super::*;
use super::{ending, exit};
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;

const EIGHT: [&str; 8] = ["return", "shift+return", "f1", "f2", "f3", "f4", "f5", "f6"];

fn on_any(mut exit: Exit, keys: &[&str]) -> Exit {
    exit.set_keys(keys.iter().map(|keys| keys.to_string()));
    exit
}

/// Space begins a recording that runs on; any of `pressed` leads to a state, and
/// the release of any of `released` there ends it.
fn ends(pressed: &[&str], released: &[&str]) -> Workflow {
    let mut workflow = Workflow::new(300);
    let start = vec![Step::of(Action::StartRecording)];
    workflow.exits = vec![
        exit("start", 0, On::Press, Some("space"), 1, start),
        exit("up", 1, On::Release, Some("space"), 2, vec![]),
        on_any(exit("down", 2, On::Press, None, 3, vec![]), pressed),
        on_any(exit("end", 3, On::Release, None, 0, ending()), released),
    ];
    workflow
}

/// The keys of each transition of `drawn`.
fn keys_of(drawn: &WorkflowDiagram) -> Vec<Vec<&str>> {
    let ways = drawn.transitions.iter();
    let keys = ways.map(|way| {
        let more = way.more.iter().map(|combo| &*combo.keys);
        [&*way.keys].into_iter().chain(more).collect()
    });
    keys.collect()
}

#[test]
fn however_many_keys_it_is_one_transition_into_one_state() {
    for n in [1, 2, 3, 8] {
        let keys = &EIGHT[..n];
        let drawn = diagram(&ends(keys, keys));
        assert_eq!(drawn.states.len(), 4, "{n}");
        let space = vec!["space"];
        let list = keys.to_vec();
        assert_eq!(
            keys_of(&drawn),
            [space.clone(), space, list.clone(), list],
            "{n}"
        );
        // One of them is down there, whichever it was.
        let there = drawn.states.iter().find(|state| state.circle == 3).unwrap();
        let one_of = there.one_of.iter();
        let one_of = one_of.map(|of| of.iter().map(|combo| &*combo.keys).collect::<Vec<_>>());
        let down: (Vec<Vec<&str>>, &[String]) = (one_of.collect(), &there.held);
        match n {
            1 => assert_eq!(down, (vec![], &["return".to_string()][..])),
            _ => assert_eq!(down, (vec![keys.to_vec()], &[][..]), "{n}"),
        }
    }
}

#[test]
fn a_combination_comes_as_its_keys_in_the_files_order() {
    let drawn = diagram(&ends(
        &["return", "shift+return"],
        &["return", "shift+return"],
    ));
    let ways = drawn.transitions.iter().filter(|way| !way.more.is_empty());
    let more: Vec<_> = ways
        .map(|way| (way.on, &*way.more[0].main_key, way.more[0].modifiers.len()))
        .collect();
    let release = (WorkflowMoves::Release, "return", 0);
    assert_eq!(more, [(WorkflowMoves::Press, "return", 1), release]);
}

#[test]
fn a_list_pressed_and_let_go_of_is_one_tap() {
    let tapped = |workflow: &Workflow| {
        let runnable = Runnable::of(workflow);
        taps(workflow, &diagram(workflow), runnable.not_running()).len()
    };
    assert_eq!(tapped(&ends(&EIGHT[..3], &EIGHT[..3])), 1);
    // Not where one of the keys has no release there.
    assert_eq!(tapped(&ends(&EIGHT[..3], &EIGHT[..2])), 0);
}

fn changed(workflow: &Workflow, edit: Edit) -> Result<Workflow, String> {
    let checks = CheckContext::new(KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let lists = Made {
        workflow: Workflow::new(300),
        left_out: Vec::new(),
        origins: Default::default(),
        not_carried_out: Default::default(),
    };
    let context = EditContext {
        checks,
        lists: &lists,
    };
    let done = apply(workflow, &edit, &context);
    done.map(|done| done.workflow)
        .map_err(|refused| refused.code)
}

fn set(exit: &str, keys: &[&str]) -> Edit {
    Edit::SetKeys {
        exit: Some(exit.to_string()),
        keys: keys.iter().map(|keys| keys.to_string()).collect(),
    }
}

fn keys<'w>(workflow: &'w Workflow, id: &str) -> Vec<&'w str> {
    let exit = workflow.exits.iter().find(|exit| exit.id == id).unwrap();
    exit.triggers().filter_map(|key| key.keys).collect()
}

#[test]
fn a_key_is_added_and_taken_away_and_the_others_stay() {
    let before = ends(&["return"], &["return"]);
    let more = changed(&before, set("down", &["return", "f7", "space"])).unwrap();
    assert_eq!(keys(&more, "down"), ["return", "f7", "space"]);
    assert_eq!(keys(&more, "end"), ["return"]);
    let less = changed(&more, set("down", &["f7", "space"])).unwrap();
    assert_eq!(keys(&less, "down"), ["f7", "space"]);
    assert_eq!(
        changed(&less, set("down", &[])).unwrap_err(),
        "exit-without-key"
    );
    // A key renamed is that one alone, wherever it is.
    let rename = Edit::RenameKey {
        from: "space".to_string(),
        to: "f9".to_string(),
    };
    let renamed = changed(&more, rename).unwrap();
    assert_eq!(keys(&renamed, "down"), ["return", "f7", "f9"]);
    assert_eq!(keys(&renamed, "start"), ["f9"]);
}

#[test]
fn a_key_that_another_transition_of_the_state_has_is_refused_by_its_name() {
    let mut workflow = ends(&["return", "space"], &["return", "space"]);
    let other = exit(
        "other",
        2,
        On::Press,
        Some("f7"),
        2,
        vec![Step::type_text("a")],
    );
    workflow.exits.push(other);
    let refused = changed(&workflow, set("down", &["return", "space", "f7"]));
    assert_eq!(refused.unwrap_err(), "key-in-state:other");
    let refused = changed(&workflow, set("other", &["f7", "space"]));
    assert_eq!(refused.unwrap_err(), "key-in-state:down");
    // Nor is it there twice itself; ↩ and ⇧↩ are two.
    let refused = changed(&workflow, set("other", &["f7", "f7"]));
    assert_eq!(refused.unwrap_err(), "key-in-state:other");
    changed(&workflow, set("other", &["f7", "shift+return"])).unwrap();
}

/// A hold time lets the key through that a box before waits for. Taken from that
/// box, the key is still what is let through; put in another one's place, that
/// one is.
#[test]
fn a_key_taken_away_changes_no_other_transition() {
    let mut workflow = ends(&["return", "f7"], &["return", "f7"]);
    let passes = vec![Step::with_key(Action::PassKey, "f7")];
    let other = exit("passes", 2, On::Press, Some("f1"), 2, passes);
    workflow.exits.push(other);
    let both = |keys: &[&str]| Edit::Several {
        edits: vec![set("down", keys), set("end", keys)],
    };
    let passed = |workflow: &Workflow| {
        let mut exits = workflow.exits.iter();
        let exit = exits.find(|exit| exit.id == "passes").unwrap();
        exit.steps[0].key.clone().unwrap()
    };
    let less = changed(&workflow, both(&["return"])).unwrap();
    assert_eq!(passed(&less), "f7");
    let another = changed(&workflow, both(&["return", "f9"])).unwrap();
    assert_eq!(passed(&another), "f9");
}

/// A key gets the name it has now wherever a stored workflow names it.
#[test]
fn a_key_renamed_in_a_file_is_renamed_among_the_further_ones_too() {
    let file = ends(&["return", "numpadenter"], &["numpadenter", "space"]).to_json();
    let rename = |keys: &str| (keys == "numpadenter").then(|| "keypadenter".to_string());
    let with = (300, KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let renamed = stored::with_renamed_keys(&file, None, with, &rename).expect("another one");
    let renamed = Workflow::from_json(&renamed).unwrap();
    assert_eq!(keys(&renamed, "down"), ["return", "keypadenter"]);
    assert_eq!(keys(&renamed, "end"), ["keypadenter", "space"]);
}

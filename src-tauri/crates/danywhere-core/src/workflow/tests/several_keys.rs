//! One transition on several keys: its file form, how the picture draws it and
//! how the page changes it. What it does with keys on a keyboard is in
//! `transcription_coordinator/workflow_several_keys_tests.rs`.

use super::super::change::apply;
use super::super::edit::{Edit, EditContext};
use super::super::*;
use super::{ending, exit};
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;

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

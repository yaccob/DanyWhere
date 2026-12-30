//! What a workflow holds back of what is typed, and what an end does with it:
//! `Kept::holds_typed`, `Kept::drops_typed` and [`Keeper::on_dropped`].

use super::*;
use crate::profiles::ProfileValues;
use crate::workflow::{Kept, Made, Workflow};
use serde_json::{json, Value};

/// The steps of an end, with `last` as its last ones.
fn end<'a>(last: &[&'a str]) -> Vec<&'a str> {
    let ends = ["stop_recording", "recognize", "history", "insert"];
    [&ends, last].concat()
}

/// F9 starts; Return ends with `with` as its last steps, Tab with `without`.
/// The exit `lost` leaves a state no way leads to, with `lost` as its steps.
fn kept(with: &[&str], without: &[&str], lost: &[&str]) -> Kept {
    let steps = |all: &[&str]| {
        all.iter()
            .map(|one| json!({ "do": one }))
            .collect::<Value>()
    };
    let exit = |id: &str, from: u32, on: &str, keys: &str, to: u32, does: &[&str]| json!({ "id": id, "from": from, "on": on, "keys": keys, "to": to, "steps": steps(does) });
    let mut workflow = Workflow::new(300).to_json();
    workflow["exits"] = json!([
        exit("start", 0, "press", "f9", 1, &["start_recording"]),
        exit("up", 1, "release", "f9", 2, &[]),
        exit("with", 2, "press", "return", 3, &end(with)),
        exit("with_up", 3, "release", "return", 0, &[]),
        exit("without", 2, "press", "tab", 4, &end(without)),
        exit("without_up", 4, "release", "tab", 0, &[]),
        exit("lost", 9, "press", "f8", 9, lost),
    ]);
    let made = Made {
        workflow: Workflow::from_json(&workflow).expect("a workflow"),
        left_out: Vec::new(),
        origins: Default::default(),
        not_carried_out: Default::default(),
    };
    Kept::of(made, true, ProfileValues::default(), None)
}

const APPEND: &[&str] = &["append_typed"];

/// Held back without an end that lets it out, what is typed would hang.
#[test]
fn a_workflow_holds_back_what_is_typed_once_an_exit_that_runs_appends_it() {
    assert!(kept(APPEND, &[], &[]).holds_typed());
    assert!(!kept(&[], &[], &[]).holds_typed(), "nowhere");
    assert!(
        !kept(&[], &[], APPEND).holds_typed(),
        "only where no way leads"
    );
}

#[test]
fn only_an_end_without_the_step_beside_one_with_it_drops_what_was_typed() {
    let one_has_it = kept(APPEND, &[], &[]);
    assert!(one_has_it.drops_typed("without"));
    assert!(!one_has_it.drops_typed("with"));
    assert!(
        !one_has_it.drops_typed(""),
        "a service or the overlay's button"
    );
    assert!(
        !kept(&[], &[], &[]).drops_typed("without"),
        "nothing is held"
    );
}

#[test]
fn what_was_typed_before_such_an_end_goes_nowhere_and_what_follows_after_the_text() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    assert_eq!(k.on_dropped(1), KeeperAction::DropHeld);
    assert!(k.holding(), "typed after the end key: waits for the text");
    assert_eq!(k.on_finished(t, 1), KeeperAction::ReleaseAll);
    assert_eq!(k.on_dropped(1), KeeperAction::Nothing, "nothing held");
}

/// What the first dictation's text is still to be followed by stays.
#[test]
fn a_second_dictation_drops_nothing_while_the_first_still_works() {
    let t = Instant::now();
    let mut k = Keeper::default();
    k.on_started(t, 1);
    k.on_delivery_begins(1);
    k.on_finished(t, 1);
    k.on_started(t, 2);
    assert_eq!(k.on_dropped(2), KeeperAction::Nothing, "the first pastes");
    k.on_delivery_ends(t, 1);
    assert_eq!(k.on_dropped(2), KeeperAction::DropHeld, "it is done");
}

//! A recording that starts with a key and has no end yet: the picture shows its
//! state once, by the number the file has for it, says that it doesn't
//! run yet, and shows nothing behind it (user, 2026-12-29). The number stays through
//! every change after it.

use std::collections::BTreeMap;

use super::taking_away::{Page, LIBRARIES, SYSTEMS};
use super::*;
use crate::workflow::diagram::WorkflowDiagram;
use crate::workflow::view::{view, WorkflowView};

const KEY: &str = "ctrl+alt+f7";
const OTHER: &str = "ctrl+alt+f8";
const ENDS: [&str; 4] = ["stop_recording", "recognize", "history", "insert"];

fn adds(from: Value, on: &str, keys: &str, to: Value, steps: &[&str]) -> Value {
    let steps: Vec<Value> = steps.iter().map(|step| json!({ "do": step })).collect();
    json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
        "steps": steps, "like": null })
}

fn circle(circle: u32) -> Value {
    json!({ "circle": circle })
}

fn shown(page: &Page, platform: KeyPlatform) -> WorkflowView {
    view(&page.settings, &Scope::Defaults, platform, false).unwrap()
}

fn exit_on(page: &Page, on: &str, keys: &str) -> EditableExit {
    let mut exits = page.reads().exits.into_iter();
    let found = exits.find(|exit| exit.on == on && exit.keys.as_deref() == Some(keys));
    found.unwrap_or_else(|| panic!("{on} {keys}"))
}

/// The numbers of the picture by circle and keys down.
type Called = BTreeMap<(u32, Vec<String>), u32>;

fn called(picture: &WorkflowDiagram) -> Called {
    let states = picture.states.iter();
    states
        .map(|state| {
            let number = state.number.unwrap_or(state.circle);
            ((state.circle, state.held.clone()), number)
        })
        .collect()
}

/// Holds that `is` calls each state of `was` as that did.
fn keeps(was: &Called, is: &Called, at: &str) {
    for (state, number) in was {
        assert_eq!(is.get(state), Some(number), "{at}: {state:?}");
    }
}

/// How the page has `circle`: each state's number, and whether any box doesn't
/// run, which none does before.
fn of_circle(view: &WorkflowView, circle: u32) -> (Vec<u32>, bool) {
    let states = called(&view.diagram).into_iter();
    let numbers = states.filter(|((one, _), _)| *one == circle);
    let numbers = numbers.map(|(_, number)| number).collect();
    (numbers, !view.not_running.is_empty())
}

/// The circles of the states nobody comes to.
fn pale(view: &WorkflowView) -> Vec<u32> {
    let states = view.unreached_states.iter();
    states
        .map(|at| view.diagram.states[*at as usize].circle)
        .collect()
}

#[test]
fn a_state_without_an_end_is_there_once_and_keeps_its_number() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let at = format!("{platform:?} {library:?}");
            let mut page = Page::new(platform, library);
            let first = called(&shown(&page, platform).diagram);

            let new = json!({ "new": 0 });
            page.made(adds(circle(0), "press", KEY, new, &["start_recording"]));
            let state = exit_on(&page, "press", KEY).to;
            let started = shown(&page, platform);
            let missing = (vec![state], true);
            assert_eq!(of_circle(&started, state), missing, "{at}");
            assert_eq!(pale(&started), [state], "{at}");
            let press = exit_on(&page, "press", KEY).id;
            let waits: Vec<_> = started.not_running.iter().map(|one| &one.id).collect();
            assert_eq!(waits, [&press], "{at}");
            keeps(&first, &called(&started.diagram), &at);

            // The release is added.
            let end = adds(circle(state), "release", KEY, circle(0), &ENDS);
            page.made(end.clone());
            let ended = shown(&page, platform);
            assert_eq!(of_circle(&ended, state), (vec![state], false), "{at}");
            assert_eq!(pale(&ended), [0; 0], "{at}");
            keeps(&first, &called(&ended.diagram), &at);

            // Taken away and added again, the same twice over.
            for _ in 0..2 {
                let release = exit_on(&page, "release", KEY).id;
                page.remove(&release).unwrap();
                let without = shown(&page, platform);
                assert_eq!(of_circle(&without, state), missing, "{at}");
                keeps(&first, &called(&without.diagram), &at);
                page.made(end.clone());
                assert_eq!(
                    called(&shown(&page, platform).diagram),
                    called(&ended.diagram)
                );
            }

            // Another box in it: its number stays, and the new state gets the
            // next.
            let release = exit_on(&page, "release", KEY).id;
            page.remove(&release).unwrap();
            let next = json!({ "new": 0 });
            page.made(adds(circle(state), "press", OTHER, next, &[]));
            let on = shown(&page, platform);
            assert_eq!(of_circle(&on, state), missing, "{at}");
            assert_eq!(pale(&on), [state, state + 1], "{at}");
            assert_eq!(exit_on(&page, "press", OTHER).to, state + 1, "{at}");
            keeps(&first, &called(&on.diagram), &at);
        }
    }
}

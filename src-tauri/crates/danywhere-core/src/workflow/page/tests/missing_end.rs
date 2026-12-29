//! A recording that starts with a key and has no end yet: the picture shows its
//! state once, by the number the file has for it, with a place for the missing
//! release, and nothing behind it (user, 2026-12-29). The number stays through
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

/// How the picture has `circle`: each state's number, and the keys whose end is
/// missing there.
fn of_circle(picture: &WorkflowDiagram, circle: u32) -> (Vec<u32>, Vec<String>) {
    let numbers = called(picture)
        .into_iter()
        .filter(|((one, _), _)| *one == circle)
        .map(|(_, number)| number)
        .collect();
    let there = |from: u32| picture.states[from as usize].circle == circle;
    let missing = picture.missing_ends.iter().filter(|end| there(end.from));
    (numbers, missing.map(|end| end.keys.clone()).collect())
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
            let missing = (vec![state], vec![KEY.to_string()]);
            assert_eq!(of_circle(&started.diagram, state), missing, "{at}");
            let warned = started.without_end.iter();
            let warned: Vec<u32> = warned
                .map(|end| started.diagram.states[end.state as usize].circle)
                .collect();
            assert_eq!(warned, [state], "{at}");
            keeps(&first, &called(&started.diagram), &at);

            // The release is added: the place is filled.
            let end = adds(circle(state), "release", KEY, circle(0), &ENDS);
            page.made(end.clone());
            let ended = shown(&page, platform).diagram;
            assert_eq!(of_circle(&ended, state), (vec![state], vec![]), "{at}");
            keeps(&first, &called(&ended), &at);

            // Taken away and added again, the same twice over.
            for _ in 0..2 {
                let release = exit_on(&page, "release", KEY).id;
                page.remove(&release).unwrap();
                let without = shown(&page, platform).diagram;
                assert_eq!(of_circle(&without, state), missing, "{at}");
                keeps(&first, &called(&without), &at);
                page.made(end.clone());
                assert_eq!(called(&shown(&page, platform).diagram), called(&ended));
            }

            // Another box in it: its number stays, and the new state gets the
            // next.
            let release = exit_on(&page, "release", KEY).id;
            page.remove(&release).unwrap();
            let next = json!({ "new": 0 });
            page.made(adds(circle(state), "press", OTHER, next, &[]));
            let on = shown(&page, platform).diagram;
            let down = (state, vec![KEY.to_string()]);
            assert_eq!(called(&on).get(&down), Some(&state), "{at}");
            assert_eq!(exit_on(&page, "press", OTHER).to, state + 1, "{at}");
            keeps(&first, &called(&on), &at);
        }
    }
}

/// Where the state has another way that ends the recording, the release is
/// drawn as before, and no end is missing.
#[test]
fn where_another_key_ends_it_no_end_is_missing() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let at = format!("{platform:?} {library:?}");
            let mut page = Page::new(platform, library);
            let new = json!({ "new": 0 });
            page.made(json!({ "op": "several", "edits": [
                adds(circle(0), "press", KEY, new.clone(), &["start_recording"]),
                adds(new, "press", KEY, circle(0), &ENDS),
            ]}));
            let state = exit_on(&page, "press", KEY).to;
            let picture = shown(&page, platform).diagram;
            assert_eq!(of_circle(&picture, state).1, [""; 0], "{at}");
            let up = picture.transitions.iter().find(|way| {
                way.exit.is_none() && picture.states[way.from as usize].circle == state
            });
            let to = &picture.states[up.expect("its release").to.unwrap() as usize];
            assert_eq!((to.circle, to.held.len()), (state, 0), "{at}");
        }
    }
}

/// The factory's pictures have an end wherever a recording runs.
#[test]
fn no_end_is_missing_in_the_factory_s_pictures() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let picture = shown(&Page::new(platform, library), platform).diagram;
            assert_eq!(picture.missing_ends, [], "{platform:?} {library:?}");
        }
    }
}

//! What a change would leave, said before it is made (user, 2026-12-28: who
//! took the release that ended a recording away found the box still there and
//! a recording no key ended): it is what the picture shows and warns of once
//! the change went in.

use std::collections::BTreeSet;

use super::taking_away::{Page, DEFAULTS, LIBRARIES, SYSTEMS};
use super::*;
use crate::settings::KeyboardImplementation;
use crate::workflow::view::{view, WorkflowView};

const KEY: &str = "ctrl+alt+f9";
const OTHER: &str = "ctrl+alt+f8";

fn foresees(
    page: &Page,
    platform: KeyPlatform,
    change: &Value,
) -> Result<WorkflowForeseen, String> {
    foreseen(&page.settings, &DEFAULTS, change, platform, false, false)
}

fn removes(exit: &str) -> Value {
    json!({ "op": "remove_exit", "exit": exit })
}

fn adds(from: Value, on: &str, keys: &str, to: Value, steps: &[&str]) -> Value {
    let steps: Vec<Value> = steps.iter().map(|step| json!({ "do": step })).collect();
    json!({
        "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
        "steps": steps, "like": null,
    })
}

const ENDS: [&str; 4] = ["stop_recording", "recognize", "history", "insert"];

/// The exit on `on` of `keys`, by its id, with the circle it leaves.
fn exit_on(page: &Page, on: &str, keys: &str) -> (String, u32) {
    let exits = page.reads().exits;
    let found = exits
        .into_iter()
        .find(|exit| exit.on == on && exit.keys.as_deref() == Some(keys));
    found.map(|exit| (exit.id, exit.from)).unwrap()
}

/// A page with a recording that runs while [`KEY`] is down, and
/// that only its release ends.
fn while_down(platform: KeyPlatform, library: KeyboardImplementation) -> Page {
    let mut page = Page::new(platform, library);
    let new = json!({ "new": 0 });
    page.made(json!({ "op": "several", "edits": [
        adds(json!({ "circle": 0 }), "press", KEY, new.clone(), &["start_recording"]),
        adds(new, "release", KEY, json!({ "circle": 0 }), &ENDS),
    ]}));
    page
}

/// The states `view` warns of for a recording no key ends, by circle.
fn endless(view: &WorkflowView) -> BTreeSet<u32> {
    let states = view.without_end.iter();
    states
        .map(|end| view.diagram.states[end.state as usize].circle)
        .collect()
}

#[test]
fn a_release_that_alone_ends_a_recording_leaves_the_place_of_a_missing_end() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let page = while_down(platform, library);
            let (exit, circle) = exit_on(&page, "release", KEY);
            let said = foresees(&page, platform, &removes(&exit)).unwrap();
            assert_eq!(said.stays, [""; 0], "{platform:?} {library:?}");
            assert_eq!(said.told, Told::Changed, "{platform:?} {library:?}");
            let circles: BTreeSet<u32> = said.without_end.iter().map(|one| one.circle).collect();
            assert_eq!(circles, [circle].into(), "{platform:?} {library:?}");
        }
    }
}

#[test]
fn where_another_release_ends_it_none_loses_its_end() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let mut page = while_down(platform, library);
            let (first, circle) = exit_on(&page, "release", KEY);
            // Held on, it leads to a state whose release ends it too.
            let new = json!({ "new": 0 });
            page.made(json!({ "op": "several", "edits": [
                adds(json!({ "circle": circle }), "time", KEY, new.clone(), &[]),
                adds(new, "release", KEY, json!({ "circle": 0 }), &ENDS),
            ]}));
            let said = foresees(&page, platform, &removes(&first)).unwrap();
            assert_eq!(said.stays, [first], "{platform:?} {library:?}");
            // It leads to the same state with the key up, a state of its own.
            let to: Vec<u32> = said.stays_to.iter().map(|one| one.circle).collect();
            assert_eq!(to, [circle], "{platform:?} {library:?}");
            assert!(said.stays_to[0].number.is_some(), "{said:?}");
            assert!(
                said.without_end.iter().all(|one| one.circle == circle),
                "{platform:?} {library:?}: {said:?}"
            );
        }
    }
}

#[test]
fn a_press_goes_with_its_box() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let page = while_down(platform, library);
            let (exit, _) = exit_on(&page, "press", KEY);
            // The state it leads to, which the release leaves.
            let (_, circle) = exit_on(&page, "release", KEY);
            let said = foresees(&page, platform, &removes(&exit)).unwrap();
            assert_eq!(said.stays, [""; 0], "{platform:?} {library:?}");
            assert_eq!(said.without_end, [], "{platform:?} {library:?}");
            let Told::RemovedWith { circles, .. } = said.told else {
                panic!("{platform:?} {library:?}: {:?}", said.told);
            };
            assert_eq!(circles, [circle], "{platform:?} {library:?}");
        }
    }
}

/// What the page warns of already is no news of the change.
#[test]
fn a_state_without_an_end_before_is_not_said_again() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let mut page = while_down(platform, library);
            let (ends, _) = exit_on(&page, "release", KEY);
            page.made(removes(&ends));
            page.made(adds(
                json!({ "circle": 0 }),
                "press",
                OTHER,
                json!({ "new": 0 }),
                &[],
            ));
            let (exit, _) = exit_on(&page, "press", OTHER);
            let said = foresees(&page, platform, &removes(&exit)).unwrap();
            assert_eq!(said.without_end, [], "{platform:?} {library:?}");
        }
    }
}

/// Another key for a box, asked about before one is chosen: how many boxes hand
/// on the new key then, and of a release several presses lead to how many those
/// are, since the key is changed there.
#[test]
fn another_key_says_beforehand_what_goes_along_and_where_else_it_is_changed() {
    crate::workflow::complete::testing::switched_on(|| {
        let platform = KeyPlatform::Macos;
        let page = Page::new(platform, KeyboardImplementation::HandyKeys);
        let (mut handing_on, mut pressed_at) = (0, 0);
        let exits = page.reads().exits.into_iter();
        for exit in
            exits.filter(|exit| exit.on != "command" && exit.keys.as_deref() != Some("other"))
        {
            let asks = |keys: &str| json!({ "op": "change_key", "exits": [exit.id], "keys": keys });
            let said = foresees(&page, platform, &asks("")).unwrap();
            let chosen = foresees(&page, platform, &asks("ctrl+f9"));
            handing_on += usize::from(said.handing_on > 0);
            if said.pressed_at == 0 {
                assert_eq!(chosen.unwrap().handing_on, said.handing_on, "{}", exit.id);
                continue;
            }
            pressed_at += 1;
            assert_ne!(exit.on, "press");
            let refused = format!("several-presses:{}", said.pressed_at);
            assert_eq!(chosen.unwrap_err(), refused);
        }
        assert!(
            handing_on > 0 && pressed_at > 0,
            "{handing_on}, {pressed_at}"
        );
    });
}

#[test]
fn a_change_that_is_refused_says_why_and_nothing_is_changed() {
    let platform = KeyPlatform::Macos;
    let page = while_down(platform, LIBRARIES[0]);
    let before = serde_json::to_value(&page.settings).unwrap();
    let refused = foresees(&page, platform, &removes("no-such-exit"));
    assert_eq!(refused, Err("exit-not-found:no-such-exit".to_string()));
    let (exit, _) = exit_on(&page, "release", KEY);
    foresees(&page, platform, &removes(&exit)).unwrap();
    assert_eq!(serde_json::to_value(&page.settings).unwrap(), before);
}

/// Every box of every factory: what is said before is what is told after, the
/// box said to stay is drawn and does nothing, and each state newly warned of
/// was named.
#[test]
fn what_is_said_before_is_what_the_picture_shows_after() {
    let (mut stayed, mut ended) = (0, 0);
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let mut page = Page::new(platform, library);
            let before = page.reads();
            let was = view(&page.settings, &DEFAULTS, platform, false).unwrap();
            for exit in before.exits.iter().filter(|exit| exit.on != "command") {
                let at = format!("{platform:?} {library:?} {}", exit.id);
                let said = foresees(&page, platform, &removes(&exit.id)).unwrap();
                let done = page.made(removes(&exit.id));
                let is = view(&page.settings, &DEFAULTS, platform, false).unwrap();
                assert_eq!(said.told, done.told, "{at}");
                let drawn = is.diagram.transitions.iter().any(|way| {
                    way.exit.is_none()
                        && way.steps.is_empty()
                        && Some(&way.keys) == exit.keys.as_ref()
                        && is.diagram.states[way.from as usize].circle == exit.from
                });
                let stays = exit.on == "release" && drawn;
                assert_eq!(said.stays, exit_if(stays, &exit.id), "{at}");
                let named: BTreeSet<u32> = said.without_end.iter().map(|one| one.circle).collect();
                let news: BTreeSet<u32> =
                    endless(&is).difference(&endless(&was)).copied().collect();
                assert_eq!(named, news, "{at}");
                stayed += usize::from(stays);
                ended += news.len();
                page.made(done.undo.expect("its undo"));
            }
        }
    }
    assert!(
        stayed > 0 && ended > 0,
        "{stayed} stay, {ended} lose their end"
    );
}

fn exit_if(stays: bool, id: &str) -> Vec<String> {
    stays.then(|| id.to_string()).into_iter().collect()
}

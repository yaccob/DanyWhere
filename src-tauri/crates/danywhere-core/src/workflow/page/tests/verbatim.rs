//! A change stores exactly what is drawn (user, 2026-12-29: "dass eben
//! DanyWhere irgendwie selber was dazwischenlegt …, das will ich nicht"): the
//! changed box is another one in the file, and every other is the same by sign,
//! also where something is missing around it then. One example per kind of
//! change, each at a place where something once came along with it; after each
//! the file reads again, and undo gives the file there was.

use std::collections::{BTreeMap, BTreeSet};

use super::taking_away::{reached_by, Page, DEFAULTS};
use super::*;
use crate::settings::KeyboardImplementation::HandyKeys;
use crate::workflow::stored::{runs, Source};
use crate::workflow::templates::Template;
use crate::workflow::view::view;

const MACOS: KeyPlatform = KeyPlatform::Macos;
const KEY: &str = "ctrl+alt+f9";

/// The factory's workflow, and one with ends on keys of their own, which on
/// Linux can't be made for macOS: a template asks the system the tests run on.
fn starts() -> Vec<Page> {
    let factory = Page::new(MACOS, HandyKeys);
    if crate::settings::system_platform() == KeyPlatform::Linux {
        return vec![factory];
    }
    let mut template = Page::new(MACOS, HandyKeys);
    apply_template(
        &mut template.settings,
        &DEFAULTS,
        Template::SeparateKeys,
        MACOS,
    )
    .unwrap();
    stored::settle(&mut template.settings, MACOS, None);
    vec![factory, template]
}

fn copy(page: &Page) -> Page {
    let mut copy = Page::new(MACOS, HandyKeys);
    copy.settings = page.settings.clone();
    copy
}

fn workflow_of(settings: &AppSettings) -> Value {
    let values = settings.default_values.as_ref().unwrap();
    values.workflow.clone().unwrap()
}

/// The boxes of the file by their ids, and the rest of it but the notes.
fn file(page: &Page) -> (BTreeMap<String, Value>, Value) {
    let mut rest = workflow_of(&page.settings);
    let exits = rest["exits"].take();
    let notes = [
        crate::workflow::complete::COMPLETE,
        crate::workflow::edit::STANDS_FOR,
        crate::workflow::numbers::drawn::DRAWN,
        stored::FROM_LISTS,
    ];
    for note in notes {
        rest.as_object_mut().unwrap().remove(note);
    }
    let exits = exits.as_array().unwrap().iter();
    let by_id = exits.map(|exit| (exit["id"].as_str().unwrap().to_string(), exit.clone()));
    (by_id.collect(), rest)
}

/// Which workflow runs once the file is read again, as after a restart.
fn read_again(page: &Page) -> Source {
    let mut again = page.settings.clone();
    stored::settle(&mut again, MACOS, None);
    assert_eq!(
        workflow_of(&again),
        workflow_of(&page.settings),
        "read again"
    );
    let values = again.default_values.unwrap();
    runs(&values, again.hold_threshold_ms, MACOS, HandyKeys).1
}

/// The boxes that are others, gone or new after `change`, and what was told.
/// The file is read again, and undo gives the one there was.
fn differs(page: &mut Page, change: Value) -> (Vec<String>, Told) {
    let settings_before = page.settings.default_values.clone();
    let (before, rest) = file(page);
    let asked = tried(&page.settings, &DEFAULTS, &change, MACOS);
    assert_eq!(asked.err(), None, "asked before");
    let done = page.made(change);
    let (after, rest_after) = file(page);
    assert_eq!(rest_after, rest, "beside the boxes");
    let ids = before.keys().chain(after.keys());
    let mut other: Vec<String> = ids
        .filter(|id| before.get(*id) != after.get(*id))
        .cloned()
        .collect();
    other.sort();
    other.dedup();

    assert_eq!(read_again(page), Source::Stored, "never the lists instead");
    let mut undone = copy(page);
    undone.made(done.undo.expect("a change can be undone"));
    assert_eq!(undone.settings.default_values, settings_before, "undone");
    (other, done.told)
}

/// An end by a press whose key is let go of on the way to rest.
fn end(page: &Page) -> EditableExit {
    let exits = page.reads().exits;
    let ends = |exit: &&EditableExit| {
        exit.on == "press" && exit.to != 0 && exit.steps[0]["do"] == "stop_recording"
    };
    exits.iter().find(ends).unwrap().clone()
}

/// The press that starts a recording at rest.
fn start(page: &Page) -> EditableExit {
    let mut exits = page.reads().exits.into_iter();
    exits
        .find(|exit| exit.from == 0 && exit.on == "press")
        .unwrap()
}

/// The release that leads out of where `end` leads.
fn release_after(page: &Page, end: &EditableExit) -> EditableExit {
    let mut exits = page.reads().exits.into_iter();
    exits
        .find(|exit| exit.from == end.to && exit.on == "release")
        .unwrap()
}

/// An end led straight to rest leaves its key down there: it once got a state
/// that waits for the release in between, and stayed where it was.
#[test]
fn an_end_led_to_rest_with_its_key_down_leads_there() {
    for mut page in starts() {
        let end = end(&page);
        let to_rest = json!({ "op": "set_target", "exit": end.id, "to": { "circle": 0 } });
        let (other, told) = differs(&mut page, to_rest);
        assert_eq!((other, told), (vec![end.id.clone()], Told::Changed));
        let now = page.reads().exits;
        assert_eq!(now.iter().find(|one| one.id == end.id).unwrap().to, 0);
    }
}

/// Every end led back into the recording leaves the states they led to without
/// a way in: such a state once went with what was in it.
#[test]
fn a_state_nothing_leads_to_any_more_stays_in_the_file() {
    for mut page in starts() {
        let end = end(&page);
        let exits = page.reads().exits;
        let into = exits.iter().filter(|exit| exit.to == end.to);
        let mut ids: Vec<String> = into.map(|exit| exit.id.clone()).collect();
        let edits: Vec<Value> = ids
            .iter()
            .map(|id| json!({ "op": "set_target", "exit": id, "to": { "circle": end.from } }))
            .collect();
        let release = release_after(&page, &end);
        let (other, told) = differs(&mut page, json!({ "op": "several", "edits": edits }));
        ids.sort();
        assert_eq!((other, told), (ids, Told::Changed));
        assert!(page.reads().exits.iter().any(|exit| exit.id == release.id));
    }
}

/// Another key at a box is in that box alone: the release behind it stays that
/// of the old key, which once changed along.
#[test]
fn another_key_is_in_its_box_alone() {
    for mut page in starts() {
        for exit in [end(&page), start(&page)] {
            let key = json!({ "op": "change_key", "exits": [exit.id], "keys": KEY });
            let (other, told) = differs(&mut page, key);
            assert_eq!((other, told), (vec![exit.id], Told::Changed));
        }
    }
}

/// The end of the recording taken out of an end: it leads to rest while the
/// recording runs, which was once turned down.
#[test]
fn an_end_whose_actions_are_taken_away_stays_as_it_is_drawn() {
    for mut page in starts() {
        let end = end(&page);
        let nothing = json!({ "op": "set_steps_of_end", "exit": end.id, "steps": [] });
        let (other, told) = differs(&mut page, nothing);
        assert_eq!((other, told), (vec![end.id], Told::Changed));
    }
}

/// An end that does something else than the others of its entry of the lists
/// says so for itself, or the file wouldn't run any more.
#[test]
fn an_end_with_other_actions_is_another_box_alone() {
    for mut page in starts() {
        let end = end(&page);
        let mut steps = end.steps.as_array().unwrap().clone();
        steps.retain(|step| step["do"] != "insert" && step["do"] != "send_key");
        steps.push(json!({ "do": "clipboard" }));
        let other = json!({ "op": "set_steps", "exit": end.id, "steps": steps });
        let (other, told) = differs(&mut page, other);
        assert_eq!((other, told), (vec![end.id], Told::Changed));
    }
}

/// The release behind an end is one box, though every end on that key needs it:
/// the state before it stays without a way out.
#[test]
fn a_release_taken_away_is_that_box_alone() {
    for mut page in starts() {
        let release = release_after(&page, &end(&page));
        let remove = json!({ "op": "remove_exit", "exit": release.id });
        let (other, _) = differs(&mut page, remove);
        assert_eq!(other, [release.id]);
    }
}

/// The start taken away takes along what only it led to, and leaves every box one
/// still gets to from rest as it is, by sign.
#[test]
fn a_start_taken_away_takes_along_what_only_it_led_to() {
    for mut page in starts() {
        let start = start(&page);
        let mut exits = page.reads().exits;
        exits.retain(|exit| exit.id != start.id);
        let reached = reached_by(&exits);
        exits.retain(|exit| !reached.contains(&exit.from));
        let gone = exits.into_iter().map(|exit| exit.id);
        let gone: BTreeSet<String> = gone.chain([start.id.clone()]).collect();
        let remove = json!({ "op": "remove_exit", "exit": start.id });
        let (other, _) = differs(&mut page, remove);
        assert_eq!(BTreeSet::from_iter(other), gone);
    }
}

/// A box added into a recording that leads to rest with its key down: it is one
/// box, and once came with a second one, the release.
#[test]
fn a_box_added_is_one_box() {
    for mut page in starts() {
        let end = end(&page);
        let steps = ["stop_recording", "recognize", "history", "insert"];
        let steps: Vec<Value> = steps.iter().map(|step| json!({ "do": step })).collect();
        let add = json!({
            "op": "add_exit", "from": { "circle": end.from }, "on": "press", "keys": KEY,
            "to": { "circle": 0 }, "steps": steps, "like": null,
        });
        let count = file(&page).0.len();
        let (other, told) = differs(&mut page, add);
        assert_eq!((other.len(), told), (1, Told::Changed), "{other:?}");
        assert_eq!(file(&page).0.len(), count + 1);
    }
}

/// A box that leads into a new state is that box alone; the state is there by
/// it, under a number no state had, and has no way out yet.
#[test]
fn a_new_state_comes_with_one_box() {
    for mut page in starts() {
        let view = view(&page.settings, &DEFAULTS, MACOS, false).unwrap();
        let states = view.diagram.states.into_iter();
        let seen: Vec<u32> = states
            .flat_map(|state| [Some(state.circle), state.number])
            .flatten()
            .collect();
        let add = json!({
            "op": "add_exit", "from": { "circle": 0 }, "on": "press", "keys": KEY,
            "to": { "new": 0 }, "steps": [{ "do": "start_recording" }], "like": null,
        });
        let (other, told) = differs(&mut page, add);
        assert_eq!((other.len(), told), (1, Told::Changed), "{other:?}");
        let exits = page.reads().exits;
        let new = exits.iter().find(|exit| exit.id == other[0]).unwrap().to;
        assert!(!seen.contains(&new), "{new} in {seen:?}");
    }
}

/// A name is the name alone: every box stays.
#[test]
fn a_name_changes_no_box() {
    for mut page in starts() {
        let end = end(&page);
        let (before, _) = file(&page);
        let name = json!({ "op": "set_circle_name", "circle": { "circle": end.to }, "name": "Da" });
        page.made(name);
        assert_eq!(file(&page).0, before);
        assert_eq!(read_again(&page), Source::Stored);
    }
}

/// What can't be read in one way alone is turned down, and nothing is stored.
#[test]
fn only_what_can_t_be_read_is_turned_down() {
    for mut page in starts() {
        let (end, start) = (end(&page), start(&page));
        let add = |keys: &str, steps: Value| {
            json!({
                "op": "add_exit", "from": { "circle": 0 }, "on": "press", "keys": keys,
                "to": { "circle": 0 }, "steps": steps, "like": null,
            })
        };
        let twice = start.keys.as_deref().unwrap();
        let there = format!("key-in-state:{}", start.id);
        let cases = [
            (add(twice, json!([])), &*there),
            (add("", json!([])), "breaks:missing-key"),
            (add("ctrl+nothing", json!([])), "breaks:unreadable-key"),
            (add(KEY, json!([{ "do": "dance" }])), "breaks:unknown-step"),
            (
                json!({ "op": "set_hold_ms", "ms": 10 }),
                "hold-time-out-of-range:50-3000",
            ),
            (
                json!({ "op": "change_key", "exits": [end.id], "keys": "" }),
                "breaks:missing-key",
            ),
        ];
        let before = page.settings.default_values.clone();
        for (change, code) in cases {
            let asked = tried(&page.settings, &DEFAULTS, &change, MACOS).unwrap_err();
            assert_eq!(asked, code, "asked before: {change}");
            assert_eq!(page.make(&change).unwrap_err(), code, "{change}");
            assert_eq!(page.settings.default_values, before);
        }
    }
}

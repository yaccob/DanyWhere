//! Another key for one box, stored: what becomes of the lists of keys, of a
//! profile that follows the defaults and of the previous state, and the page's
//! two steps, the box and then "Change There Too", each taken back alone.

use super::*;
use crate::settings::AppSettings;
use crate::workflow::complete::testing;
use crate::workflow::page::KeyStays;

/// A key every system takes at rest.
const NEW: &str = "ctrl+f9";

/// Runs `check` as it is with the coordinator deciding and with the rules.
fn both(check: impl Fn()) {
    testing::switched_off(&check);
    testing::switched_on(&check);
}

fn put(memory: &MemoryFile, scope: &Scope, exit: &EditableExit, keys: &str) -> WorkflowEdited {
    let change = json!({ "op": "change_key", "exits": [exit.id], "keys": keys });
    edited(memory, scope, change)
}

/// The press at rest that starts a recording by a tap, and the press of the
/// same key that ends it then.
fn start_and_end(memory: &MemoryFile, scope: &Scope) -> (EditableExit, EditableExit) {
    let (start, free) = tapped_start(memory, scope);
    let exits = page_of(memory, scope).exits.into_iter();
    let mut ends = exits.filter(|exit| exit.from == free && exit.on == "press");
    let end = ends.find(|exit| exit.keys == start.keys).unwrap();
    (start, end)
}

/// The press at rest that starts a recording by a tap, and the state the
/// recording then runs on in.
fn tapped_start(memory: &MemoryFile, scope: &Scope) -> (EditableExit, u32) {
    let exits = page_of(memory, scope).exits;
    let presses = exits
        .iter()
        .filter(|exit| exit.from == 0 && exit.on == "press");
    let mut tapped = presses.filter_map(|start| {
        let mut down = exits.iter().filter(|exit| exit.from == start.to);
        let up = down.find(|exit| exit.on == "release")?;
        (up.to != 0 && up.steps == json!([])).then(|| (start.clone(), up.to))
    });
    tapped.next().unwrap()
}

/// The combinations of the four lists of `scope`.
fn lists_of(memory: &MemoryFile, scope: &Scope) -> [Vec<String>; 4] {
    let settings: AppSettings = crate::settings::load(memory);
    let values = values_of(&settings, scope).unwrap();
    [
        values
            .start_keys
            .iter()
            .map(|one| one.shortcut.clone())
            .collect(),
        values
            .hold_keys
            .iter()
            .map(|one| one.shortcut.clone())
            .collect(),
        values
            .end_keys
            .iter()
            .map(|one| one.shortcut.clone())
            .collect(),
        values
            .instruction_keys
            .iter()
            .map(|one| one.shortcut.clone())
            .collect(),
    ]
}

/// How many boxes of `scope` are on `keys`.
fn on_key(memory: &MemoryFile, scope: &Scope, keys: &str) -> usize {
    let exits = page_of(memory, scope).exits.into_iter();
    exits
        .filter(|exit| exit.keys.as_deref() == Some(keys))
        .count()
}

/// A key that starts and ends has an entry in several lists, and an end
/// shortcut ends in several states: one box of it on another key is more than
/// the lists can say, so they stay and the workflow says it.
#[test]
fn one_box_of_a_key_others_are_on_leaves_every_list_as_it_was() {
    both(|| {
        let boxes = ["the start", "the end"];
        let each =
            [Scope::Defaults, profile_scope()].map(|scope| boxes.map(|one| (scope.clone(), one)));
        for (scope, which) in each.into_iter().flatten() {
            let memory = with_profile();
            let before = state_of(&memory);
            let (start, end) = start_and_end(&memory, &scope);
            let exit = if which == "the start" { start } else { end };
            let old = exit.keys.clone().unwrap();
            let lists = lists_of(&memory, &scope);
            let theirs = page_of(&memory, &Scope::Defaults);
            let had = on_key(&memory, &scope, &old);
            let done = put(&memory, &scope, &exit, NEW);
            assert_eq!(done.told, Told::Changed, "{which}: nothing went with it");
            let moved = done.stays.as_ref().unwrap().moved.len();
            assert_eq!(
                moved > 1,
                which == "the start",
                "{moved}: with its releases"
            );
            for memory in [&memory, &restarted(&memory)] {
                assert_eq!(lists_of(memory, &scope), lists);
                assert_eq!(on_key(memory, &scope, &old), had - moved, "{which}");
                assert!(on_key(memory, &scope, NEW) >= moved, "{which}");
                let page = page_of(memory, &scope);
                assert!(page.changed && page.runs);
                if scope == Scope::Defaults {
                    // Who follows the defaults has the box on the new key too.
                    assert_eq!(page_of(memory, &profile_scope()).exits, page.exits);
                    assert_follows(memory);
                } else {
                    // A change in the profile is its own.
                    assert_eq!(page_of(memory, &Scope::Defaults), theirs);
                    assert_eq!(lists_of(memory, &Scope::Defaults), lists);
                }
            }
            let again = restarted(&memory);
            brought_back(&again, &scope).unwrap();
            assert_eq!(on_key(&again, &scope, &old), had);
            edited(&memory, &scope, done.undo.unwrap());
            assert_eq!(state_of(&memory), before);
        }
    });
}

#[test]
fn the_box_and_then_there_too_are_two_steps_and_undo_takes_each_back() {
    both(|| {
        for scope in [Scope::Defaults, profile_scope()] {
            for which in ["the start", "the end"] {
                let memory = with_profile();
                let before = state_of(&memory);
                let (start, end) = start_and_end(&memory, &scope);
                let old = start.keys.clone().unwrap();
                // What renaming it everywhere leaves.
                let everywhere = with_profile();
                let rename = json!({ "op": "rename_key", "from": old, "to": NEW });
                edited(&everywhere, &scope, rename);

                let exit = if which == "the start" { &start } else { &end };
                let first = put(&memory, &scope, exit, NEW);
                let one_box = state_of(&memory);
                let KeyStays {
                    keys,
                    there_too,
                    exits,
                    moved,
                } = first.stays.unwrap();
                assert_eq!(keys, old, "{which}");
                assert!(!exits.contains(&exit.id), "{which}");
                assert!(moved.contains(&exit.id), "{which}");
                let second = edited(&memory, &scope, there_too);
                assert_eq!(second.stays, None, "{which}");
                assert_eq!(on_key(&memory, &scope, &old), 0, "{which}");
                let made = [&memory, &everywhere].map(|memory| page_of(memory, &scope));
                assert_eq!(made[0].exits, made[1].exits, "{which}");
                let made = [&memory, &everywhere].map(|memory| lists_of(memory, &scope));
                assert_eq!(made[0], made[1], "{which}");

                edited(&memory, &scope, second.undo.unwrap());
                let page = page_of(&memory, &scope);
                assert!(on_key(&memory, &scope, &old) > 0, "{which}");
                let as_the_box_left_it = MemoryFile::holding(one_box);
                assert_eq!(
                    page.exits,
                    page_of(&as_the_box_left_it, &scope).exits,
                    "{which}"
                );
                let lists = [&memory, &as_the_box_left_it].map(|memory| lists_of(memory, &scope));
                assert_eq!(lists[0], lists[1], "{which}");
                edited(&memory, &scope, first.undo.unwrap());
                assert_eq!(state_of(&memory), before, "{which}");
            }
        }
    });
}

#[test]
fn there_too_isnt_made_once_something_changed_since() {
    both(|| {
        let memory = with_profile();
        let (start, _) = start_and_end(&memory, &Scope::Defaults);
        let done = put(&memory, &Scope::Defaults, &start, NEW);
        hold_ms(&memory, &Scope::Defaults, 700);
        let before = state_of(&memory);
        let late = change(&memory, &Scope::Defaults, done.stays.unwrap().there_too);
        assert_eq!(late.unwrap_err(), "changed-since");
        assert_eq!(state_of(&memory), before);
    });
}

/// Where the key is on no other box, nothing is said of it.
#[test]
fn a_key_no_other_box_is_on_stays_nowhere() {
    both(|| {
        let memory = with_profile();
        let scope = Scope::Defaults;
        let added = json!({
            "op": "add_exit", "from": { "circle": 0 }, "on": "press", "keys": "ctrl+f7",
            "to": { "circle": press_end(&page_of(&memory, &scope)).from },
            "steps": [{ "do": "start_recording" }],
        });
        edited(&memory, &scope, added);
        let exits = page_of(&memory, &scope).exits;
        let one = exits
            .iter()
            .find(|exit| exit.keys.as_deref() == Some("ctrl+f7"));
        assert_eq!(put(&memory, &scope, one.unwrap(), NEW).stays, None);
    });
}

//! A state keeps its number, which is what the picture, the overlay and the
//! tray call it, whatever is added to the workflow or taken away (#791): a
//! new one gets the next that is free, wherever it is added.

use std::collections::BTreeMap;

use super::taking_away::{Page, LIBRARIES, SYSTEMS};
use super::*;

/// Where each exit leaves and leads, by its id; to rest also where it leads
/// there by the releases of the keys still down, which come and go with it.
type Numbers = BTreeMap<String, (u32, u32)>;

fn numbers(page: &Page) -> Numbers {
    let exits = page.reads().exits;
    let to = |exit: &EditableExit| match rests(&exits, exit.to) {
        true => 0,
        false => exit.to,
    };
    let mine = exits
        .iter()
        .filter(|exit| !rests(&exits, exit.from) || exit.from == 0);
    mine.map(|exit| (exit.id.clone(), (exit.from, to(exit))))
        .collect()
}

/// `keys` tapped in state `from`, to a new state and back, as the page's form
/// adds it.
fn tapped(from: u32, keys: &str) -> Value {
    let way = |from: Value, on: &str, to: Value| {
        json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
            "steps": [], "like": null })
    };
    let new = |n: u32| json!({ "new": n });
    json!({ "op": "several", "edits": [
        way(json!({ "circle": from }), "press", new(1)),
        way(new(1), "release", new(0)),
        way(new(0), "press", new(2)),
        way(new(2), "release", json!({ "circle": from })),
    ] })
}

/// Adds at `from` and holds that every exit from before is where it was and
/// that the new states come after all the others.
fn adds(page: &mut Page, from: u32, keys: &str, at: &str) {
    let (before, states) = (numbers(page), page.reads().circles);
    page.made(tapped(from, keys));
    let after = numbers(page);
    for (exit, was) in &before {
        assert_eq!(after.get(exit), Some(was), "{at}: {keys} at {from}: {exit}");
    }
    let highest = states.iter().max().copied().unwrap_or(0);
    let now = page.reads().circles;
    let new: Vec<u32> = now.into_iter().filter(|c| !states.contains(c)).collect();
    let next: Vec<u32> = (1..=3).map(|n| highest + n).collect();
    assert_eq!(new, next, "{at}: {keys} at {from}");
}

#[test]
fn a_state_keeps_its_number_whatever_is_added_before_between_or_behind() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let mut page = Page::new(platform, library);
            let at = format!("{platform:?} {library:?}");
            adds(&mut page, 0, "ctrl+alt+f7", &at);
            // Each state in which nothing is recorded and no key is down: the
            // first is in the middle of its branch now, the last at the end. One
            // that waits for a key to go up is none, whichever combination a
            // command came there with.
            adds(&mut page, 0, "ctrl+alt+f8", &at);
            let open = |page: &Page| -> Vec<u32> {
                let read = page.reads();
                let ends = |state: u32| {
                    let mut exits = read.exits.iter().filter(|exit| exit.from == state);
                    exits.any(|exit| exit.phase != "idle")
                };
                let states = read.keys_at.iter();
                states
                    .filter(|state| !rests(&read.exits, state.circle))
                    .filter(|state| !state.down.iter().any(|key| key.always))
                    .filter(|state| !ends(state.circle))
                    .map(|state| state.circle)
                    .collect()
            };
            let states = open(&page);
            assert_eq!(states.len(), 2, "{at}: {states:?}");
            adds(&mut page, states[0], "ctrl+alt+f9", &at);
            adds(&mut page, states[0], "ctrl+alt+f10", &at);
            let last = *open(&page).last().unwrap();
            adds(&mut page, last, "ctrl+alt+f11", &at);

            // Each exit taken away: what is left keeps its numbers, and undo
            // brings back what went with its own.
            let whole = numbers(&page);
            for exit in whole.keys() {
                let done = page.remove(exit).unwrap_or_else(|code| panic!("{code}"));
                for (left, at_now) in numbers(&page) {
                    assert_eq!(
                        whole.get(&left),
                        Some(&at_now),
                        "{at}: without {exit}: {left}"
                    );
                }
                page.made(done.undo.expect("its undo"));
                assert_eq!(numbers(&page), whole, "{at}: {exit} back");
            }
        }
    }
}

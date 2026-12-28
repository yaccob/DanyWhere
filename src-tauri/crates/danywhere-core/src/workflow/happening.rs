//! Which exits of a workflow can happen at all, by some row of presses,
//! releases, hold times and commands from rest. The evaluator
//! ([`super::evaluator`]) is asked, and nobody else: what a change takes along
//! ([`super::edit`]) is what happened before it and happens no more.
//!
//! It is asked in every place some row leads to, with these rows left out,
//! since each leads where another one leads too:
//! - a key down that nothing waits for any more, there or further on, went up:
//!   where no exit waits for its release, that does nothing else;
//! - a cancelled or dropped recording is back where it began, which is a place
//!   come to before.
//!
//! The hold times of two keys pass in any order: either may have been down
//! for long before its circle waited for it.

use std::collections::{BTreeSet, HashSet, VecDeque};

use super::diagram::{modifiers_alone, other_key, reported_with};
use super::evaluator::{Evaluator, Happening, Origin, Place};
use super::keys::kinds;
use super::keys_at::StatePhase;
use super::model::{On, Workflow, OTHER_KEY, REST};
use super::walk::WaitedFor;

/// At most this many keys down at once, and this many places: a person has
/// ten fingers, and a workflow a page made is far smaller.
const MOST_HELD: usize = 6;
const MOST_PLACES: usize = 50_000;

/// The exits of `workflow` that can happen; `None` where there are too many
/// places to ask in all of them.
pub(super) fn happening(workflow: &Workflow) -> Option<HashSet<String>> {
    let evaluator = Evaluator::of(workflow);
    let waited_for = WaitedFor::anywhere(workflow);
    // Any other key is also one the workflow names, but not there: let go of
    // further on, it is that key.
    let named = |on: fn(&On) -> bool| -> BTreeSet<&str> {
        let exits = workflow.exits.iter().filter(|exit| on(&exit.on));
        let keys = exits.filter_map(|exit| exit.keys.as_deref());
        keys.map(str::trim).collect()
    };
    let mut others = named(|on| matches!(on, On::Press | On::Release | On::Time));
    others.remove(OTHER_KEY);
    others.insert(other_key(workflow));
    // Whether anything waits for any other key by that name.
    let follows_other = named(|on| matches!(on, On::Release | On::Time)).contains(OTHER_KEY);
    let mut found = HashSet::new();
    let mut known: HashSet<Place> = HashSet::from([Place::rest()]);
    let mut open = VecDeque::from([Place::rest()]);
    while let Some(place) = open.pop_front() {
        for event in events(&evaluator, &place, &others) {
            // No hold time passes by the clock, which stands still.
            let answer = evaluator.step(&place, &event, 0);
            found.extend(answer.refused);
            if answer.taken.is_empty() && answer.place.state != place.state {
                continue;
            }
            found.extend(answer.taken);
            let mut next = answer.place;
            let secret = evaluator.records(next.state) == StatePhase::Secret;
            next.down.retain(|down| {
                down.other && follows_other
                    || secret && down.began
                    || waited_for.is(next.state, &down.keys)
            });
            for down in &mut next.down {
                down.reported = down.keys.clone();
                down.began &= secret;
                down.since_ms = 0;
            }
            next.down.sort_by(|a, b| a.keys.cmp(&b.keys));
            next.modifiers = kinds(modifiers_alone(&next));
            next.origin = Origin::default();
            next.quiet = REST;
            if !known.contains(&next) {
                if known.len() >= MOST_PLACES {
                    return None;
                }
                known.insert(next.clone());
                open.push_back(next);
            }
        }
    }
    Some(found)
}

/// What can happen at `place`; `others` are the keys that can be any other
/// key.
fn events(evaluator: &Evaluator, place: &Place, others: &BTreeSet<&str>) -> Vec<Happening> {
    let mut events = Vec::new();
    let press = |keys: &str| Happening::Press(reported_with(keys, modifiers_alone(place)));
    for exit in evaluator.possible(place) {
        let keys = exit.keys.as_deref().unwrap_or_default().trim();
        match exit.on {
            On::Press if place.down.len() >= MOST_HELD => {}
            On::Press if keys == OTHER_KEY => events.extend(others.iter().map(|keys| press(keys))),
            On::Press => events.push(press(keys)),
            On::Command => events.push(Happening::Command(keys.to_string())),
            _ => {}
        }
    }
    for down in &place.down {
        events.push(Happening::Release(down.keys.clone()));
        events.push(Happening::Hold(down.keys.clone()));
    }
    events
}

//! What a workflow says that can't be: a key pressed that is down already,
//! one held that was held already, and rest with a key down. Which event
//! can happen to a key and what rest is, the rules say
//! ([`super::rules`]); which keys are down where, the walk.
//!
//! A workflow read from a file may have any of it and runs all the same;
//! only a change that brings it is turned down ([`brought`]).

use super::down::Down;
use super::edit::Edit;
use super::keys::same_key;
use super::keys_at::walks;
use super::model::{On, Workflow, OTHER_KEY};
use super::rules::{rules, KeyIs};

/// The key is down on every way into the state the press leaves.
const STILL_DOWN: &str = "key-still-down";
/// The key's hold time has passed on every way into the state on which it
/// is down.
const ALREADY_HELD: &str = "key-already-held";
/// The exit leads to rest with the key down on some way.
pub(super) const REST_WITH_KEY: &str = "rest-with-key-down";

/// One exit that can't be as it is, and the key that keeps it from that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Impossible {
    pub exit: String,
    pub code: &'static str,
    pub keys: String,
}

/// What of `workflow` can't be, in the order of its exits.
pub(super) fn impossible(workflow: &Workflow) -> Vec<Impossible> {
    let walks = walks(workflow);
    let mut found = Vec::new();
    for exit in &workflow.exits {
        let mut say = |code: &'static str, keys: &str| {
            found.push(Impossible {
                exit: exit.id.clone(),
                code,
                keys: keys.to_string(),
            })
        };
        let keys = exit.keys.as_deref().map(str::trim).unwrap_or_default();
        let code = match exit.on {
            On::Press if keys != OTHER_KEY => Some(STILL_DOWN),
            On::Time => Some(ALREADY_HELD),
            _ => None,
        };
        let walk = walks.iter().find(|(named, _)| same_key(named, keys));
        if let (Some(code), Some((_, walk))) = (code, walk) {
            let here = walk.states.iter().filter(|state| state.circle == exit.from);
            let ways: Vec<KeyIs> = here.map(|state| state.key(keys)).collect();
            let can = ways.iter().any(|is| rules().after(&exit.on, *is).is_some());
            // Holding what is never down lacks its press, which the checks say.
            if !can && ways.iter().any(|is| *is != KeyIs::Up) {
                say(code, keys);
            }
        }
        for (_, walk) in &walks {
            for (_, named) in walk.rest_with_key.iter().filter(|(id, _)| *id == exit.id) {
                say(REST_WITH_KEY, named);
            }
        }
    }
    found
}

/// The refusal of `edit`, which made `after` of `before`, where it brings
/// something that can't be: its code with the key (`key-still-down:f9`). An
/// undo brings back what was there. Rest with a key down is turned down only
/// where the workflow had none: one the lists make, or an older file, says
/// so of every end a press takes. And only where the key is surely down there,
/// as completing has it ([`Down::after`]): one whose release the state before
/// has no exit for may have gone up, and one that is down on some ways alone.
pub(super) fn brought(before: &Workflow, after: &Workflow, edit: &Edit) -> Option<String> {
    if matches!(edit, Edit::Replace { .. }) {
        return None;
    }
    let has = impossible(after);
    if has.is_empty() {
        return None;
    }
    let had = impossible(before);
    let older = had.iter().any(|one| one.code == REST_WITH_KEY);
    let down = Down::of(after);
    let stays_down = |one: &Impossible| {
        let mut exits = after.exits.iter();
        let taken = exits.find(|exit| exit.id == one.exit);
        let held = taken.and_then(|exit| down.after(exit)).unwrap_or_default();
        held.values().any(|key| same_key(&key.name, &one.keys))
    };
    has.into_iter()
        .filter(|one| one.code != REST_WITH_KEY || !older && stays_down(one))
        .find(|one| !had.contains(one))
        .map(|one| format!("{}:{}", one.code, one.keys))
}

#[cfg(test)]
mod tests;

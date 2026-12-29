//! What a workflow says that can't be: a key pressed that is down already,
//! one held that was held already, and rest with a key down. Which event
//! can happen to a key and what rest is, the rules say
//! ([`super::rules`]); which keys are down where, the walk, and so also that a
//! key whose release nothing waits for any more counts as up.
//!
//! A workflow read from a file may have any of it and runs all the same;
//! only a change that brings it is turned down ([`brought`]).

use super::edit::Edit;
use super::keys::same_key;
use super::keys_at::walks;
use super::model::{On, Workflow, OTHER_KEY};
use super::rules::{rules, KeyIs};
use super::walk::Walk;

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
    // Each of `walks` names its key also where nothing waits for it. The one
    // that names none leaves such a key out, but knows none handed on to the
    // app in front: a key is down at rest where both say so.
    let waited_for = Walk::of(workflow).rest_with_key;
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
            for one in walk.rest_with_key.intersection(&waited_for) {
                let (id, named) = one;
                if *id == exit.id {
                    say(REST_WITH_KEY, named);
                }
            }
        }
    }
    found
}

/// The refusal of `edit`, which made `after` of `before`, where it brings
/// something that can't be: its code with the key (`key-still-down:f9`). An
/// undo brings back what was there. Rest with a key down is turned down only
/// where the workflow had none: one the lists make, or an older file, says
/// so of every end a press takes.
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
    has.into_iter()
        .find(|one| !had.contains(one) && !(older && one.code == REST_WITH_KEY))
        .map(|one| format!("{}:{}", one.code, one.keys))
}

#[cfg(test)]
mod tests;

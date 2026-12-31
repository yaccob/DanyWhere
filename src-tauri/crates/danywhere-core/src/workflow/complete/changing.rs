//! The circles of a complete workflow that only wait for a release, and the
//! workflow without them, as an older file has it: what the coordinator reads
//! ([`super::whole`]).
//!
//! A circle that waits belongs to nobody but the exits into it, until a person
//! draws at it (`change::still_waiting`). From then on it is a circle like any
//! other.

use std::collections::BTreeSet;

use super::{made, COMPLETE};
use crate::workflow::down::named;
use crate::workflow::edit::Edit;
use crate::workflow::keys::same_key;
use crate::workflow::model::{Exit, On, Workflow, REST};

/// `workflow` as an older file has it: without the circles that still only
/// wait. [`super::complete`] makes the same of it again.
pub fn older(workflow: &Workflow) -> Workflow {
    without(workflow, &waits(workflow))
}

/// The circles of `workflow` that only wait for the release of the keys an
/// end left down: those completing made, but where a person drew at one.
pub fn waits(workflow: &Workflow) -> Vec<u32> {
    let mut drawn: BTreeSet<u32> = BTreeSet::new();
    let mut circles = made(workflow);
    circles.retain(|&circle| {
        let mut out = workflow.exits_from(circle).peekable();
        circle != REST && out.peek().is_some() && out.all(|exit| exit.on == On::Release)
    });
    loop {
        let before = circles.len();
        circles.retain(|circle| {
            let mut out = workflow.exits_from(*circle);
            !drawn.contains(circle) && !out.any(|exit| drawn.contains(&exit.to))
        });
        if circles.len() == before {
            return circles;
        }
        let made = made(workflow).into_iter();
        drawn.extend(made.filter(|circle| !circles.contains(circle)));
    }
}

/// Whether `edit` is an undo, or holds one.
pub(in crate::workflow) fn puts_back(edit: &Edit) -> bool {
    match edit {
        Edit::Replace { .. } => true,
        Edit::Several { edits } => edits.iter().any(puts_back),
        _ => false,
    }
}

/// `workflow` without `circles`, which wait: what led there leads to rest,
/// and what they do as a key goes up rest does again.
fn without(workflow: &Workflow, circles: &[u32]) -> Workflow {
    let mut older = workflow.clone();
    older.extra.remove(COMPLETE);
    let (waiting, mut exits): (Vec<Exit>, Vec<Exit>) = older
        .exits
        .drain(..)
        .partition(|exit| circles.contains(&exit.from));
    for exit in &mut exits {
        if circles.contains(&exit.to) {
            exit.to = REST;
        }
    }
    for mut exit in waiting {
        if circles.contains(&exit.to) {
            exit.to = REST;
        }
        exit.from = REST;
        let nothing = exit.steps.is_empty() && exit.to == REST;
        let mut at_rest = exits.iter().filter(|other| other.from == REST);
        // One key for a release, whatever modifiers each names, as completing
        // reads those at rest.
        let there = at_rest.any(|other| {
            let own = |key: &str| {
                exit.triggers()
                    .filter_map(named)
                    .any(|own| same_key(key, own))
            };
            other.on == On::Release && other.triggers().filter_map(named).any(own)
        });
        if !nothing && !there {
            exits.push(exit);
        }
    }
    older.exits = exits;
    older
}

#[cfg(test)]
mod tests;

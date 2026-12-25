//! The circles in which a recording would run that no key ends: for the page
//! "Workflow", which refuses a change that makes one (`stored::edit_layer`).
//! The checks' own rule, a way to rest from every circle
//! ([`super::Problem::NoWayToRest`]), counts the commands from outside too,
//! which every circle of a recording has as the lists make it and which the
//! page doesn't draw: a person who took the last box away that ends a
//! recording would have nothing left to press.

use std::collections::{BTreeSet, HashSet};

use super::checks::{phases_of, Phase};
use super::from_lists::Made;
use super::model::{On, OTHER_KEY};
use super::walk::Walk;

/// The circles of `made` that a key starts or leads a recording into and
/// that, with the keys that can be down there, no key leads out of to a
/// circle without a recording. Only the presses of the exits `heard` count
/// (those that come to DanyWhere, `registration::heard`, or all), and no
/// command. "Any other key" ends
/// nothing by itself: only a secret recording hears one, while its own key
/// is down; so a secret recording whose key is up is one of these as well,
/// since nothing shows that it runs.
pub(super) fn circles_without_end(made: &Made, heard: &HashSet<String>) -> BTreeSet<u32> {
    let mut by_keys = made.workflow.clone();
    by_keys.exits.retain(|exit| match exit.on {
        On::Press => exit.keys.as_deref() != Some(OTHER_KEY) && heard.contains(&exit.id),
        On::Release | On::Time => true,
        On::Command | On::Unknown(_) => false,
    });
    let phases = phases_of(&made.workflow);
    let runs = |circle: u32| {
        phases
            .get(&circle)
            .is_some_and(|phase| *phase != Phase::Idle)
    };
    let walk = Walk::of(&by_keys);
    // Not followed to the end, nothing is said.
    if walk.states.len() >= super::walk::MOST_STATES {
        return BTreeSet::new();
    }
    let mut into: Vec<Vec<usize>> = vec![Vec::new(); walk.states.len()];
    for (from, tos) in walk.edges.iter().enumerate() {
        for &to in tos {
            into[to].push(from);
        }
    }
    let mut open: Vec<usize> = (0..walk.states.len())
        .filter(|&at| !runs(walk.states[at].circle))
        .collect();
    let mut ends: HashSet<usize> = open.iter().copied().collect();
    while let Some(at) = open.pop() {
        for &from in &into[at] {
            if ends.insert(from) {
                open.push(from);
            }
        }
    }
    walk.states
        .iter()
        .enumerate()
        .filter(|(at, state)| {
            !ends.contains(at)
                || phases.get(&state.circle) == Some(&Phase::Secret) && state.held.is_empty()
        })
        .map(|(_, state)| state.circle)
        .collect()
}

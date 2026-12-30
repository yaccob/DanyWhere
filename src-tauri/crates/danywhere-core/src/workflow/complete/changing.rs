//! What the lists of keys change in a complete workflow is made to the older
//! form of it, which is then completed anew ([`super::complete`]). So the
//! circles that wait for a release always fit the exits that lead to them,
//! whatever became of a key.
//!
//! A circle that waits belongs to nobody but the exits into it, until a person
//! draws at it (`change::still_waiting`). From then on it is a circle like any
//! other.
//!
//! To the person nothing moves: a circle that waits keeps its number and the
//! ids of its exits, by the keys it waits for, and where those changed by the
//! exits that lead to it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;

use super::{anew, made, switched_on, COMPLETE};
use crate::workflow::down::{named, names, Down};
use crate::workflow::edit::{keep_origins_of_its_exits, Edit};
use crate::workflow::keys::{normalized, same_key};
use crate::workflow::model::{Exit, On, Workflow, REST};
use crate::workflow::numbers::drawn::beside_circles;

/// A circle that waits, as it was before the change.
struct Waits {
    circle: u32,
    /// The keys down in it.
    keys: Vec<String>,
    /// The exits that lead to it from elsewhere.
    into: BTreeSet<String>,
    /// The exits out of it: the key of each, and its id.
    out: Vec<(String, String)>,
}

/// A workflow without the circles that wait, as an older file has it.
pub(in crate::workflow) struct Older {
    pub workflow: Workflow,
    was: Workflow,
    waits: Vec<Waits>,
    /// The circles that wait for one of several keys ([`for_one_of_several`]).
    several: BTreeSet<u32>,
}

impl Older {
    /// The form the lists of keys change `workflow` in; `None` while nothing is
    /// completed.
    pub fn of(workflow: &Workflow) -> Option<Self> {
        if !switched_on() {
            return None;
        }
        let several = for_one_of_several(workflow);
        let circles = those_that_wait(workflow, several.clone());
        let down = Down::of(workflow);
        let waits = circles.iter().map(|&circle| {
            let held = down.in_circle.get(&circle);
            let held = held.map(names).unwrap_or_default().into_iter();
            let mut into: BTreeSet<String> = BTreeSet::new();
            for exit in &workflow.exits {
                if exit.to == circle && !circles.contains(&exit.from) {
                    into.insert(exit.id.clone());
                }
            }
            let out = workflow.exits_from(circle);
            Waits {
                circle,
                keys: held.map(|key| key.normalized.clone()).collect(),
                into,
                out: out.map(|exit| (key_of(exit), exit.id.clone())).collect(),
            }
        });
        let waits = waits.collect();
        Some(Self {
            workflow: without(workflow, &circles),
            was: workflow.clone(),
            waits,
            several,
        })
    }

    /// `next`, made of [`Self::workflow`], complete.
    pub fn completed(&self, next: &Workflow) -> Workflow {
        let mut workflow = anew(next);
        self.keep_numbers(next, &mut workflow);
        self.keep_ids(&mut workflow);
        let still = workflow.circle_numbers();
        let mut marked = made(&workflow);
        marked.extend(self.several.iter().filter(|circle| still.contains(circle)));
        marked.sort_unstable();
        marked.dedup();
        workflow.extra.insert(COMPLETE.to_string(), marked.into());
        keep_origins_of_its_exits(&mut workflow);
        workflow
    }

    /// Gives the circles made in `now`, of `older`, the numbers they had.
    fn keep_numbers(&self, older: &Workflow, now: &mut Workflow) {
        let circles = made(now);
        if circles.is_empty() {
            return;
        }
        let down = Down::of(now);
        let keys_in = |circle: &u32| -> Vec<String> {
            let held = down.in_circle.get(circle).map(names).unwrap_or_default();
            held.into_iter().map(|key| key.normalized.clone()).collect()
        };
        let mut numbers: BTreeMap<u32, u32> = BTreeMap::new();
        let mut left: Vec<&Waits> = self.waits.iter().collect();
        for circle in &circles {
            let keys = keys_in(circle);
            if let Some(at) = left.iter().position(|waits| waits.keys == keys) {
                numbers.insert(*circle, left.remove(at).circle);
            }
        }
        for circle in &circles {
            if numbers.contains_key(circle) {
                continue;
            }
            let leads_there = |waits: &&Waits| {
                let mut into = now.exits.iter().filter(|exit| exit.to == *circle);
                into.any(|exit| waits.into.contains(&exit.id))
            };
            if let Some(at) = left.iter().position(leads_there) {
                numbers.insert(*circle, left.remove(at).circle);
            }
        }
        let mut free = older.free_circles();
        let shown = beside_circles(&self.was);
        for circle in circles {
            if !numbers.contains_key(&circle) {
                let mut taken: Vec<u32> = numbers.values().copied().collect();
                taken.extend(&shown);
                let number = free.by_ref().find(|number| !taken.contains(number));
                numbers.insert(circle, number.unwrap_or(circle));
            }
        }
        for exit in &mut now.exits {
            for circle in [&mut exit.from, &mut exit.to] {
                *circle = numbers.get(circle).copied().unwrap_or(*circle);
            }
        }
        let mut marked: Vec<u32> = numbers.into_values().collect();
        marked.sort_unstable();
        let marked = marked.into_iter().map(Value::from).collect();
        now.extra.insert(COMPLETE.to_string(), marked);
    }

    /// Gives the exits out of the circles that wait in `now` the ids they had.
    fn keep_ids(&self, now: &mut Workflow) {
        let circles = made(now);
        let mut taken: BTreeSet<String> = now
            .exits
            .iter()
            .filter(|exit| !circles.contains(&exit.from))
            .map(|exit| exit.id.clone())
            .collect();
        let mut ids: HashMap<usize, String> = HashMap::new();
        for waits in &self.waits {
            if !circles.contains(&waits.circle) {
                continue;
            }
            let exits = now.exits.iter().enumerate();
            let mut open: Vec<(usize, String)> = exits
                .filter(|(_, exit)| exit.from == waits.circle)
                .map(|(at, exit)| (at, key_of(exit)))
                .collect();
            let mut left: Vec<&(String, String)> = waits.out.iter().collect();
            left.retain(|(_, id)| !taken.contains(id));
            open.retain(|(at, key)| {
                let Some(same) = left.iter().position(|(was, _)| was == key) else {
                    return true;
                };
                ids.insert(*at, left.remove(same).1.clone());
                false
            });
            for ((at, _), (_, id)) in open.into_iter().zip(left) {
                ids.insert(at, id.clone());
            }
        }
        taken.extend(ids.values().cloned());
        let mut further = 0;
        for (at, exit) in now.exits.iter_mut().enumerate() {
            if !circles.contains(&exit.from) {
                continue;
            }
            exit.id = ids.remove(&at).unwrap_or_else(|| loop {
                further += 1;
                let id = format!("x{further}");
                if taken.insert(id.clone()) {
                    break id;
                }
            });
        }
    }
}

/// `workflow` as an older file has it: without the circles that still only
/// wait. [`super::complete`] makes the same of it again.
pub fn older(workflow: &Workflow) -> Workflow {
    without(workflow, &waits(workflow))
}

/// The circles of `workflow` that only wait for the release of the keys an
/// end left down: those completing made, but where a person drew at one.
pub fn waits(workflow: &Workflow) -> Vec<u32> {
    those_that_wait(workflow, BTreeSet::new())
}

/// Whether `edit` is an undo, or holds one.
pub(in crate::workflow) fn puts_back(edit: &Edit) -> bool {
    match edit {
        Edit::Replace { .. } | Edit::RenameInstead { .. } => true,
        Edit::Several { edits } => edits.iter().any(puts_back),
        _ => false,
    }
}

fn key_of(exit: &Exit) -> String {
    normalized(exit.keys.as_deref().unwrap_or_default())
}

/// The circles made in `workflow` in which one of several keys is let go of,
/// by the way one came: a box got another key than the others that lead there
/// (`edit::key_of_box`). They wait like the rest, but stay as they are.
fn for_one_of_several(workflow: &Workflow) -> BTreeSet<u32> {
    let circles = made(workflow);
    if circles.is_empty() {
        return BTreeSet::new();
    }
    let down = Down::of(workflow);
    let more_than_down = |circle: &u32| {
        let held = down.in_circle.get(circle).map(names).unwrap_or_default();
        let out = workflow.exits_from(*circle);
        out.filter(|exit| exit.on == On::Release).count() > held.len()
    };
    circles.into_iter().filter(more_than_down).collect()
}

/// The circles made in `workflow` that still only wait: without those of
/// `drawn`, and those that lead there.
fn those_that_wait(workflow: &Workflow, mut drawn: BTreeSet<u32>) -> Vec<u32> {
    let mut circles = made(workflow);
    circles.retain(|&circle| {
        let mut out = workflow.exits_from(circle).peekable();
        circle != REST && out.peek().is_some() && out.all(|exit| exit.on == On::Release)
    });
    drawn.retain(|circle| circles.contains(circle));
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
            other.on == On::Release
                && matches!((named(other), named(&exit)), (Some(a), Some(b)) if same_key(a, b))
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

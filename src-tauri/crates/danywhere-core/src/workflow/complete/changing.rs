//! A change of a complete workflow: made to the older form of it, which is
//! then completed anew ([`super::complete`]). So the circles that wait for a
//! release always fit the exits that lead to them, whatever the change did to
//! a key, an event, a target or an exit, and a change does the same whether
//! the workflow was completed before it or after.
//!
//! A circle that waits belongs to nobody but the exits into it, until a
//! person draws at it: gives a release there steps, takes it away, adds an
//! exit, names the circle. From then on it is a circle like any other
//! ([`drawn_at`]), and with it those that lead to it. Leading another exit
//! there is no such change: it leads to rest, by the releases of the keys that
//! are down on its own way ([`to_rest`]).
//!
//! To the person nothing moves: a circle that waits keeps its number and the
//! ids of its exits, by the keys it waits for, and where those changed by the
//! exits that lead to it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;

use super::{anew, made, switched_on, with_its_own, COMPLETE};
use crate::workflow::down::{named, names, Down};
use crate::workflow::edit::{keep_origins_of_its_exits, Edit, Edited, Target, Told};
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
    /// The change as it is made to [`Self::workflow`].
    pub edit: Edit,
    was: Workflow,
    waits: Vec<Waits>,
    /// The circles that wait for one of several keys ([`for_one_of_several`]).
    several: BTreeSet<u32>,
}

impl Older {
    /// The form `edit` is made to; `None` where it is made to `workflow` as it
    /// is: while nothing is completed, and by an undo, which brings a whole
    /// workflow back.
    pub fn of(workflow: &Workflow, edit: &Edit) -> Option<Self> {
        if !switched_on() || puts_back(edit) {
            return None;
        }
        let several = for_one_of_several(workflow);
        let mut drawn = several.clone();
        drawn_at(workflow, edit, &mut drawn);
        let circles = those_that_wait(workflow, drawn);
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
            edit: to_rest(edit, &circles),
            was: workflow.clone(),
            waits,
            several,
        })
    }

    /// [`Self::of`] for a change the lists of keys make of `workflow`, which
    /// draws at none of the circles that wait.
    pub fn beside_lists(workflow: &Workflow) -> Option<Self> {
        Self::of(workflow, &Edit::Several { edits: Vec::new() })
    }

    /// The numbers of the circles that wait, which no new circle may take.
    pub fn numbers(&self) -> Vec<u32> {
        self.waits.iter().map(|waits| waits.circle).collect()
    }

    /// `edited`, made to [`Self::workflow`], complete. What is told stays: a
    /// circle that waits comes and goes with the box before it, as part of it.
    pub fn completed(&self, edited: Edited) -> Edited {
        if edited.told == Told::Unchanged {
            return Edited {
                workflow: self.was.clone(),
                told: Told::Unchanged,
            };
        }
        let mut workflow = anew(&edited.workflow);
        self.keep_numbers(&edited.workflow, &mut workflow);
        self.keep_ids(&mut workflow);
        let still = workflow.circle_numbers();
        let mut marked = made(&workflow);
        marked.extend(self.several.iter().filter(|circle| still.contains(circle)));
        marked.sort_unstable();
        marked.dedup();
        workflow.extra.insert(COMPLETE.to_string(), marked.into());
        keep_origins_of_its_exits(&mut workflow);
        Edited { workflow, ..edited }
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

/// A person's change of a complete workflow, made to it as it stands
/// (`edit::apply`): a circle that waits belongs to the boxes that lead into it.
/// The changed box gets one of its own, or shares one that waits for the same
/// keys, and one nobody leads into any more goes with it. No other box is led
/// elsewhere, and none of theirs comes or goes.
pub(in crate::workflow) struct InPlace {
    /// The change, with rest for each circle that waits it leads something to.
    pub edit: Edit,
    /// The circles that wait and the change doesn't draw at.
    pub waits: Vec<u32>,
    /// The workflow without them, in which every end by a press leads to rest.
    pub older: Workflow,
    /// The exits the change names.
    named: BTreeSet<String>,
}

impl InPlace {
    /// `None` while nothing is completed, and for an undo, which brings a whole
    /// workflow back.
    pub fn of(workflow: &Workflow, edit: &Edit) -> Option<Self> {
        if !switched_on() || puts_back(edit) {
            return None;
        }
        let mut drawn = BTreeSet::new();
        drawn_at(workflow, edit, &mut drawn);
        let waits = those_that_wait(workflow, drawn);
        let several = for_one_of_several(workflow);
        let others: Vec<u32> = waits
            .iter()
            .copied()
            .filter(|one| !several.contains(one))
            .collect();
        let mut named = BTreeSet::new();
        names_exits(edit, &mut named);
        Some(Self {
            edit: to_rest(edit, &others),
            older: without(workflow, &waits),
            waits,
            named,
        })
    }

    /// Gives the boxes the change made or changed in `changed`, of `was`, the
    /// circles that wait for the keys they leave down; a new one gets none of
    /// the numbers `taken`. `false` where one of them can't have it.
    pub fn give(&self, was: &Workflow, changed: &mut Workflow, taken: &[u32]) -> bool {
        let (before, now) = (Down::of(was), Down::of(changed));
        let left_down = |down: &Down, exit: &Exit| -> Vec<String> {
            let held = down.after(exit).unwrap_or_default();
            names(&held)
                .into_iter()
                .map(|key| key.normalized.clone())
                .collect()
        };
        let mut its = BTreeSet::new();
        for exit in &mut changed.exits {
            let old = was.exits.iter().find(|old| old.id == exit.id);
            if old.is_some() && !self.named.contains(&exit.id) {
                continue;
            }
            its.insert(exit.id.clone());
            let another = old.is_none_or(|old| left_down(&before, old) != left_down(&now, exit));
            if another && self.waits.contains(&exit.to) {
                exit.to = REST;
            }
        }
        let still = changed.circle_numbers();
        let marked = self.waits.iter().filter(|circle| still.contains(circle));
        let marked: Vec<Value> = marked.map(|circle| Value::from(*circle)).collect();
        changed.extra.insert(COMPLETE.to_string(), marked.into());
        let Some(complete) = with_its_own(changed, &its, taken) else {
            return made(was).is_empty();
        };
        *changed = complete;
        true
    }

    /// Leaves out of the mark of `changed` the circles that went.
    pub fn mark(&self, changed: &mut Workflow) {
        let still = changed.circle_numbers();
        let mut marked = made(changed);
        marked.retain(|circle| still.contains(circle));
        marked.sort_unstable();
        marked.dedup();
        changed.extra.insert(COMPLETE.to_string(), marked.into());
    }

    /// `exits` that went without those out of a circle that waits: they are part
    /// of the box that led there.
    pub fn told(&self, was: &Workflow, exits: Vec<String>) -> Vec<String> {
        let part = |id: &String| {
            let mut all = was.exits.iter();
            all.any(|exit| exit.id == *id && self.waits.contains(&exit.from))
        };
        exits.into_iter().filter(|id| !part(id)).collect()
    }
}

/// The exits `edit` leads elsewhere, or whose keys or actions it changes.
fn names_exits(edit: &Edit, named: &mut BTreeSet<String>) {
    match edit {
        Edit::SetEvent { exit, .. }
        | Edit::SetTarget { exit, .. }
        | Edit::SetSteps { exit, .. }
        | Edit::SetStepsOfEnd { exit, .. } => {
            named.insert(exit.clone());
        }
        Edit::Several { edits } => edits.iter().for_each(|edit| names_exits(edit, named)),
        _ => {}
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

/// `edit` with rest for each of `circles`, which wait, it leads something to:
/// one of them fits the keys down on the ways that led there alone.
fn to_rest(edit: &Edit, circles: &[u32]) -> Edit {
    let mut edit = edit.clone();
    match &mut edit {
        Edit::SetTarget { to, .. } | Edit::AddExit { to, .. } => {
            if matches!(to, Target::Circle(circle) if circles.contains(circle)) {
                *to = Target::Circle(REST);
            }
        }
        Edit::Several { edits } => {
            for edit in edits {
                *edit = to_rest(edit, circles);
            }
        }
        _ => {}
    }
    edit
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

/// The circles made in `workflow` that still only wait: without those a person
/// draws at with a change (`drawn`), and those that lead there.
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

/// The circles `edit` changes something at.
fn drawn_at(workflow: &Workflow, edit: &Edit, circles: &mut BTreeSet<u32>) {
    let exit_of = |id: &str| workflow.exits.iter().find(|exit| exit.id == id);
    let mut at = |target: &Target| {
        if let Target::Circle(circle) = target {
            circles.insert(*circle);
        }
    };
    match edit {
        Edit::SetEvent { exit, .. }
        | Edit::SetTarget { exit, .. }
        | Edit::SetSteps { exit, .. }
        | Edit::SetPieces { exit, .. }
        | Edit::SetStepsOfEnd { exit, .. }
        | Edit::SetPiecesOfEnd { exit, .. }
        | Edit::SetExitMs { exit, .. }
        | Edit::RemoveExit { exit } => {
            if let Some(exit) = exit_of(exit) {
                at(&Target::Circle(exit.from));
            }
        }
        Edit::AddExit { from, like, .. } => {
            at(from);
            if let Some(exit) = like.as_deref().and_then(exit_of) {
                at(&Target::Circle(exit.from));
            }
        }
        Edit::SetCircleName { circle, .. } => at(circle),
        Edit::Several { edits } => {
            for edit in edits {
                drawn_at(workflow, edit, circles);
            }
        }
        // A press leaves no circle that waits; what else is named so belongs
        // to none (`edit::key_of_box`).
        Edit::ChangeKey { exits, .. } => {
            let mut changed = workflow.exits.iter();
            while let Some(exit) = changed.find(|exit| exits.contains(&exit.id)) {
                at(&Target::Circle(exit.from));
            }
        }
        // One with a state of its own is made at that one
        // (`edit::own_state`), which never waits like these.
        Edit::RenameKey { .. }
        | Edit::RenameInstead { .. }
        | Edit::OwnState { .. }
        | Edit::SetHoldMs { .. }
        | Edit::SetEarlierDictations { .. }
        | Edit::SetDefaultPieces { .. }
        | Edit::Replace { .. } => {}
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

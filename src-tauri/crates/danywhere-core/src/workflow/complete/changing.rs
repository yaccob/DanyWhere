//! A change of a complete workflow ([`super::complete`]). A circle that waits
//! for a release belongs to the exits that lead into it, and to nobody else.
//!
//! A person's change is made to the workflow as it stands ([`InPlace`]): the
//! changed box alone gets a circle that waits for the keys it leaves down, and
//! one nobody leads into any more goes with it. So do the boxes that only the
//! changed one leads to, where it leaves other keys down than before. Every
//! other box stays word for word, also where one of them then waits for a key
//! that is up on some way there: that keeps nobody waiting (`over` in the rules).
//! Where rest is reached no more, the change is turned down (`edit::taken_away`).
//!
//! What the lists of keys bring into a workflow is made to the older form of
//! it, without those circles, and completed anew ([`Older`]). There a circle
//! that waits keeps its number and the ids of its exits, by the keys it waits
//! for, and where those changed by the exits that lead to it.
//!
//! A circle that waits is one until a person draws at it: gives a release there
//! steps, takes it away, adds an exit, names the circle. From then on it is a
//! circle like any other ([`drawn_at`]), and with it those that lead to it.
//! Leading another exit there is no such change: it leads to rest, by the
//! releases of the keys that are down on its own way ([`to_rest`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::Value;

use super::{anew, as_it_runs, made, switched_on, with_its_own, Its, COMPLETE};
use crate::workflow::down::{named, names, Down};
use crate::workflow::edit::taken_away::moves_alike;
use crate::workflow::edit::{keep_origins_of_its_exits, reached, Edit, Target};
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

/// A workflow without the circles that wait, as an older file has it: what the
/// lists of keys change in it, which draw at none of them, is made to that.
pub(in crate::workflow) struct Older {
    pub workflow: Workflow,
    was: Workflow,
    waits: Vec<Waits>,
    /// The circles that wait for one of several keys ([`for_one_of_several`]).
    several: BTreeSet<u32>,
}

impl Older {
    /// `None` while nothing is completed.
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

    /// `changed`, made of [`Self::workflow`], complete. Where nothing moves
    /// otherwise, only what a box does, every circle that waits stays as it is.
    pub fn completed(&self, changed: &Workflow) -> Workflow {
        if moves_alike(&self.workflow, changed) {
            let mut workflow = changed.clone();
            workflow.extra = [&self.was.extra, &changed.extra]
                .into_iter()
                .flat_map(|extra| extra.clone())
                .collect();
            for exit in &self.was.exits {
                match workflow.exits.iter_mut().find(|one| one.id == exit.id) {
                    Some(one) => (one.from, one.to) = (exit.from, exit.to),
                    None => workflow.exits.push(exit.clone()),
                }
            }
            let place = |id: &String| self.was.exits.iter().position(|exit| exit.id == *id);
            workflow.exits.sort_by_key(|exit| place(&exit.id));
            keep_origins_of_its_exits(&mut workflow);
            return workflow;
        }
        let mut workflow = anew(changed);
        self.keep_numbers(changed, &mut workflow);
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

/// A person's change of a complete workflow, made to it as it stands
/// (`edit::apply`): a circle that waits belongs to the boxes that lead into it.
/// The changed box gets one of its own, or shares one that waits for the same
/// keys, and one nobody leads into any more goes with it; and so do the boxes it
/// alone leads to, where other keys are down there now. No other box is led
/// elsewhere, and none of theirs comes or goes.
pub(in crate::workflow) struct InPlace {
    /// The workflow the change is made to: complete.
    pub workflow: Workflow,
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
        let workflow = as_it_runs(workflow);
        let mut drawn = BTreeSet::new();
        drawn_at(&workflow, edit, &mut drawn);
        let waits = those_that_wait(&workflow, drawn);
        let several = for_one_of_several(&workflow);
        let others: Vec<u32> = waits
            .iter()
            .copied()
            .filter(|one| !several.contains(one))
            .collect();
        let mut named = BTreeSet::new();
        names_exits(edit, &mut named);
        Some(Self {
            edit: to_rest(edit, &others),
            older: without(&workflow, &waits),
            workflow,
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
        let old = |exit: &Exit| was.exits.iter().find(|old| old.id == exit.id);
        let exits = changed.exits.iter();
        let own = exits.filter(|exit| old(exit).is_none() || self.named.contains(&exit.id));
        let own: BTreeSet<String> = own.map(|exit| exit.id.clone()).collect();
        let all = reached(changed, &BTreeSet::new());
        let behind = &all - &reached(changed, &own);
        let mut its = own.clone();
        for exit in &mut changed.exits {
            let of_its = behind.contains(&exit.from) && !self.waits.contains(&exit.from);
            if !of_its && !own.contains(&exit.id) {
                continue;
            }
            let another =
                old(exit).is_none_or(|old| left_down(&before, old) != left_down(&now, exit));
            if another {
                its.insert(exit.id.clone());
                if self.waits.contains(&exit.to) {
                    exit.to = REST;
                }
            }
        }
        let still = changed.circle_numbers();
        let marked = self.waits.iter().filter(|circle| still.contains(circle));
        let marked: Vec<Value> = marked.map(|circle| Value::from(*circle)).collect();
        changed.extra.insert(COMPLETE.to_string(), marked.into());
        let its = Its {
            exits: its,
            taken,
            before,
        };
        let Some(complete) = with_its_own(changed, &its) else {
            return made(was).is_empty();
        };
        *changed = complete;
        true
    }

    /// Leaves out of the mark of `changed`, made of `was`, the circles that went.
    /// One drawn at with a change that changes nothing still waits.
    pub fn mark(&self, was: &Workflow, changed: &mut Workflow) {
        let still = changed.circle_numbers();
        let marked: BTreeSet<u32> = made(changed).into_iter().collect();
        let marked = marked.into_iter().filter(|circle| still.contains(circle));
        let marked: Vec<Value> = marked.map(Value::from).collect();
        let had = was.extra.get(COMPLETE).cloned();
        changed
            .extra
            .insert(COMPLETE.to_string(), had.unwrap_or_default());
        if changed != was {
            changed.extra.insert(COMPLETE.to_string(), marked.into());
        }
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
        Edit::ChangeKey { exits, .. } => named.extend(exits.iter().cloned()),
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

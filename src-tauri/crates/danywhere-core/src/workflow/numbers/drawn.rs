//! The number each state of the picture is called by ([`WorkflowDiagram`]).
//!
//! A state has its circle's own. A circle drawn more than once, by the keys
//! down in it, has its number at the state with the fewest down, where the
//! key that led there is up again and its name stands; the others get the
//! numbers no circle has, after the highest.
//!
//! That rule alone would move numbers a person has just read: with another
//! key into a circle, and a release of its own there, that circle is drawn a
//! second time, for that key. So a change notes in the workflow ([`DRAWN`]) the numbers
//! the rule would move ([`keep_seen`]), for every state that is still there,
//! and a new circle takes none of those that are shown ([`beside_circles`]).
//! The note is part of the workflow, so an undo, a state brought back and the
//! next start show the same numbers.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::workflow::diagram::{diagram, WorkflowDiagram, WorkflowState};
use crate::workflow::keys_at::StatePhase;
use crate::workflow::model::{Workflow, REST};

/// The field that names the numbers of states the rule would call otherwise.
pub const DRAWN: &str = "drawn_numbers";

/// The number of one state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Noted {
    circle: u32,
    /// The keys down in it, sorted.
    keys: Vec<String>,
    /// What is recorded in it, only where that tells it from another one of
    /// its circle with the same keys down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    phase: Option<StatePhase>,
    number: u32,
}

impl Noted {
    /// `number` for `state`, one of `states`.
    fn of(state: &WorkflowState, states: &[WorkflowState], number: u32) -> Self {
        let mut others = states.iter().filter(|other| other.phase != state.phase);
        let alike = others.any(|other| shows_alike(other, state));
        Self {
            circle: state.circle,
            keys: keys_of(state),
            phase: alike.then_some(state.phase),
            number,
        }
    }

    fn is_for(&self, state: &WorkflowState) -> bool {
        let phase = self.phase.is_none_or(|phase| phase == state.phase);
        phase && state.circle == self.circle && keys_of(state) == self.keys
    }
}

/// Whether the two are one circle with the same keys down.
fn shows_alike(a: &WorkflowState, b: &WorkflowState) -> bool {
    a.circle == b.circle && keys_of(a) == keys_of(b)
}

fn keys_of(state: &WorkflowState) -> Vec<String> {
    let one_of = state.one_of.iter().flatten().map(|combo| &combo.keys);
    let mut keys: Vec<String> = state.held.iter().chain(one_of).cloned().collect();
    keys.sort();
    keys
}

fn number_of(state: &WorkflowState) -> u32 {
    state.number.unwrap_or(state.circle)
}

/// The numbers `workflow` notes; none where this version can't read them.
fn noted(workflow: &Workflow) -> Vec<Noted> {
    let note = workflow.extra.get(DRAWN).cloned();
    note.and_then(|note| serde_json::from_value(note).ok())
        .unwrap_or_default()
}

/// Leaves of what `workflow`, a file's, notes only the numbers of the states
/// its picture has.
pub(in crate::workflow) fn keep_known(workflow: &mut Workflow) {
    let mut known = noted(workflow);
    workflow.extra.remove(DRAWN);
    if known.is_empty() {
        return;
    }
    let states = diagram(workflow).states;
    known.retain(|note| states.iter().any(|state| note.is_for(state)));
    if let Ok(known) = serde_json::to_value(known) {
        workflow.extra.insert(DRAWN.to_string(), known);
    }
}

/// Calls each of `states`, those of the picture of `workflow` with rest first,
/// by its number, each of which is there once.
pub(in crate::workflow) fn give(workflow: &Workflow, states: &mut [WorkflowState]) {
    let circles: BTreeSet<u32> = workflow.circle_numbers().into_iter().collect();
    let mut taken = BTreeSet::from([REST]);
    let mut numbers: Vec<Option<u32>> = vec![None; states.len()];
    if let Some(rest) = numbers.first_mut() {
        *rest = Some(REST);
    }
    for note in noted(workflow) {
        // One a circle has got since is that circle's.
        if note.number != note.circle && circles.contains(&note.number) {
            continue;
        }
        let at = (0..states.len()).find(|&at| numbers[at].is_none() && note.is_for(&states[at]));
        if let Some(at) = at.filter(|_| taken.insert(note.number)) {
            numbers[at] = Some(note.number);
        }
    }
    let mut order: Vec<usize> = (0..states.len()).collect();
    order.sort_by_cached_key(|&at| {
        let state = &states[at];
        (state.circle, state.held.len(), keys_of(state))
    });
    for &at in &order {
        if numbers[at].is_none() && taken.insert(states[at].circle) {
            numbers[at] = Some(states[at].circle);
        }
    }
    let mut free = workflow.free_circles();
    for at in order {
        let circle = states[at].circle;
        let number = numbers[at]
            .or_else(|| free.by_ref().find(|number| taken.insert(*number)))
            .unwrap_or(circle);
        states[at].number = (number != circle).then_some(number);
    }
}

/// The numbers the picture of `workflow` shows beside those of its circles.
pub(in crate::workflow) fn beside_circles(workflow: &Workflow) -> Vec<u32> {
    let states = diagram(workflow).states;
    states.iter().filter_map(|state| state.number).collect()
}

/// A state with the exits that lead out of it.
type WithWays = (WorkflowState, BTreeSet<Option<String>>);

/// Whether a state is, in some way, one of before.
type Alike = dyn Fn(&WithWays, &WithWays) -> bool;

fn with_ways(picture: WorkflowDiagram) -> Vec<WithWays> {
    let states = picture
        .states
        .into_iter()
        .map(|state| (state, BTreeSet::new()));
    let mut states: Vec<WithWays> = states.collect();
    for way in picture.transitions {
        if let Some((_, ways)) = states.get_mut(way.from as usize) {
            ways.insert(way.exit);
        }
    }
    states
}

/// Notes in `now`, made of `was` by a change, the numbers its states had, if
/// any would be called otherwise. A state is the one of before by its circle
/// and the keys down in it, of two that show the same by what is recorded and
/// by the exits out of it too, and where the keys are others now by its circle
/// and those exits.
pub(in crate::workflow) fn keep_seen(was: &Workflow, now: &mut Workflow) {
    now.extra.remove(DRAWN);
    let mut before = with_ways(diagram(was));
    let after = with_ways(diagram(now));
    let mut kept: Vec<Option<u32>> = vec![None; after.len()];
    let ways: [&Alike; 6] = [
        &|a, b| shows_alike(&a.0, &b.0) && a.0.phase == b.0.phase && a.1 == b.1,
        &|a, b| shows_alike(&a.0, &b.0) && a.0.phase == b.0.phase,
        &|a, b| keys_of(&a.0) == keys_of(&b.0) && a.1 == b.1,
        &|a, b| keys_of(&a.0) == keys_of(&b.0),
        &|a, b| a.1 == b.1,
        &|_, _| true,
    ];
    for way in ways {
        for (state, kept) in after.iter().zip(&mut kept) {
            if kept.is_some() {
                continue;
            }
            let same = |old: &WithWays| old.0.circle == state.0.circle && way(old, state);
            if let Some(at) = before.iter().position(same) {
                *kept = Some(number_of(&before.remove(at).0));
            }
        }
    }
    let states = after.iter().map(|(state, _)| state).zip(kept);
    let states: Vec<_> = states
        .filter_map(|(state, kept)| Some((state, kept?)))
        .collect();
    if states.iter().all(|(state, kept)| number_of(state) == *kept) {
        return;
    }
    let mut all: Vec<WorkflowState> = after.iter().map(|(state, _)| state.clone()).collect();
    let noted = |(state, number): (&WorkflowState, u32)| Noted::of(state, &all, number);
    note_in(now, states.into_iter().map(noted).collect());
    // The states that are new too, by the numbers they get beside those: the
    // same picture has the same note, whether it is there anew or again.
    give(now, &mut all);
    let states = all;
    let twice = |circle: u32| {
        let mut there = states.iter().filter(|state| state.circle == circle);
        there.nth(1).is_some()
    };
    let shown = states.iter().map(|state| (state, number_of(state)));
    let shown = shown.filter(|(state, number)| *number != state.circle || twice(state.circle));
    let note = shown
        .map(|(state, number)| Noted::of(state, &states, number))
        .collect();
    note_in(now, note);
}

fn note_in(workflow: &mut Workflow, note: Vec<Noted>) {
    if let Ok(note) = serde_json::to_value(note) {
        workflow.extra.insert(DRAWN.to_string(), note);
    }
}

/// The numbers of a picture, for tests that hold two against each other.
#[cfg(test)]
pub(crate) mod testing {
    use std::collections::BTreeMap;

    use super::*;

    /// The numbers of the states of the picture of `workflow` by their circle
    /// and the main keys down in it, which two states may show alike.
    pub(crate) fn called(workflow: &Workflow) -> BTreeMap<(u32, Vec<String>), BTreeSet<u32>> {
        let mut called: BTreeMap<_, BTreeSet<u32>> = BTreeMap::new();
        let mut numbers = BTreeSet::new();
        for state in diagram(workflow).states {
            let number = number_of(&state);
            assert!(numbers.insert(number), "{number} is there twice");
            let mut keys = state.main_keys;
            keys.sort();
            called
                .entry((state.circle, keys))
                .or_default()
                .insert(number);
        }
        called
    }

    /// The number of each state in the picture of the stored `workflow`, by its
    /// circle and how many keys are down in it. Where the lists make the
    /// workflow, without those that wait for a release: with a key by a name
    /// nobody could read they waited for other keys.
    pub(crate) fn numbers_of_the_picture(
        workflow: &serde_json::Value,
    ) -> BTreeSet<(u32, usize, u32)> {
        let workflow = Workflow::from_json(workflow).unwrap();
        let waits = match workflow.extra["from_lists"]["lossless"] == serde_json::json!(true) {
            true => crate::workflow::complete::changing::waits(&workflow),
            false => Vec::new(),
        };
        let states = diagram(&workflow).states.into_iter();
        let states = states.filter(|state| !waits.contains(&state.circle));
        let called = states.map(|state| (state.circle, state.held.len(), number_of(&state)));
        called.collect()
    }

    /// The states `now` calls otherwise than `was` did.
    pub(crate) fn moved(was: &Workflow, now: &Workflow) -> Vec<String> {
        let (was, now) = (called(was), called(now));
        let states = was.iter().filter_map(|(state, was)| {
            let is = now.get(state)?;
            let same = is.is_subset(was) || was.is_subset(is);
            (!same).then(|| format!("{state:?}: {was:?} is {is:?}"))
        });
        states.collect()
    }
}

//! Which boxes wait for the key a press holds down, but are on another key: the
//! one answer for what a box that doesn't run says of them and for the button
//! that gives them its key (user, 2026-12-29: no key is changed beside the one
//! the person changed, until they press it). It goes by the workflow as it is
//! drawn, whatever was changed last.

use std::collections::{BTreeSet, HashSet};

use serde::Serialize;
use specta::Type;

use super::super::model::{On, Workflow, REST};
use super::{Boxes, Known, Lacks, NotRunning, Runnable};

/// The boxes that belong together with one that doesn't run, but are on another
/// key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct OtherKey {
    /// Those no other press needs on the key they are on, by their exits' ids:
    /// further on from a press, and for a release or a hold time the press before
    /// it with what else is on that one's key.
    pub boxes: Vec<String>,
    /// The key that makes them go together, the one of the box that doesn't run;
    /// none where they are on several, so that nothing says which are meant.
    pub keys: Option<String>,
    /// Where there are none: the presses that need them as they are.
    pub needed_by: Vec<String>,
}

impl Runnable {
    /// [`Self::not_running`] of `workflow`, which this was worked out of, each
    /// with the boxes on another key.
    pub fn with_other_keys(&self, workflow: &Workflow) -> Vec<NotRunning> {
        let mut found = self.not_running.clone();
        if found.is_empty() {
            return found;
        }
        let none = HashSet::new();
        let boxes = Boxes::of(workflow, &none);
        let is_press = |at: &usize| boxes.exits[*at].on == On::Press && boxes.key_of[*at].is_some();
        let keys: BTreeSet<usize> = boxes.key_of.iter().flatten().copied().collect();
        let mut waits = Vec::new();
        for press in boxes.out.values().flatten().copied().filter(is_press) {
            let behind = keys.iter().flat_map(|key| boxes.behind(self, press, *key));
            waits.extend(behind.map(|at| (press, at)));
        }
        for one in &mut found {
            let at = self.exits[&one.id];
            if boxes.exits[at].on == On::Press || one.lacks == [Lacks::NeverHappens] {
                one.other_key = boxes.other_key(&waits, at);
            }
        }
        found
    }
}

impl Boxes<'_> {
    /// The boxes that wait for `key` to go up, or for its hold time, while the
    /// key of `press` is down; none where `key` may have been down before it.
    /// Not where that one's own release is drawn, nor beyond a press of `key`,
    /// or of another key without its release: what waits there is for that one.
    fn behind(&self, runnable: &Runnable, press: usize, key: usize) -> BTreeSet<usize> {
        let mut found = BTreeSet::new();
        let down_before = |known: &Known| {
            let mut exits = known.exits.iter();
            let mut down = known.down.iter();
            exits.any(|(at, _)| *at == press) && down.any(|(down, _)| *down == key)
        };
        let from = runnable.states.get(&self.exits[press].from);
        if from.is_some_and(|state| state.arrivals.iter().any(down_before)) {
            return found;
        }
        let own = self.key_of[press];
        let goes_up = |of: Option<usize>, state| of.is_some_and(|of| self.has_release(state, of));
        let mut known = HashSet::from([REST]);
        let mut open = vec![self.exits[press].to];
        while let Some(state) = open.pop() {
            if !known.insert(state) {
                continue;
            }
            let for_it = own == Some(key) || !goes_up(own, state);
            for &at in &self.out[&state] {
                let (exit, of) = (&self.exits[at], self.key_of[at]);
                let is_other = of != Some(key) && of != own;
                if of == Some(key) && exit.on != On::Press && for_it {
                    found.insert(at);
                }
                let stays_down = match exit.on {
                    On::Press => of.is_none() || is_other && goes_up(of, exit.to),
                    On::Release => is_other,
                    _ => true,
                };
                open.extend(stays_down.then_some(exit.to));
            }
        }
        found
    }

    /// The boxes that belong together with the exit `at`, but are on another
    /// key; `waits`: each press with a box that waits for its key or another
    /// ([`Self::behind`]).
    fn other_key(&self, waits: &[(usize, usize)], at: usize) -> Option<OtherKey> {
        let same = |a: usize, b: usize| self.key_of[a] == self.key_of[b];
        let presses_for = |one| {
            waits
                .iter()
                .filter(move |(_, at)| *at == one)
                .map(|on| on.0)
        };
        let mut needed_by: BTreeSet<usize> = match self.exits[at].on {
            On::Press => BTreeSet::from([at]),
            _ => presses_for(at).filter(|by| !same(*by, at)).collect(),
        };
        let mut boxes = BTreeSet::new();
        if needed_by.len() == 1 {
            let press = needed_by.pop_first()?;
            let behind = waits.iter().filter(|(by, _)| *by == press).map(|on| on.1);
            for one in behind.chain([press]).filter(|one| !same(*one, at)) {
                let needing = presses_for(one).filter(|by| *by != press && same(*by, one));
                let needing: Vec<usize> = needing.collect();
                boxes.extend(needing.is_empty().then_some(one));
                needed_by.extend(needing);
            }
        }
        if !boxes.is_empty() {
            needed_by.clear();
        }
        let on: BTreeSet<_> = boxes.iter().map(|one| self.key_of[*one]).collect();
        let id = |one: usize| self.exits[one].id.clone();
        let other = OtherKey {
            boxes: boxes.into_iter().map(id).collect(),
            keys: self.exits[at].keys.clone().filter(|_| on.len() == 1),
            needed_by: needed_by.into_iter().map(id).collect(),
        };
        (!other.boxes.is_empty() || !other.needed_by.is_empty()).then_some(other)
    }
}

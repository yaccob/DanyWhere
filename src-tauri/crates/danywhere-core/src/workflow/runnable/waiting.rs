//! Which boxes wait for another key than the one that is down where they stand:
//! what the form of a box says of them, and what its button changes (user,
//! 2026-12-29: no key is changed beside the one the person changed, until they
//! press it). It goes by the workflow as it is drawn, whatever was changed last.

use std::collections::BTreeSet;

use serde::Serialize;
use specta::Type;

use super::super::down::named;
use super::super::keys::same_key;
use super::super::model::On;
use super::{Arrivals, Boxes};
use crate::key_sides::identical_press;

/// A box that leaves its key down where another key is waited for, or one that
/// waits there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct OtherKey {
    /// The box, by its exit's id.
    pub id: String,
    /// The boxes next to it on the other key: those that wait behind it or
    /// another box of the same press, or, where it waits itself, those before it.
    pub next: Vec<String>,
    pub before: bool,
    /// The keys they are on, each once.
    pub keys: Vec<String>,
    /// Every box on that key, where it is one: with this box's key they all go
    /// together again (`Edit::RenameKey`). None where that one is on a box
    /// already that belongs to neither, or a state would have it twice.
    pub all: Vec<String>,
}

impl Boxes<'_> {
    pub(super) fn other_keys(&self, arrivals: &Arrivals) -> Vec<OtherKey> {
        let name = |at: usize| named(self.exits[at]).unwrap_or_default();
        let on = |at: usize| &self.exits[at].on;
        let happens = |at: usize, down: Option<usize>| {
            let mut ways = arrivals.all.iter().zip(&arrivals.ways);
            ways.any(|(from, ways)| {
                let is_down = down.is_none_or(|key| from.held.contains_key(&key));
                is_down && ways.exits.iter().any(|(exit, _)| *exit == at)
            })
        };
        // `one` leaves its key down where `other` waits for what becomes of one.
        let leads_on = |one: usize, other: usize| {
            matches!(on(one), On::Press | On::Time)
                && matches!(on(other), On::Release | On::Time)
                && self.out[&self.exits[one].to].contains(&other)
        };
        // No box is for the release of it there, but `other` waits for a key that
        // isn't down.
        let goes_with = |one: usize, other: usize| {
            leads_on(one, other)
                && self.key_of[one].is_some_and(|own| !self.has_release(self.exits[one].to, own))
                && self.key_of[one] != self.key_of[other]
                && happens(one, None)
                && !self.key_of[other].is_some_and(|key| happens(one, Some(key)))
        };
        // One with several keys says itself which of them isn't there.
        let one_key = |at: &usize| !self.exits[*at].has_several_keys();
        let all = || (0..self.exits.len()).filter(one_key);
        // The boxes one press of the key at `at` goes through: down, held, up.
        let of_press = |at: usize| -> BTreeSet<usize> {
            let same = |one, other| self.key_of[one] == self.key_of[other] && leads_on(one, other);
            let mut found = BTreeSet::from([at]);
            loop {
                let beside =
                    |one: &usize| found.iter().any(|of| same(*of, *one) || same(*one, *of));
                let more: Vec<usize> = all()
                    .filter(|one| !found.contains(one) && beside(one))
                    .collect();
                if more.is_empty() {
                    return found;
                }
                found.extend(more);
            }
        };
        let next = |at: usize| -> (bool, Vec<usize>) {
            let of_press = of_press(at);
            let waits = |one: &usize| of_press.iter().any(|of| goes_with(*of, *one));
            let behind: Vec<usize> = all().filter(waits).collect();
            match behind.is_empty() && !happens(at, None) {
                true => (true, all().filter(|one| goes_with(*one, at)).collect()),
                false => (false, behind),
            }
        };
        let keys = |at: usize| -> BTreeSet<&str> { next(at).1.into_iter().map(name).collect() };
        let ids = |of: Vec<usize>| of.iter().map(|at| self.exits[*at].id.clone()).collect();
        let told = all().map(|at| (at, keys(at)));
        let told = told.filter(|(_, old)| !old.is_empty()).map(|(at, old)| {
            // Boxes drawn as one get a key together, and are told the same; so
            // are those of one press.
            let mut on_own = all().filter(|one| same_key(name(*one), name(at)));
            let is_old = |one: &usize| old.iter().any(|old| identical_press(name(*one), old));
            let event = |at: usize| (self.exits[at].from, on(at));
            let is_twice = |own| all().any(|one| is_old(&one) && event(one) == event(own));
            let is_one = old.len() == 1 && on_own.all(|one| keys(one) == old && !is_twice(one));
            let (before, next) = next(at);
            OtherKey {
                id: self.exits[at].id.clone(),
                next: ids(next),
                before,
                all: ids(all().filter(|one| is_one && is_old(one)).collect()),
                keys: old.into_iter().map(str::to_string).collect(),
            }
        });
        told.collect()
    }
}

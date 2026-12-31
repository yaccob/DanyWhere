//! Which keys are down in a circle whichever way leads into it, of those whose
//! release it has an exit for: any other may have gone up. The one answer for
//! completing ([`super::complete`]) and for the walk ([`super::walk`]).
//!
//! An exit that can't happen leads nowhere, such as the press of a key that is
//! down already. "Any other key" ([`OTHER_KEY`]) has no release a workflow
//! could name, so it doesn't count.

use std::collections::{BTreeMap, HashMap, VecDeque};

use super::keys::{normalized, Keys};
use super::model::{Action, On, Trigger, Workflow, OTHER_KEY, REST};

/// The combination a key that is down was pressed as.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Pressed {
    pub normalized: String,
    pub name: String,
}

/// The keys down, each by its place in [`Down::keys`]: a combination is its
/// main key, so of two on one key only one is down.
pub(super) type Held = BTreeMap<usize, Pressed>;

/// The combinations of `held` in their order.
pub(super) fn names(held: &Held) -> Vec<&Pressed> {
    let mut names: Vec<&Pressed> = held.values().collect();
    names.sort();
    names
}

/// The keys down in both, one pressed as another combination on the other
/// way by the first of their names.
fn in_both(a: &Held, b: &Held) -> Held {
    a.iter()
        .filter_map(|(key, pressed)| Some((*key, pressed.min(b.get(key)?).clone())))
        .collect()
}

/// The keys that are down in each circle whichever way leads into it.
pub(super) struct Down {
    /// The keys the exits press, each once.
    pub keys: Vec<Keys>,
    pub in_circle: HashMap<u32, Held>,
}

impl Down {
    pub fn of(workflow: &Workflow) -> Self {
        let mut keys: Vec<Keys> = Vec::new();
        for exit in workflow.triggers().filter(|exit| exit.on == On::Press) {
            let read = named(exit).and_then(Keys::of);
            let new = read.filter(|read| !keys.iter().any(|known| known.same_key(read)));
            keys.extend(new);
        }
        let mut down = Self {
            keys,
            in_circle: HashMap::from([(REST, Held::new())]),
        };
        let mut open = VecDeque::from([REST]);
        // Every circle again whenever one of its keys turns out not to be
        // sure: each has only finitely many to lose.
        while let Some(circle) = open.pop_front() {
            for exit in workflow.triggers_from(circle) {
                let Some(mut after) = down.after(exit) else {
                    continue;
                };
                let released: Vec<usize> = workflow
                    .triggers_from(exit.to)
                    .filter(|exit| exit.on == On::Release)
                    .filter_map(|exit| down.key(named(exit)?))
                    .collect();
                after.retain(|key, _| released.contains(key) && exit.to != REST);
                let sure = match down.in_circle.get(&exit.to) {
                    Some(known) => in_both(known, &after),
                    None => after,
                };
                if down.in_circle.get(&exit.to) != Some(&sure) {
                    down.in_circle.insert(exit.to, sure);
                    open.push_back(exit.to);
                }
            }
        }
        down
    }

    /// The place of the key `name` in [`Self::keys`].
    pub fn key(&self, name: &str) -> Option<usize> {
        let read = Keys::of(name)?;
        self.keys.iter().position(|known| known.same_key(&read))
    }

    /// The keys surely down once `exit` was taken; `None` where nothing leads
    /// to its circle or it can't happen there.
    pub fn after(&self, exit: Trigger) -> Option<Held> {
        self.moved(self.in_circle.get(&exit.from)?, exit)
    }

    /// The keys down once `exit` was taken where `held` are; `None` where one
    /// of them would be pressed.
    pub fn moved(&self, held: &Held, exit: Trigger) -> Option<Held> {
        let mut held = held.clone();
        let name = named(exit).unwrap_or_default();
        if let Some(key) = self.key(name) {
            let pressed = Pressed {
                normalized: normalized(name),
                name: name.to_string(),
            };
            match exit.on {
                On::Press if held.contains_key(&key) => return None,
                On::Press => {
                    held.insert(key, pressed);
                }
                On::Time => {
                    held.entry(key).or_insert(pressed);
                }
                On::Release => {
                    held.remove(&key);
                }
                _ => {}
            }
        }
        // Handed on to the app in front, a key is no longer the workflow's.
        for step in &exit.steps {
            if step.action == Action::PassKey {
                if let Some(key) = step.key.as_deref().and_then(|name| self.key(name)) {
                    held.remove(&key);
                }
            }
        }
        Some(held)
    }
}

/// The combination `exit` waits for; `None` for any other key, a command and
/// an event this version doesn't know.
pub(super) fn named(exit: Trigger<'_>) -> Option<&str> {
    let name = exit.keys?.trim();
    let of_a_key = matches!(exit.on, On::Press | On::Release | On::Time);
    (of_a_key && name != OTHER_KEY).then_some(name)
}

/// Whether `exit` waits for the very combination `pressed`. Of several releases
/// of one main key in a state that one counts as the key goes up, and only where
/// none is drawn for it the first one.
pub(super) fn is_as_pressed(exit: Trigger, pressed: &str) -> bool {
    named(exit).is_some_and(|name| crate::key_sides::same_press(name, pressed))
}

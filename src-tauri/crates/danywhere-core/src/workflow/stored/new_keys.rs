//! Which combination each entry of a layer's lists has in a workflow changed
//! from what they made.

use std::collections::HashMap;

use super::super::from_lists::{Made, Origin};
use super::super::model::{Exit, On, Workflow};
use crate::end_keys::EndChoice;
use crate::key_sides::identical_press;
use crate::start_keys::{hold_binding_id, start_binding_id};

/// An entry's combination in the lists, and in the changed workflow.
struct NewKey<'a> {
    origin: &'a Origin,
    old: &'a str,
    new: &'a str,
}

/// The combinations of a changed workflow, by the entry its exits stand for.
/// Their ids don't tell: the lists number them in the order of the
/// combinations, so an entry with another one has another number.
pub(super) struct NewKeys<'a>(Vec<NewKey<'a>>);

impl<'a> NewKeys<'a> {
    /// `workflow`, whose exits stand for `origins`, beside the lists' `made`.
    pub(super) fn of(
        workflow: &'a Workflow,
        origins: &HashMap<String, Origin>,
        made: &'a Made,
    ) -> Self {
        let mut found: Vec<NewKey> = Vec::new();
        for exit in made.workflow.exits.iter() {
            let (Some(old), Some(origin)) = (pressed(exit), made.origins.get(&exit.id)) else {
                continue;
            };
            if found.iter().any(|key| key.origin == origin) {
                continue;
            }
            let mut now = workflow.exits.iter();
            let now = now
                .find_map(|exit| pressed(exit).filter(|_| origins.get(&exit.id) == Some(origin)));
            if let Some(new) = now {
                found.push(NewKey { origin, old, new });
            }
        }
        Self(found)
    }

    /// Whether no entry has another combination.
    pub(super) fn is_empty(&self) -> bool {
        self.0.iter().all(|key| identical_press(key.old, key.new))
    }

    /// The other combination of entry `id` of `list`, which has `shortcut`
    /// there; one no exit stands for goes along with what it shares it with.
    pub(super) fn of_entry(&self, list: &str, id: &str, shortcut: &str) -> Option<&'a str> {
        let own = self.0.iter().find(|key| stands_for(key.origin, list, id));
        let shared = || self.0.iter().find(|key| identical_press(key.old, shortcut));
        own.or_else(shared)
            .map(|key| key.new)
            .filter(|new| !identical_press(new, shortcut))
    }
}

/// The combination that carries out `exit`; `None` for a command from
/// outside and for an exit without one.
fn pressed(exit: &Exit) -> Option<&str> {
    exit.keys.as_deref().filter(|_| exit.on != On::Command)
}

/// Whether `origin` is entry `id` of `list`.
fn stands_for(origin: &Origin, list: &str, id: &str) -> bool {
    match (list, origin) {
        ("start_keys", Origin::Starts { binding_id }) => *binding_id == start_binding_id(id),
        ("hold_keys", Origin::Starts { binding_id }) => *binding_id == hold_binding_id(id),
        ("hold_keys", Origin::Ends(EndChoice::Held(held))) => held == id,
        ("end_keys", Origin::Ends(EndChoice::Key(end))) => end == id,
        ("instruction_keys", Origin::Instructs { id: instructs }) => instructs == id,
        ("instruction_keys", Origin::Ends(EndChoice::Instruction(held))) => held == id,
        _ => false,
    }
}

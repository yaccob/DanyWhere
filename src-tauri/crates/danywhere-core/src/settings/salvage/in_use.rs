//! The two copies of what is in use. The flat fields of the settings hold
//! the latest values of what is in use (the profile in use, or the
//! defaults), so each of its values stands in the store twice. After a
//! salvage, `profile_layers::route_flat` sends every flat value that differs
//! from what is in use where it came from: a copy that the salvage replaced
//! would reach the person's defaults and every profile that follows them.
//!
//! So each copy that can't be read takes the other one: a value of the
//! profile in use the flat one, which stays its own; a flat value the one in
//! use. Only where neither can be read does the value follow the defaults
//! again (the profile's) or take the factory's (the defaults'), and the flat
//! copy takes the same. A list told apart by ids (`LIST_FIELDS`) does this
//! entry by entry, so that a readable change on its way stays where it is.
//! Afterwards both copies agree on everything the salvage touched, and
//! `route_flat` routes only what the person stored.

use serde_json::{Map, Value};

use crate::profile_layers::{EntryKey, LIST_FIELDS};

/// One copy of a value: as stored, and as the salvage kept it (`None`: it
/// fell back as a whole).
#[derive(Clone, Copy)]
pub(super) struct Copy<'a> {
    pub stored: Option<&'a Value>,
    pub kept: Option<&'a Value>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    /// Not stored.
    Absent,
    /// Read as stored.
    Intact,
    /// Read without what couldn't be.
    Partial,
    /// Not read at all.
    Gone,
}

fn state(stored: Option<&Value>, kept: Option<&Value>) -> State {
    match (stored, kept) {
        (None, _) => State::Absent,
        (Some(_), None) => State::Gone,
        (Some(stored), Some(kept)) if stored == kept => State::Intact,
        _ => State::Partial,
    }
}

impl Copy<'_> {
    fn state(&self) -> State {
        state(self.stored, self.kept)
    }

    fn kept(&self) -> Value {
        self.kept.cloned().unwrap_or(Value::Null)
    }
}

/// What becomes of the two copies of one value.
#[derive(Default)]
pub(super) struct Outcome {
    /// The value in use takes this one.
    pub in_use: Option<Value>,
    /// The flat copy takes this one.
    pub flat: Option<Value>,
    /// Neither copy could be read: the value in use keeps what the salvage
    /// gave it (what it follows) and follows the defaults again.
    pub follows_defaults: bool,
    /// The ids of the entries of a list that neither copy could read: they
    /// take what the value in use follows, and follow it again.
    pub entries_follow: Vec<String>,
}

/// Profile value `name`, `in_use` and `flat` its two copies; `follows` what
/// the value in use follows where neither can be read: the person's
/// defaults for a profile, the factory's for the defaults.
pub(super) fn reconcile(name: &str, in_use: Copy, flat: Copy, follows: Option<&Value>) -> Outcome {
    use State::*;
    let (mine, theirs) = (in_use.state(), flat.state());
    if mine == Absent || theirs == Absent {
        // A store without one of them: the migrations fill the value in use
        // from the flat one, and a missing flat value from what is in use.
        return Outcome::default();
    }
    let read = |state| matches!(state, Intact | Partial);
    if let Some(key) = list_key(name) {
        let lists = is_list(key, in_use.stored) && is_list(key, flat.stored);
        if lists && read(mine) && read(theirs) && (mine == Partial || theirs == Partial) {
            let mut entries_follow = Vec::new();
            return Outcome {
                in_use: Some(entries_from(
                    key,
                    in_use,
                    flat,
                    follows,
                    true,
                    &mut entries_follow,
                )),
                flat: Some(entries_from(
                    key,
                    flat,
                    in_use,
                    follows,
                    false,
                    &mut Vec::new(),
                )),
                follows_defaults: false,
                entries_follow,
            };
        }
    }
    match (mine, theirs) {
        (Intact, Intact) => Outcome::default(),
        (Intact, _) => Outcome {
            flat: in_use.kept.cloned(),
            ..Outcome::default()
        },
        (_, Intact) => Outcome {
            in_use: Some(flat.kept()),
            ..Outcome::default()
        },
        (Partial, _) => Outcome {
            flat: Some(in_use.kept()),
            ..Outcome::default()
        },
        (Gone, Partial) => Outcome {
            in_use: Some(flat.kept()),
            ..Outcome::default()
        },
        _ => Outcome {
            in_use: follows.cloned(),
            flat: follows.cloned(),
            follows_defaults: true,
            ..Outcome::default()
        },
    }
}

fn list_key(name: &str) -> Option<EntryKey> {
    LIST_FIELDS
        .iter()
        .find(|list| list.field == name)
        .map(|list| list.key)
}

/// Whether `value` is a list told apart by `key` (an array, or a map).
fn is_list(key: EntryKey, value: Option<&Value>) -> bool {
    match key {
        EntryKey::Property(_) => matches!(value, Some(Value::Array(_))),
        EntryKey::MapKey => matches!(value, Some(Value::Object(_))),
    }
}

/// The entries of a list or a map, in their order, each with its id where
/// it has a readable one.
fn entries(key: EntryKey, value: Option<&Value>) -> Vec<(Option<&str>, &Value)> {
    match (key, value) {
        (EntryKey::Property(name), Some(Value::Array(items))) => items
            .iter()
            .map(|item| (item.get(name).and_then(Value::as_str), item))
            .collect(),
        (EntryKey::MapKey, Some(Value::Object(map))) => map
            .iter()
            .map(|(id, entry)| (Some(id.as_str()), entry))
            .collect(),
        _ => Vec::new(),
    }
}

fn find<'a>(entries: &[(Option<&str>, &'a Value)], id: &str) -> Option<&'a Value> {
    entries
        .iter()
        .find(|(entry_id, _)| *entry_id == Some(id))
        .map(|(_, entry)| *entry)
}

/// `mine` as kept, in its stored order, where each entry that can't be read
/// takes the other copy's (`theirs`) of the same id: one read whole over
/// one read in part, `first` (the copy in use) where both are read in part.
/// An entry neither copy can read takes the one of `follows` (else it
/// goes), and its id goes into `following`.
fn entries_from(
    key: EntryKey,
    mine: Copy,
    theirs: Copy,
    follows: Option<&Value>,
    first: bool,
    following: &mut Vec<String>,
) -> Value {
    let (stored, kept) = (entries(key, mine.stored), entries(key, mine.kept));
    let (their_stored, their_kept) = (entries(key, theirs.stored), entries(key, theirs.kept));
    let followed = entries(key, follows);
    let mut result: Vec<(Option<&str>, Value)> = Vec::new();
    for (id, stored_entry) in &stored {
        let Some(id) = id else {
            // Without an id it can't be matched; kept as the salvage did.
            if kept
                .iter()
                .any(|(kept_id, entry)| kept_id.is_none() && *entry == *stored_entry)
            {
                result.push((None, (*stored_entry).clone()));
            }
            continue;
        };
        let own = find(&kept, id);
        let other = find(&their_kept, id);
        let other_state = state(find(&their_stored, id), other);
        let chosen = match state(Some(stored_entry), own) {
            State::Partial if other_state == State::Intact => other,
            State::Partial if other_state == State::Partial && !first => other,
            State::Gone if other.is_some() => other,
            State::Gone => {
                following.push(id.to_string());
                find(&followed, id)
            }
            _ => own,
        };
        if let Some(entry) = chosen {
            result.push((Some(id), entry.clone()));
        }
    }
    match key {
        EntryKey::Property(_) => Value::Array(result.into_iter().map(|(_, entry)| entry).collect()),
        EntryKey::MapKey => {
            let mut map = Map::new();
            for (id, entry) in result {
                if let Some(id) = id {
                    map.insert(id.to_string(), entry);
                }
            }
            Value::Object(map)
        }
    }
}

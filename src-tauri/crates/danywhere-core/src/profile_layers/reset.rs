//! Values of a profile coupled to the defaults again: several of them (a
//! page's) or all, in one change that is made as a whole or not at all, with
//! the value that kept a refused one from being made ([`ResetRefused`]).

use serde::Serialize;
use specta::Type;

use super::{check_field, commit, index_of, WORKFLOW_FIELD};
use crate::profiles::Profile;
use crate::settings::AppSettings;
use crate::workflow::stored::LISTS;

/// A refused reset, of which nothing was made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ResetRefused {
    /// Why, as the check that refused it says it (`end-key-last`,
    /// `conflict:workflow:<exit>@<layer>`, …).
    pub reason: String,
    /// The value that can't follow the defaults, where one is to blame.
    pub value: Option<ResetValue>,
}

impl From<String> for ResetRefused {
    fn from(reason: String) -> Self {
        Self {
            reason,
            value: None,
        }
    }
}

/// One own value of a profile: a field, or an entry of a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ResetValue {
    pub field: String,
    pub entry: Option<String>,
}

impl ResetValue {
    fn couple(&self, profile: &mut Profile) {
        match &self.entry {
            Some(entry) => {
                if let Some(held) = profile.own_entries.get_mut(&self.field) {
                    held.own.remove(entry);
                    held.off.remove(entry);
                }
            }
            None => couple_field(profile, &self.field),
        }
    }
}

fn couple_field(profile: &mut Profile, field: &str) {
    if field == WORKFLOW_FIELD {
        crate::workflow::stored::couple(profile);
    }
    profile.own.remove(field);
    profile.own_entries.remove(field);
}

/// Couples `fields` of profile `id` to the defaults again (P8: one value,
/// or the values of a page), entries of lists included; its workflow too,
/// where they name it (`workflow::stored::couple`).
pub fn reset_values(settings: &mut AppSettings, id: &str, fields: &[String]) -> Result<(), String> {
    for field in fields {
        check_field(field)?;
    }
    commit(settings, |s| {
        let index = index_of(s, id)?;
        for field in fields {
            couple_field(&mut s.profiles[index], field);
        }
        Ok(())
    })
}

/// Couples every value of profile `id` to the defaults again (P8); its name
/// and applications stay.
pub fn reset_profile(settings: &mut AppSettings, id: &str) -> Result<(), String> {
    commit(settings, |s| {
        let index = index_of(s, id)?;
        let profile = &mut s.profiles[index];
        crate::workflow::stored::couple(profile);
        profile.own.clear();
        profile.own_entries.clear();
        Ok(())
    })
}

/// [`reset_values`] of `fields`, or [`reset_profile`] without them; a
/// refusal names the value it is about.
pub fn reset_or_name(
    settings: &mut AppSettings,
    id: &str,
    fields: Option<&[String]>,
) -> Result<(), ResetRefused> {
    let done = match fields {
        Some(fields) => reset_values(settings, id, fields),
        None => reset_profile(settings, id),
    };
    done.map_err(|reason| ResetRefused {
        value: to_blame(settings, id, fields, &reason),
        reason,
    })
}

/// The own value of profile `id` that can't follow the defaults, where a
/// reset of `fields` (all without them) is refused for `reason`: the first
/// one without which the others could. Where there is none, since more than
/// one stands in the way or there are several reasons, the first one that
/// is refused for `reason` once those before it are coupled, so that the
/// value and the reason always belong together. None where the values aren't
/// what `reason` is about: an own shortcut of another list may only have kept
/// one of the defaults' away till now (`own_keys::as_followed`).
fn to_blame(
    settings: &AppSettings,
    id: &str,
    fields: Option<&[String]>,
    reason: &str,
) -> Option<ResetValue> {
    let profile = settings.profiles.iter().find(|profile| profile.id == id)?;
    let asked = |field: &str| fields.is_none_or(|fields| fields.iter().any(|one| one == field));
    let own = own_values(profile);
    // One made from the lists goes along, which the window doesn't list.
    let unlisted = asked(WORKFLOW_FIELD) && !own.iter().any(|value| value.field == WORKFLOW_FIELD);
    let of_instructions = format!("conflict:{}", crate::instruction_keys::BINDING_PREFIX);
    let about = |field: &str| {
        !reason.starts_with(&of_instructions)
            || !LISTS.contains(&field)
            || ["end_keys", "instruction_keys"].contains(&field)
    };
    let asked_for = own.iter().filter(|value| asked(&value.field));
    let (values, along): (Vec<&ResetValue>, Vec<&ResetValue>) =
        asked_for.partition(|value| about(&value.field));
    let refused = |coupled: &mut dyn Iterator<Item = &&ResetValue>| {
        commit(&mut settings.clone(), |s| {
            let index = index_of(s, id)?;
            let profile = &mut s.profiles[index];
            if unlisted {
                couple_field(profile, WORKFLOW_FIELD);
            }
            along.iter().for_each(|value| value.couple(profile));
            coupled.for_each(|value| value.couple(profile));
            Ok(())
        })
        .err()
    };
    if refused(&mut values.iter()).as_deref() != Some(reason) {
        return None;
    }
    let alone_in_the_way = values
        .iter()
        .find(|kept| refused(&mut values.iter().filter(|value| value != kept)).is_none());
    let first_in_the_way = || {
        let ends = 1..=values.len();
        let mut ends =
            ends.filter(|end| refused(&mut values[..*end].iter()).as_deref() == Some(reason));
        ends.next().map(|end| &values[end - 1])
    };
    alone_in_the_way
        .or_else(first_in_the_way)
        .map(|value| (*value).clone())
}

/// What `profile` holds as its own, as the window lists it: a workflow only
/// where a person changed it, and as the last one, since what else is its
/// own is what they can name.
fn own_values(profile: &Profile) -> Vec<ResetValue> {
    let field = |field: &str| ResetValue {
        field: field.to_string(),
        entry: None,
    };
    let entries = profile.own_entries.iter().flat_map(|(field, held)| {
        held.own.iter().chain(&held.off).map(|entry| ResetValue {
            field: field.clone(),
            entry: Some(entry.clone()),
        })
    });
    let changed = profile.values.workflow.as_ref();
    let workflow = changed
        .filter(|stored| {
            profile.own.contains(WORKFLOW_FIELD) && !crate::workflow::stored::lossless(stored)
        })
        .map(|_| field(WORKFLOW_FIELD));
    profile
        .own
        .iter()
        .filter(|name| *name != WORKFLOW_FIELD)
        .map(|name| field(name))
        .chain(entries)
        .chain(workflow)
        .collect()
}

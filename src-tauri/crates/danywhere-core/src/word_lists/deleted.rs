//! DanyWhere: deleting a named word list and taking that back ("Undo", for
//! the ten seconds the window offers it). Deleting stores at once, so a list
//! stays deleted when DanyWhere quits meanwhile; what "Undo" needs goes to
//! the window as a [`DeletedWordList`] and comes back with it.
//!
//! "Undo" puts back the list and what the deleting changed, never the whole
//! settings from before: another list changed, a second one deleted or
//! another profile switched to meanwhile stays as it is. A profile that uses
//! the list by a choice of its own keeps that choice while the list is gone
//! ([`super::active_list`] counts it as none), so there the list is back in
//! use by itself.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use super::WordList;
use crate::profile_layers::{self, Scope};
use crate::profiles::{self, Profile, ProfileValues};
use crate::settings::AppSettings;

const LISTS: &str = "word_lists";
const ACTIVE: &str = "active_word_list_id";

/// A deleted list, with what "Undo" needs to put it back.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct DeletedWordList {
    /// Where it was deleted: in the defaults or in a profile.
    pub scope: Scope,
    pub list: WordList,
    /// The ids of the lists there before, in their order, with those of
    /// lists deleted before it that may still come back.
    pub order: Vec<String>,
    /// Deleted in a profile: the list was the defaults', which the profile
    /// followed.
    pub followed: bool,
    /// It was the active one there.
    pub active: bool,
    /// Deleted in a profile: which list is active was the profile's own
    /// choice, not the defaults'.
    pub active_own: bool,
    /// Deleted in the defaults: the profiles that had switched it off.
    pub off_in: Vec<String>,
}

/// The values of `scope`.
fn values_of(settings: &AppSettings, scope: &Scope) -> Result<ProfileValues, String> {
    match scope {
        Scope::Defaults => Ok(profiles::default_values(settings)),
        Scope::Profile { id } => Ok(profile_of(settings, id)?.values.clone()),
    }
}

fn profile_of<'a>(settings: &'a AppSettings, id: &str) -> Result<&'a Profile, String> {
    settings
        .profiles
        .iter()
        .find(|profile| profile.id == id)
        .ok_or_else(|| format!("Profile '{id}' not found"))
}

/// Whether `profile` holds the list `id` as its own.
fn holds_own(profile: &Profile, id: &str) -> bool {
    let held = profile.own_entries.get(LISTS);
    held.is_some_and(|held| held.own.contains(id))
}

/// Whether `profile` switched the defaults' list `id` off.
fn switched_off(profile: &Profile, id: &str) -> bool {
    let held = profile.own_entries.get(LISTS);
    held.is_some_and(|held| held.off.contains(id))
}

/// Deletes the list `id` in `scope`: from the defaults and every profile
/// that follows them in it, or from a profile alone. Where it was the active
/// one in `scope`, none is afterwards. `earlier` is the order the deleting
/// before this one in `scope` remembers (empty: none that can still be taken
/// back), so that both lists find their places in whichever order they come
/// back.
pub fn delete_list(
    settings: &mut AppSettings,
    scope: &Scope,
    id: &str,
    earlier: &[String],
) -> Result<DeletedWordList, String> {
    let values = values_of(settings, scope)?;
    let list = values.word_lists.iter().find(|list| list.id == id);
    let list = list.ok_or_else(|| format!("Word list '{id}' not found"))?;
    let (followed, active_own, off_in) = match scope {
        Scope::Defaults => {
            let off = settings.profiles.iter().filter(|p| switched_off(p, id));
            (false, false, off.map(|p| p.id.clone()).collect())
        }
        Scope::Profile { id: profile } => {
            let profile = profile_of(settings, profile)?;
            let active_own = profile.own.contains(ACTIVE);
            (!holds_own(profile, id), active_own, Vec::new())
        }
    };
    let deleted = DeletedWordList {
        scope: scope.clone(),
        list: list.clone(),
        order: order_with(&values.word_lists, earlier),
        followed,
        active: values.active_word_list_id.as_deref() == Some(id),
        active_own,
        off_in,
    };
    let mut next = settings.clone();
    profile_layers::remove_entry(&mut next, scope, LISTS, id)?;
    if deleted.active {
        profile_layers::set_value(&mut next, scope, ACTIVE, Value::Null)?;
    }
    *settings = next;
    Ok(deleted)
}

/// Where the list `id` belongs among the lists `there`: after the one that
/// came before it in `order`, else before the one that came after it, as far
/// as they are there; else before all, since those there were made later.
fn place(there: &[String], order: &[String], id: &str) -> usize {
    let at = |other: &String| there.iter().position(|one| one == other);
    let mut sides = order.split(|other| other == id);
    let before = sides.next().unwrap_or_default();
    let after = sides.next().unwrap_or_default();
    let behind = before.iter().rev().find_map(at).map(|index| index + 1);
    behind
        .or_else(|| after.iter().find_map(at))
        .unwrap_or_default()
}

/// The ids of `lists` in their order, with those of `earlier` that are gone
/// at their places among them.
fn order_with(lists: &[WordList], earlier: &[String]) -> Vec<String> {
    let mut order: Vec<String> = lists.iter().map(|list| list.id.clone()).collect();
    for id in earlier {
        if !order.contains(id) {
            order.insert(place(&order, earlier, id), id.clone());
        }
    }
    order
}

/// Sets the lists of `scope` to its own with the deleted one among them.
fn store_back(settings: &mut AppSettings, deleted: &DeletedWordList) -> Result<(), String> {
    let mut lists = values_of(settings, &deleted.scope)?.word_lists;
    lists.retain(|list| list.id != deleted.list.id);
    let there: Vec<String> = lists.iter().map(|list| list.id.clone()).collect();
    let at = place(&there, &deleted.order, &deleted.list.id);
    lists.insert(at, deleted.list.clone());
    let lists = serde_json::to_value(lists).map_err(|e| e.to_string())?;
    profile_layers::set_value(settings, &deleted.scope, LISTS, lists)
}

/// Takes a [`delete_list`] back. Fails, and changes nothing, where the
/// profile it was deleted in is gone. What came since stays: a list that is
/// there again by now, and another one switched on.
pub fn restore_list(settings: &mut AppSettings, deleted: &DeletedWordList) -> Result<(), String> {
    let mut next = settings.clone();
    match &deleted.scope {
        Scope::Defaults => restore_in_defaults(&mut next, deleted)?,
        Scope::Profile { id } => restore_in_profile(&mut next, id, deleted)?,
    }
    *settings = next;
    Ok(())
}

fn restore_in_defaults(
    settings: &mut AppSettings,
    deleted: &DeletedWordList,
) -> Result<(), String> {
    let id = &deleted.list.id;
    let values = profiles::default_values(settings);
    if values.word_lists.iter().any(|list| &list.id == id) {
        return Ok(());
    }
    store_back(settings, deleted)?;
    for profile_id in &deleted.off_in {
        // A profile deleted since has nothing to switch off.
        let Ok(profile) = profile_of(settings, profile_id) else {
            continue;
        };
        if !holds_own(profile, id) {
            let scope = Scope::Profile {
                id: profile_id.clone(),
            };
            profile_layers::remove_entry(settings, &scope, LISTS, id)?;
        } else if profile.values.word_lists.contains(&deleted.list) {
            // Its own deleting was taken back before this one, when there
            // was nothing to follow.
            profile_layers::reset_entry(settings, profile_id, LISTS, id)?;
        }
    }
    if deleted.active && values.active_word_list_id.is_none() {
        profile_layers::set_value(settings, &Scope::Defaults, ACTIVE, id.as_str().into())?;
    }
    Ok(())
}

fn restore_in_profile(
    settings: &mut AppSettings,
    profile_id: &str,
    deleted: &DeletedWordList,
) -> Result<(), String> {
    let id = &deleted.list.id;
    let profile = profile_of(settings, profile_id)?;
    let none_active = profile.values.active_word_list_id.is_none();
    if !holds_own(profile, id) {
        let defaults = profiles::default_values(settings).word_lists;
        if deleted.followed && defaults.iter().any(|list| &list.id == id) {
            profile_layers::reset_entry(settings, profile_id, LISTS, id)?;
        } else {
            store_back(settings, deleted)?;
        }
    }
    if deleted.active && none_active {
        if deleted.active_own {
            profile_layers::set_value(settings, &deleted.scope, ACTIVE, id.as_str().into())?;
        } else {
            profile_layers::reset_values(settings, profile_id, &[ACTIVE.to_string()])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;

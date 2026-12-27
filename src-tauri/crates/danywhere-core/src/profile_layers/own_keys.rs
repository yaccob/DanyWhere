//! A profile's own shortcut against one of the defaults' it follows, where
//! one press is both: the profile's wins ([`own_first`]). Nothing notes it:
//! the defaults' entry isn't switched off, it is missing in the profile's
//! list, and there again once one of the two has other keys.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{entries, find, to_fields, EntryKey};
use crate::key_sides::{identical_press, same_press};
use crate::profiles::{Profile, ProfileValues};
use crate::settings::AppSettings;
use crate::workflow::stored::LISTS;

fn keys(entry: &Value) -> &str {
    entry["shortcut"].as_str().unwrap_or_default().trim()
}

fn meet(a: &Value, b: &Value) -> bool {
    !keys(a).is_empty() && same_press(keys(a), keys(b))
}

/// Whether an entry of `list` has exactly the keys of `theirs`.
pub(super) fn covered(theirs: &Value, list: &[(String, Value)]) -> bool {
    list.iter()
        .any(|(_, own)| meet(own, theirs) && identical_press(keys(own), keys(theirs)))
}

/// Per list, the entries of `defaults` that `profile` follows but doesn't
/// have, since a shortcut of its own has their keys.
pub(super) fn covered_in(
    profile: &Profile,
    defaults: &ProfileValues,
) -> BTreeMap<String, BTreeSet<String>> {
    let (mine, defaults) = (to_fields(&profile.values), to_fields(defaults));
    let id = EntryKey::Property("id");
    let of_list = |list: &str| {
        let held = profile.own_entries.get(list)?;
        let mine = entries(id, mine.get(list));
        let (own, _): (Vec<_>, Vec<_>) = mine
            .iter()
            .cloned()
            .partition(|(id, _)| held.own.contains(id));
        let follows = |id: &String| find(&mine, id).is_none() && !held.off.contains(id);
        let theirs = entries(id, defaults.get(list)).into_iter();
        let ids: BTreeSet<String> = theirs
            .filter(|(id, entry)| follows(id) && covered(entry, &own))
            .map(|(id, _)| id)
            .collect();
        (!ids.is_empty()).then(|| (list.to_string(), ids))
    };
    LISTS.into_iter().filter_map(of_list).collect()
}

/// Whether `own` sends or presses anything `theirs` doesn't.
fn does_more(own: &Value, theirs: &Value) -> bool {
    let on = |entry: &Value, flag: &str| entry[flag] == Value::Bool(true);
    let presses = |entry: &Value| {
        entry["append_text"]
            .as_str()
            .is_some_and(|t| t.contains('{'))
    };
    ["post_processes", "send_context", "send_collected_context"]
        .iter()
        .any(|flag| on(own, flag) && !on(theirs, flag))
        || (presses(own) && own["append_text"] != theirs["append_text"])
}

/// `merged`, a profile's list of shortcuts (id, entry, whether it is its
/// own), with each own one in the place of the defaults' it shares a press
/// with, which goes where it has exactly the same keys. Another one the
/// profile added (`defaults`, their list, doesn't have it) is passed only on
/// the way to the head, which the commands from outside go by: nothing would
/// say their order once the keys differ again. Elsewhere theirs goes behind.
/// `before` is the list the profile had: where the defaults' stood there on
/// these keys and came first (a file from before this rule), it keeps the
/// press if the own one would send more, so that reading a file sends
/// nothing new, and if the two overlap in part, so that the presses only it
/// has aren't lost.
/// `drawn`: the profile runs a workflow a person changed, noted beside its
/// lists; what stood there stays then, or it would be made anew from them.
pub(super) fn own_first(
    mut merged: Vec<(String, Value, bool)>,
    defaults: &[(String, Value)],
    before: &[(String, Value)],
    drawn: bool,
) -> Vec<(String, Value, bool)> {
    let at_before = |id: &str| before.iter().position(|(other, _)| other == id);
    let added = |entry: &(String, Value, bool)| entry.2 && find(defaults, &entry.0).is_none();
    let own: Vec<String> = merged.iter().filter(|e| e.2).map(|e| e.0.clone()).collect();
    for id in own {
        let Some(mut at) = merged.iter().position(|entry| entry.0 == id) else {
            continue;
        };
        let entry = merged[at].1.clone();
        let mut index = 0;
        while index < merged.len() {
            let (their_id, theirs, is_own) = &merged[index];
            let stood = find(before, their_id).is_some_and(|was| keys(was) == keys(theirs))
                && at_before(their_id) < at_before(&id);
            let same = identical_press(keys(theirs), keys(&entry));
            let stays = stood && (drawn || !same || does_more(&entry, theirs));
            if *is_own || !meet(theirs, &entry) || stays {
                index += 1;
                continue;
            }
            let past_another =
                index < at && added(&merged[at]) && merged[index..at].iter().any(added);
            if index > 0 && past_another {
                let theirs = merged.remove(index);
                if !same {
                    merged.insert(at, theirs);
                }
                at -= 1;
                continue;
            }
            if index < at {
                let own = merged.remove(at);
                merged.insert(index, own);
                at = index;
                index += 1;
            }
            if same {
                merged.remove(index);
                at -= usize::from(index < at);
            } else {
                index += 1;
            }
        }
    }
    merged
}

/// Whether the change of the defaults' shortcuts from `before` to `after`
/// brings one onto a press of a profile's own that [`own_first`] doesn't
/// settle: in another list, on a part of its presses, or on its cancel.
pub(crate) fn meets_own(before: &AppSettings, after: &AppSettings) -> bool {
    let fields = |settings| super::defaults_fields(settings);
    let (was, is) = (fields(before), fields(after));
    let id = EntryKey::Property("id");
    after.profiles.iter().any(|profile| {
        let values = super::to_fields(&profile.values);
        let held = |list: &str| profile.own_entries.get(list);
        let own_of = |list: &'static str| {
            let entries = entries(id, values.get(list)).into_iter();
            entries.filter(move |(id, _)| held(list).is_some_and(|held| held.own.contains(id)))
        };
        let own: Vec<(&str, Value)> = LISTS
            .into_iter()
            .flat_map(|list| own_of(list).map(move |(_, entry)| (list, entry)))
            .collect();
        let cancels = held("bindings").into_iter().flat_map(|held| &held.own);
        let cancels: Vec<&str> = cancels
            .filter(|id| !crate::app_keys::is_app_binding(id))
            .filter_map(|id| profile.values.bindings.get(id))
            .map(|binding| binding.current_binding.trim())
            .filter(|keys| !keys.is_empty())
            .collect();
        LISTS.into_iter().any(|list| {
            let then = entries(id, was.get(list));
            entries(id, is.get(list)).iter().any(|(id, theirs)| {
                let followed =
                    held(list).is_none_or(|held| !held.own.contains(id) && !held.off.contains(id));
                let moved = find(&then, id).is_none_or(|was| keys(was) != keys(theirs));
                let settled = |other: &str, own: &Value| {
                    other == list && identical_press(keys(own), keys(theirs))
                };
                followed
                    && moved
                    && (own
                        .iter()
                        .any(|(other, own)| meet(own, theirs) && !settled(other, own))
                        || cancels.iter().any(|own| same_press(own, keys(theirs))))
            })
        })
    })
}

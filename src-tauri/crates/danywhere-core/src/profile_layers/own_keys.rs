//! A profile's own shortcut against one of the defaults' it follows, where
//! one press is both: the profile's wins ([`own_first`]). Nothing notes it:
//! the defaults' entry isn't switched off, it is missing in the profile's
//! list, and there again once one of the two has other keys. Where a list
//! can't settle it so, the defaults' keeps the keys it had in the profile
//! ([`as_followed`]).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use super::{assemble, entries, find, from_fields, to_fields, EntryKey, Fields};
use crate::key_sides::{identical_press, same_press};
use crate::profiles::{Profile, ProfileValues};
use crate::settings::AppSettings;
use crate::workflow::stored::check_names::CHECK_SWITCH;
use crate::workflow::stored::{lists_own, switch_own, LISTS};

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

/// Whether `own` sends anything to a language model that `theirs` doesn't.
fn sends_more(own: &Value, theirs: &Value) -> bool {
    let on = |entry: &Value, flag: &str| entry[flag] == Value::Bool(true);
    on(own, "post_processes")
        && ["post_processes", "send_context", "send_collected_context"]
            .iter()
            .any(|flag| on(own, flag) && !on(theirs, flag))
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

/// One of the defaults' shortcuts a profile follows without having it as
/// they do.
struct Moved {
    list: &'static str,
    id: String,
    /// The keys it has in the profile; `None` where the profile lacks it,
    /// since a shortcut of its own covered it.
    had: Option<String>,
    /// The keys it has in the defaults.
    to: String,
    /// It doesn't come onto `to` in the profile.
    stays: bool,
}

impl Moved {
    /// Whether `other` stays because this one does: the two were on one key
    /// (a start and the end on it), would be, or `other` would come onto the
    /// key this one keeps.
    fn holds(&self, other: &Self) -> bool {
        let had = self.had.as_deref();
        let together = had.zip(other.had.as_deref());
        together.is_some_and(|(had, other)| identical_press(had, other))
            || same_press(&self.to, &other.to)
            || had.is_some_and(|had| same_press(had, &other.to))
    }
}

/// Whether `profile` follows the defaults in entry `id` of `list`.
fn follows(profile: &Profile, list: &str, id: &str) -> bool {
    let held = profile.own_entries.get(list);
    held.is_none_or(|held| !held.own.contains(id) && !held.off.contains(id))
}

/// One of a profile's own shortcuts: of a list, or of its bindings (cancel),
/// which have none.
struct Own {
    list: Option<&'static str>,
    id: String,
    entry: Value,
}

/// `profile`'s own shortcuts that have keys, which has the values `mine`.
fn own_shortcuts(profile: &Profile, mine: &Fields) -> Vec<Own> {
    let of_list = |list: &'static str| {
        let own = profile.own_entries.get(list).map(|held| &held.own);
        let own = own.filter(|own| !own.is_empty()).into_iter();
        own.flat_map(move |own| {
            let mut entries = entries(EntryKey::Property("id"), mine.get(list));
            entries.retain(|(id, _)| own.contains(id));
            entries
        })
        .map(move |(id, entry)| Own {
            list: Some(list),
            id,
            entry,
        })
    };
    let bindings = profile.own_entries.get("bindings").into_iter();
    let bindings = bindings
        .flat_map(|held| &held.own)
        .filter(|id| !crate::app_keys::is_app_binding(id))
        .filter_map(|id| profile.values.bindings.get(id))
        .map(|binding| Own {
            list: None,
            id: binding.id.clone(),
            entry: json!({ "shortcut": binding.current_binding }),
        });
    let own = LISTS.into_iter().flat_map(of_list).chain(bindings);
    own.filter(|own| !keys(&own.entry).is_empty()).collect()
}

/// Whether the defaults' shortcut `theirs` of `list` may go where the
/// `defaults` have it in a profile with the shortcuts `own`:
///
/// - where one of the same list has exactly its keys it isn't in the
///   profile at all ([`own_first`]), whatever else is on them;
/// - a start or a hold shortcut may come onto the profile's own version of
///   the end that the defaults have on these keys too, as when they are
///   renamed back: the profile then has there what they have;
/// - it may meet nothing else of the profile's own.
///
/// Either way nothing begins to send text to a language model that didn't:
/// a start, by the first of which the plain command from outside goes, never
/// gets to an own end that sends more than theirs, nor a hold shortcut that
/// sends to one that sends less.
fn goes(list: &str, theirs: &Value, own: &[Own], defaults: &Fields) -> bool {
    let to = keys(theirs);
    let exactly = |entry: &Value| identical_press(keys(entry), to);
    let covered = own
        .iter()
        .any(|own| own.list == Some(list) && exactly(&own.entry));
    let ends = entries(EntryKey::Property("id"), defaults.get("end_keys"));
    let theirs_of = |own: &Own| {
        let of = |(id, end): &&(String, Value)| exactly(end) && (covered || *id == own.id);
        ends.iter().find(of).map(|(_, end)| end)
    };
    let harmless = |own: &Own| match (list, own.list) {
        ("start_keys", Some("end_keys")) => {
            exactly(&own.entry) && theirs_of(own).is_some_and(|end| !sends_more(&own.entry, end))
        }
        ("hold_keys", Some("end_keys")) if !covered => {
            exactly(&own.entry) && theirs_of(own).is_some() && !sends_more(theirs, &own.entry)
        }
        _ => covered,
    };
    let mut met = own.iter().filter(|own| same_press(keys(&own.entry), to));
    met.all(harmless)
}

/// The `defaults` as `profile`, which has the values `mine`, follows them;
/// `None` where that is as they are.
///
/// This alone says how far a key changed in the defaults goes, on the page
/// or in the lists: into every profile that follows the shortcut, but for one
/// where the new key meets a shortcut of its own that it may not come onto
/// ([`goes`]): in another list, on a part of its presses, or its cancel.
/// There the shortcut keeps the keys it has in the profile, with
/// those that go with it ([`Moved::holds`]), and one that was covered stays
/// out. Nothing notes that: the profile's list tells it, and once the two no
/// longer meet the profile takes the defaults' keys. A profile whose workflow
/// is the defaults' takes whatever they have.
pub(super) fn as_followed(profile: &Profile, mine: &Fields, defaults: &Fields) -> Option<Fields> {
    let switch = defaults.get(CHECK_SWITCH).and_then(Value::as_bool);
    if !lists_own(profile) && !switch_own(profile, switch.unwrap_or_default()) {
        return None;
    }
    let own = own_shortcuts(profile, mine);
    if own.is_empty() {
        return None;
    }
    let id = EntryKey::Property("id");
    let mut moved: Vec<Moved> = Vec::new();
    for list in LISTS {
        let here = entries(id, mine.get(list));
        for (id, theirs) in entries(id, defaults.get(list)) {
            let had = find(&here, &id).map(|had| keys(had).to_string());
            let to = keys(&theirs).to_string();
            let same = had
                .as_ref()
                .is_some_and(|had| had.is_empty() || identical_press(had, &to));
            if same || to.is_empty() || !follows(profile, list, &id) {
                continue;
            }
            let stays = !goes(list, &theirs, &own, defaults);
            moved.push(Moved {
                list,
                id,
                had,
                to,
                stays,
            });
        }
    }
    while let Some(at) = moved
        .iter()
        .position(|one| !one.stays && moved.iter().any(|other| other.stays && other.holds(one)))
    {
        moved[at].stays = true;
    }
    moved.retain(|one| one.stays);
    if moved.is_empty() {
        return None;
    }
    let mut followed = defaults.clone();
    for list in LISTS {
        let as_here = |(entry_id, mut entry): (String, Value)| {
            let mut stay = moved.iter().filter(|one| one.list == list);
            if let Some(one) = stay.find(|one| one.id == entry_id) {
                entry["shortcut"] = Value::String(one.had.clone()?);
            }
            Some((entry_id, entry))
        };
        let theirs = entries(id, defaults.get(list)).into_iter();
        let theirs = assemble(id, theirs.filter_map(as_here).collect());
        followed.insert(list.to_string(), theirs);
    }
    Some(followed)
}

/// Gives each profile of `next` the shortcuts of the defaults it comes to
/// follow by the change from `before`: one they got, or one it had switched
/// off or as its own. What a profile followed before and still lacks is
/// covered there, and [`as_followed`] decides about it. One on a key that
/// another shortcut keeps in the profile doesn't come.
pub(super) fn take_new(before: &AppSettings, next: &mut AppSettings) -> Result<(), String> {
    let id = EntryKey::Property("id");
    let defaults = super::defaults_fields(next);
    let defaults_then = super::defaults_fields(before);
    for profile in &mut next.profiles {
        let mut profiles = before.profiles.iter();
        let Some(then) = profiles.find(|then| then.id == profile.id) else {
            continue;
        };
        let mut mine = to_fields(&profile.values);
        if own_shortcuts(profile, &mine).is_empty() {
            continue;
        }
        let mine_then = to_fields(&then.values);
        let kept: Vec<String> = LISTS
            .into_iter()
            .flat_map(|list| {
                let theirs = entries(id, defaults.get(list));
                let mut kept = entries(id, mine.get(list));
                kept.retain(|(id, had)| {
                    let to = find(&theirs, id).filter(|_| follows(profile, list, id));
                    to.is_some_and(|to| !identical_press(keys(had), keys(to)))
                });
                kept
            })
            .map(|(_, had)| keys(&had).to_string())
            .collect();
        let mut came = false;
        for list in LISTS {
            let (theirs_then, had) = (
                entries(id, defaults_then.get(list)),
                entries(id, mine_then.get(list)),
            );
            let mut here = entries(id, mine.get(list));
            let known = here.len();
            for (id, theirs) in entries(id, defaults.get(list)) {
                let covered = find(&theirs_then, &id).is_some()
                    && follows(then, list, &id)
                    && find(&had, &id).is_none();
                let taken = kept.iter().any(|kept| same_press(kept, keys(&theirs)));
                let lacks = find(&here, &id).is_none() && follows(profile, list, &id);
                if lacks && !covered && !taken {
                    here.push((id, theirs));
                }
            }
            if here.len() > known {
                came = true;
                mine.insert(list.to_string(), assemble(id, here));
            }
        }
        if came {
            profile.values = from_fields(mine)?;
        }
    }
    Ok(())
}

/// Puts the keys that `beside`, the lists `profile` had once, have for the
/// shortcuts it follows back into `mine`, for [`as_followed`] to decide
/// again which of them stay.
pub(super) fn put_keys_back(profile: &Profile, mine: &mut Fields, beside: &Value) {
    let id = EntryKey::Property("id");
    for list in LISTS {
        let mut here = entries(id, mine.get(list));
        for (id, had) in entries(id, beside.get(list)) {
            if !follows(profile, list, &id) {
                continue;
            }
            match here.iter_mut().find(|(other, _)| *other == id) {
                Some((_, entry)) => entry["shortcut"] = had["shortcut"].clone(),
                None => here.push((id, had)),
            }
        }
        mine.insert(list.to_string(), assemble(id, here));
    }
}

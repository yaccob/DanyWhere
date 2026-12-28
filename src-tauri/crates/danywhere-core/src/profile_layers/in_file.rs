//! What of a profile's values its exported file names as the profile's own
//! and as switched off (`profile_transfer`), so that the imported one goes
//! its own way beside the defaults just where the original does, also in
//! what the defaults say the same today.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{entries, find, list_key, own_keys, to_fields, EntryKey, OwnEntries, LIST_FIELDS};
use crate::profiles::{Profile, ProfileValues, WORKFLOW_FIELD};

/// The API keys, of which a file brings one at most.
const KEYS: &str = "post_process_api_keys";
/// The prompts and which are active: always the file's own, under the ids
/// their texts have here (`prompt_library`).
const PROMPT_ORDER: &str = "post_process_prompt_order";
/// What an import gives another id here, in an entry of a shortcut list.
const PROMPT: &str = "prompt_id";

/// The values a profile holds as its own and the defaults' entries it had
/// switched off, by their names in the file. Its workflow isn't among them:
/// the file notes that beside (`ExportedProfile::own_workflow`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct HeldOwn {
    #[serde(default)]
    values: BTreeSet<String>,
    #[serde(default)]
    entries: BTreeMap<String, OwnEntries>,
    /// The defaults' shortcuts it followed but didn't have, since one of its
    /// own had their keys (`own_keys`), by list. An older app reads past it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    covered: BTreeMap<String, BTreeSet<String>>,
}

impl HeldOwn {
    /// What `profile` holds beside `defaults`, as its file names it: an entry
    /// it had switched off when the defaults lost it is one it switched off.
    pub fn of(profile: &Profile, defaults: &ProfileValues) -> Self {
        let mut values = profile.own.clone();
        values.remove(WORKFLOW_FIELD);
        let entries = profile.own_entries.iter().map(|(list, held)| {
            let held = OwnEntries {
                own: held.own.clone(),
                off: held.off.union(&held.gone).cloned().collect(),
                gone: BTreeSet::new(),
            };
            (list.clone(), held)
        });
        Self {
            values,
            entries: entries.collect(),
            covered: own_keys::covered_in(profile, defaults),
        }
    }

    /// Of the API keys only `provider`'s, the one that travels, is the
    /// profile's own: the others are the ones here.
    pub fn keep_key_of(&mut self, provider: Option<&str>) {
        let names = provider.is_some_and(|id| self.names_entry(KEYS, id));
        self.entries.remove(KEYS);
        if let Some(id) = provider.filter(|_| names) {
            let own = BTreeSet::from([id.to_string()]);
            let held = OwnEntries {
                own,
                ..Default::default()
            };
            self.entries.insert(KEYS.to_string(), held);
        }
    }

    /// Whether the profile holds `field` as its own.
    pub fn names_value(&self, field: &str) -> bool {
        self.values.contains(field)
    }

    /// Whether the profile holds entry `id` of `list` as its own.
    pub fn names_entry(&self, list: &str, id: &str) -> bool {
        let held = self.entries.get(list);
        held.is_some_and(|held| held.own.contains(id))
    }

    /// The profile follows the defaults in `field`.
    pub fn forget_value(&mut self, field: &str) {
        self.values.remove(field);
    }

    /// The profile follows the defaults in entry `id` of `list`.
    pub fn forget_entry(&mut self, list: &str, id: &str) {
        if let Some(held) = self.entries.get_mut(list) {
            held.own.remove(id);
        }
    }

    /// Makes in the imported `profile`, coupled to the defaults `here`
    /// wherever it says the same, its own what the file names as such: a
    /// value or an entry it has as the file has it (`in_file`). What the
    /// import settled otherwise (`profile_import_trust`) goes on following
    /// the defaults. An entry switched off there that the defaults here
    /// don't have is noted as [`OwnEntries::gone`]. One of the defaults' that
    /// a shortcut of its own covered there and covers here isn't switched
    /// off: like the original it has that one again once the keys differ.
    pub fn hold(&self, profile: &mut Profile, in_file: &ProfileValues, here: &ProfileValues) {
        let (mine, theirs) = (to_fields(&profile.values), to_fields(in_file));
        let here = to_fields(here);
        for field in &self.values {
            let plain = mine.contains_key(field)
                && field != WORKFLOW_FIELD
                && list_key(LIST_FIELDS, field).is_none();
            if plain && (field == PROMPT_ORDER || mine.get(field) == theirs.get(field)) {
                profile.own.insert(field.clone());
            }
        }
        for (field, named) in &self.entries {
            let Some(key) = list_key(LIST_FIELDS, field) else {
                continue;
            };
            let list = |fields: &super::Fields| entries(key, fields.get(field));
            let (mine, theirs, here) = (list(&mine), list(&theirs), list(&here));
            let as_there = |id: &&String| {
                let entry = find(&mine, id);
                entry.is_some()
                    && (field == KEYS
                        || entry.map(but_for_its_prompt)
                            == find(&theirs, id).map(but_for_its_prompt))
            };
            let own: Vec<String> = named.own.iter().filter(as_there).cloned().collect();
            let not_here = |id: &&String| find(&mine, id).is_none() && find(&here, id).is_none();
            let gone: Vec<String> = named.off.iter().filter(not_here).cloned().collect();
            if own.is_empty() && gone.is_empty() {
                continue;
            }
            let held = profile.own_entries.entry(field.clone()).or_default();
            held.own.extend(own);
            held.gone.extend(gone);
        }
        for (field, named) in &self.covered {
            let Some(held) = profile.own_entries.get_mut(field) else {
                continue;
            };
            let id = EntryKey::Property("id");
            let theirs = entries(id, here.get(field));
            let mut own = entries(id, mine.get(field));
            own.retain(|(id, _)| held.own.contains(id));
            held.off.retain(|id| {
                let covered = |entry| own_keys::covered(entry, &own);
                !(named.contains(id) && find(&theirs, id).is_some_and(covered))
            });
        }
    }
}

/// `entry` without the id of its prompt.
fn but_for_its_prompt(entry: &Value) -> Value {
    let mut entry = entry.clone();
    if let Some(fields) = entry.as_object_mut() {
        fields.remove(PROMPT);
    }
    entry
}

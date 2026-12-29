//! DanyWhere: the defaults and the profiles that override them ("defaults
//! for everything, a profile overrides what it needs"; user, 2026-11-19,
//! decisions P1–P11 in the sidecar note `2026-11-19_1711`).
//!
//! The defaults (the "Grundeinstellungen", `AppSettings::default_values`)
//! hold a value for every field of [`ProfileValues`]. A profile holds each
//! field either **coupled** (it follows the default) or as its **own** value
//! (it stays when the default changes, even while it happens to be equal).
//!
//! The model is *materialized*: `Profile::values` always holds a profile's
//! complete effective values, and `Profile::own` names the fields it holds
//! as its own. A coupled field always equals the default; when a default
//! changes, [`propagate`] copies it into every profile's coupled field. So
//! the code that reads a profile's values (`app_profiles::with_values`,
//! `app_profiles::CurrentDictation`, `profile_redo`, the export) stays as
//! it is.
//!
//! Everything here works on the serde names of the fields of
//! [`ProfileValues`], through `serde_json`, with no code per field: a field
//! added to `ProfileValues` (and mirrored in `from_settings`/`apply_to`)
//! couples without touching this file.
//!
//! **Lists entry by entry (P10).** Fields registered in [`LIST_FIELDS`] are
//! never coupled or own as a whole: each entry is. A profile can change an
//! entry, add one, or switch one of the defaults' entries off
//! ([`OwnEntries`]). A list is either an array of objects told apart by a
//! property (`word_lists` by `id`) or a map told apart by its keys (the
//! model and effort per provider). In the four lists of shortcuts a
//! profile's own entry wins over one of the defaults' on its keys, and one
//! of the defaults' keeps its keys in a profile where new ones would meet an
//! own entry otherwise (`own_keys`).
//!
//! **In use (P2).** `active_profile_id == DEFAULT_PROFILE_ID` means the
//! defaults are in use; no profile has that id. The flat fields of
//! `AppSettings` keep holding the effective values of whatever is in use.
//!
//! **Old write paths.** Handy's `change_*_setting` commands, the tray and
//! the shortcuts keep writing the flat fields. [`route_flat`] (called by
//! `settings::update_settings`) sends every changed field where its value
//! came from:
//!
//! - the defaults are in use → the default (and on to every coupled profile);
//! - a profile is in use and holds the field as its own → that profile;
//! - a profile is in use and the field is coupled → the default (and on).
//!
//! In a list, each entry counts as a value of its own: a changed or removed
//! entry goes where it came from (a profile's own entry → the profile, where
//! removing one of the defaults' entries switches it off; a coupled entry →
//! the defaults); a new entry has no source yet and counts as coupled, so
//! it goes to the defaults, unless the profile had switched that id off,
//! which then becomes its own entry. This rule holds until the interface
//! names a target itself (strand E2), through the commands below, which say
//! where a value goes ([`Scope`]).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use crate::json_conversion::{JsonConversion, Serde};
use crate::profiles::{self, Profile, ProfileValues, DEFAULT_PROFILE_ID, WORKFLOW_FIELD};
use crate::settings::{self, AppSettings};
use crate::workflow::stored::LISTS;

/// Where a command sets or removes a value: in the defaults or in a profile.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Scope {
    /// The defaults ("Grundeinstellungen").
    Defaults,
    /// The profile with this id.
    Profile { id: String },
}

/// A profile's own entries of one list field (P10).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, Type)]
pub struct OwnEntries {
    /// Entries the profile changed or added, by id: they stay as they are in
    /// the profile when the defaults change.
    #[serde(default)]
    pub own: BTreeSet<String>,
    /// Entries of the defaults the profile switched off, by id.
    #[serde(default)]
    pub off: BTreeSet<String>,
    /// Entries the profile had switched off when the defaults lost them, by
    /// id. Nothing follows from them until an undo brings one back to the
    /// defaults, which stays switched off here then ([`had_off`]); one the
    /// defaults get otherwise is the profile's too.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub gone: BTreeSet<String>,
}

impl OwnEntries {
    /// Whether the profile follows the defaults in every entry.
    pub fn is_empty(&self) -> bool {
        self.own.is_empty() && self.off.is_empty()
    }
}

/// Whether `profile` had entry `id` of `list` switched off when the
/// defaults lost it: an undo that brings it back there leaves it switched
/// off here, also in a profile that wasn't there yet when it was lost (an
/// import, whose file names it).
pub fn had_off(profile: &Profile, list: &str, id: &str) -> bool {
    let held = profile.own_entries.get(list);
    held.is_some_and(|held| held.gone.contains(id))
}

/// How the entries of a list field are told apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKey {
    /// An array of objects, each told apart by this property.
    Property(&'static str),
    /// A map, each entry told apart by its key.
    MapKey,
}

/// A field of [`ProfileValues`] that deviates entry by entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListField {
    /// The serde name of the field.
    pub field: &'static str,
    pub key: EntryKey,
}

/// The fields of [`ProfileValues`] that deviate entry by entry (P10); every
/// other field is coupled or own as a whole. A new list plugs in with one
/// line, as strand D's `bindings` (a map by binding id) and `end_keys` (a
/// list by `id`) did.
///
/// Post-processing is kept per provider (its settings, model, effort and
/// API key), so a profile that picks its own model or key for one provider
/// still follows the defaults for the others (the user's table counts
/// "model (Anthropic)" as one value).
pub const LIST_FIELDS: &[ListField] = &[
    ListField {
        field: "word_lists",
        key: EntryKey::Property("id"),
    },
    ListField {
        field: "post_process_providers",
        key: EntryKey::Property("id"),
    },
    ListField {
        field: "post_process_models",
        key: EntryKey::MapKey,
    },
    ListField {
        field: "post_process_efforts",
        key: EntryKey::MapKey,
    },
    ListField {
        field: "post_process_api_keys",
        key: EntryKey::MapKey,
    },
    // Strand D: the shortcuts by their binding id, the end shortcuts by id.
    ListField {
        field: "bindings",
        key: EntryKey::MapKey,
    },
    ListField {
        field: "end_keys",
        key: EntryKey::Property("id"),
    },
    // The start and hold shortcuts (2026-11-26), by id.
    ListField {
        field: "start_keys",
        key: EntryKey::Property("id"),
    },
    ListField {
        field: "hold_keys",
        key: EntryKey::Property("id"),
    },
    // The instruction shortcuts (variant b, 2026-11-26), by id.
    ListField {
        field: "instruction_keys",
        key: EntryKey::Property("id"),
    },
];

/// How a field of [`ProfileValues`] couples, for the interface.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FieldKind {
    /// One value, coupled or own as a whole.
    Value,
    /// A list of objects told apart by the property `key`, entry by entry.
    List { key: String },
    /// A map whose entries are told apart by their keys, entry by entry.
    Map,
}

/// A field of [`ProfileValues`]: its serde name and how it couples.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ProfileField {
    pub name: String,
    pub kind: FieldKind,
}

/// The values of a profile (or the defaults) as a JSON object, by the serde
/// names of the fields of [`ProfileValues`]. Everything below works on this,
/// so it needs no code per field.
pub type Fields = serde_json::Map<String, Value>;

fn to_fields(values: &ProfileValues) -> Fields {
    to_fields_through(Serde, values)
}

fn to_fields_through(json: impl JsonConversion, values: &ProfileValues) -> Fields {
    match json.write(values) {
        Ok(Value::Object(fields)) => fields,
        // A struct of plain data always serializes to an object.
        _ => Fields::new(),
    }
}

fn from_fields(fields: Fields) -> Result<ProfileValues, String> {
    from_fields_through(Serde, fields)
}

fn from_fields_through(json: impl JsonConversion, fields: Fields) -> Result<ProfileValues, String> {
    json.read(Value::Object(fields))
        .map_err(|e| format!("Invalid profile value: {e}"))
}

/// How the entries of `field` are told apart, if it deviates entry by entry.
fn list_key(lists: &[ListField], field: &str) -> Option<EntryKey> {
    lists
        .iter()
        .find(|list| list.field == field)
        .map(|list| list.key)
}

/// The serde names of the fields of [`ProfileValues`], sorted
/// (`profiles::value_names`).
pub fn field_names() -> Vec<String> {
    profiles::value_names().to_vec()
}

/// Every field of [`ProfileValues`] with how it couples.
pub fn fields() -> Vec<ProfileField> {
    field_names()
        .into_iter()
        .map(|name| {
            let kind = match list_key(LIST_FIELDS, &name) {
                Some(EntryKey::Property(key)) => FieldKind::List {
                    key: key.to_string(),
                },
                Some(EntryKey::MapKey) => FieldKind::Map,
                None => FieldKind::Value,
            };
            ProfileField { name, kind }
        })
        .collect()
}

/// How `field` couples, or an error for a name `ProfileValues` doesn't have.
fn check_field(field: &str) -> Result<Option<EntryKey>, String> {
    if field_names().iter().any(|name| name == field) {
        Ok(list_key(LIST_FIELDS, field))
    } else {
        Err(format!("Unknown profile value '{field}'"))
    }
}

/// How many own values `profile` has (P5): its own fields plus, per list,
/// its own and its switched-off entries. The window counts the workflow only
/// where a person changed it (`workflow::stored::profile_for_window`).
pub fn own_count(profile: &Profile) -> usize {
    profile.own.len()
        + profile
            .own_entries
            .values()
            .map(|entries| entries.own.len() + entries.off.len())
            .sum::<usize>()
}

// ---- Lists entry by entry ------------------------------------------------

/// The entries of a list value, in order, by id.
fn entries(key: EntryKey, value: Option<&Value>) -> Vec<(String, Value)> {
    match (key, value) {
        (EntryKey::Property(name), Some(Value::Array(items))) => items
            .iter()
            .filter_map(|item| Some((item.get(name)?.as_str()?.to_string(), item.clone())))
            .collect(),
        (EntryKey::MapKey, Some(Value::Object(map))) => map
            .iter()
            .map(|(id, entry)| (id.clone(), entry.clone()))
            .collect(),
        _ => Vec::new(),
    }
}

/// A list value made of `entries`.
fn assemble(key: EntryKey, entries: Vec<(String, Value)>) -> Value {
    match key {
        EntryKey::Property(_) => {
            Value::Array(entries.into_iter().map(|(_, entry)| entry).collect())
        }
        EntryKey::MapKey => Value::Object(entries.into_iter().collect()),
    }
}

fn find<'a>(entries: &'a [(String, Value)], id: &str) -> Option<&'a Value> {
    entries
        .iter()
        .find(|(entry_id, _)| entry_id == id)
        .map(|(_, entry)| entry)
}

/// `list` with `entry` as entry `id`, in its place or at the end.
fn upsert(list: &mut Vec<(String, Value)>, id: &str, entry: &Value) {
    match list.iter_mut().find(|(entry_id, _)| entry_id == id) {
        Some(slot) => slot.1 = entry.clone(),
        None => list.push((id.to_string(), entry.clone())),
    }
}

/// A profile's effective list: the defaults' entries it follows, its own
/// versions of others, without those it switched off, then the entries it
/// added, in its order.
fn merge_list(key: EntryKey, defaults: &Value, profile: &Value, own: &OwnEntries) -> Value {
    let defaults = entries(key, Some(defaults));
    let mine = entries(key, Some(profile));
    let mut merged = Vec::new();
    for (id, entry) in &defaults {
        if own.off.contains(id) {
            continue;
        }
        let entry = if own.own.contains(id) {
            find(&mine, id).unwrap_or(entry)
        } else {
            entry
        };
        merged.push((id.clone(), entry.clone()));
    }
    for (id, entry) in &mine {
        if own.own.contains(id) && find(&defaults, id).is_none() {
            merged.push((id.clone(), entry.clone()));
        }
    }
    assemble(key, merged)
}

/// The own entries of a list that `profile` holds against `defaults`: an
/// equal entry is coupled, a differing or added one its own, a missing one
/// switched off.
fn compare_list(key: EntryKey, defaults: &Value, profile: &Value) -> OwnEntries {
    let defaults = entries(key, Some(defaults));
    let mine = entries(key, Some(profile));
    OwnEntries {
        own: mine
            .iter()
            .filter(|(id, entry)| find(&defaults, id) != Some(entry))
            .map(|(id, _)| id.clone())
            .collect(),
        off: defaults
            .iter()
            .filter(|(id, _)| find(&mine, id).is_none())
            .map(|(id, _)| id.clone())
            .collect(),
        gone: BTreeSet::new(),
    }
}

/// Drops own ids the profile's list no longer has; switched-off ids the
/// defaults no longer have are noted as gone until they have them again.
fn tidy_list(key: EntryKey, defaults: &Value, profile: &Value, own: &mut OwnEntries) {
    let defaults = entries(key, Some(defaults));
    let mine = entries(key, Some(profile));
    own.own.retain(|id| find(&mine, id).is_some());
    let theirs = |id: &String| find(&defaults, id).is_some();
    let lost = own.off.iter().filter(|id| !theirs(id)).cloned();
    own.gone.extend(lost);
    own.gone.retain(|id| !theirs(id) && !own.own.contains(id));
    own.off.retain(|id| theirs(id) && !own.own.contains(id));
}

// ---- Fields --------------------------------------------------------------

/// A profile's effective values from the defaults and what it holds as its
/// own; `lists` say which fields deviate entry by entry.
fn effective_fields(
    lists: &[ListField],
    defaults: &Fields,
    profile: &Fields,
    own: &BTreeSet<String>,
    own_entries: &BTreeMap<String, OwnEntries>,
) -> Fields {
    let mut effective = profile.clone();
    let coupled = OwnEntries::default();
    let workflow = profile.get(WORKFLOW_FIELD).filter(|w| !w.is_null());
    let drawn = own.contains(WORKFLOW_FIELD)
        && workflow.is_some_and(|w| !crate::workflow::stored::lossless(w));
    for (field, default) in defaults.iter().filter(|f| f.0 != WORKFLOW_FIELD) {
        let value = match list_key(lists, field) {
            Some(key) => {
                let mine = profile.get(field).unwrap_or(&Value::Null);
                let own = own_entries.get(field).unwrap_or(&coupled);
                let merged = merge_list(key, default, mine, own);
                if own.own.is_empty() || !LISTS.contains(&field.as_str()) {
                    merged
                } else {
                    let is_own = |(id, entry)| (own.own.contains(&id), id, entry);
                    let merged = entries(key, Some(&merged)).into_iter().map(is_own);
                    let merged = merged.map(|(is_own, id, entry)| (id, entry, is_own));
                    let theirs = entries(key, Some(default));
                    let before = entries(key, Some(mine));
                    let settled = own_keys::own_first(merged.collect(), &theirs, &before, drawn);
                    assemble(key, settled.into_iter().map(|e| (e.0, e.1)).collect())
                }
            }
            None if own.contains(field) && profile.contains_key(field) => continue,
            None => default.clone(),
        };
        effective.insert(field.clone(), value);
    }
    effective
}

/// What `profile` holds as its own against `defaults`: the fields that
/// differ, and per list the entries that differ or are missing.
fn compare_fields(
    lists: &[ListField],
    defaults: &Fields,
    profile: &Fields,
) -> (BTreeSet<String>, BTreeMap<String, OwnEntries>) {
    let mut own = BTreeSet::new();
    let mut own_entries = BTreeMap::new();
    for (field, value) in profile {
        let Some(default) = defaults.get(field).filter(|_| field != WORKFLOW_FIELD) else {
            continue;
        };
        match list_key(lists, field) {
            Some(key) => {
                let entries = compare_list(key, default, value);
                if !entries.is_empty() {
                    own_entries.insert(field.clone(), entries);
                }
            }
            None if value != default => {
                own.insert(field.clone());
            }
            None => {}
        }
    }
    (own, own_entries)
}

/// Sends what changed from `old` to `new` (a profile's values, through an
/// old write path) where it came from: into `profile` (its fields) where it
/// holds the field or entry as its own, else into `defaults` (rule in the
/// module comment). The profile's lists take `new` as they are; merging
/// them with the defaults afterwards keeps only its own entries.
fn route_fields(
    lists: &[ListField],
    defaults: &mut Fields,
    profile: &mut Fields,
    own: &BTreeSet<String>,
    own_entries: &mut BTreeMap<String, OwnEntries>,
    old: &Fields,
    new: &Fields,
) {
    for (field, new_value) in new {
        let old_value = old.get(field).unwrap_or(&Value::Null);
        if old_value == new_value || field == WORKFLOW_FIELD {
            continue; // the workflow is never routed: the flat one is a copy
        }
        let Some(key) = list_key(lists, field) else {
            let target = if own.contains(field) {
                &mut *profile
            } else {
                &mut *defaults
            };
            target.insert(field.clone(), new_value.clone());
            continue;
        };
        let held = own_entries.entry(field.clone()).or_default();
        let olds = entries(key, Some(old_value));
        let news = entries(key, Some(new_value));
        let mut default_list = entries(key, defaults.get(field));
        for (id, entry) in &news {
            match find(&olds, id) {
                Some(previous) if previous == entry => {}
                // A changed entry: the profile's own stays in the profile.
                Some(_) if held.own.contains(id) => {}
                Some(_) => upsert(&mut default_list, id, entry),
                // A new entry: its own again where the profile had
                // switched that id off, else one more of the defaults'.
                None if held.off.remove(id) => {
                    held.own.insert(id.clone());
                }
                None if held.own.contains(id) => {}
                None => upsert(&mut default_list, id, entry),
            }
        }
        for (id, _) in &olds {
            if find(&news, id).is_some() {
                continue;
            }
            if held.own.remove(id) {
                if find(&default_list, id).is_some() {
                    held.off.insert(id.clone());
                }
            } else {
                default_list.retain(|(entry_id, _)| entry_id != id);
            }
        }
        defaults.insert(field.clone(), assemble(key, default_list));
        profile.insert(field.clone(), new_value.clone());
    }
}

// ---- Profiles and defaults -----------------------------------------------

fn defaults_fields(settings: &AppSettings) -> Fields {
    to_fields(&profiles::default_values(settings))
}

/// The values in use: the profile in use's, or the defaults.
fn in_use_values(settings: &AppSettings) -> ProfileValues {
    settings
        .profiles
        .iter()
        .find(|profile| profile.id == settings.active_profile_id)
        .map(|profile| profile.values.clone())
        .unwrap_or_else(|| profiles::default_values(settings))
}

/// Recomputes `profile`'s effective values from `defaults` and tidies what
/// it holds as its own. Returns whether anything changed.
fn recompute(json: impl JsonConversion, profile: &mut Profile, defaults: &Fields) -> bool {
    let fields = to_fields_through(json, &profile.values);
    let before = (profile.own.clone(), profile.own_entries.clone());
    // A field that became a list since: its entries become own instead.
    let lists: Vec<String> = profile
        .own
        .iter()
        .filter(|field| list_key(LIST_FIELDS, field).is_some())
        .cloned()
        .collect();
    for field in lists {
        profile.own.remove(&field);
        if let (Some(key), Some(default)) = (list_key(LIST_FIELDS, &field), defaults.get(&field)) {
            let entries = compare_list(key, default, fields.get(&field).unwrap_or(&Value::Null));
            profile.own_entries.insert(field, entries);
        }
    }
    profile.own.retain(|field| defaults.contains_key(field));
    profile
        .own_entries
        .retain(|field, _| list_key(LIST_FIELDS, field).is_some() && defaults.contains_key(field));
    for (field, held) in profile.own_entries.iter_mut() {
        if let (Some(key), Some(default)) = (list_key(LIST_FIELDS, field), defaults.get(field)) {
            tidy_list(
                key,
                default,
                fields.get(field).unwrap_or(&Value::Null),
                held,
            );
        }
    }
    profile
        .own_entries
        .retain(|_, held| !held.is_empty() || !held.gone.is_empty());
    let mut changed = (profile.own.clone(), profile.own_entries.clone()) != before;
    let followed = own_keys::as_followed(profile, &fields, defaults);
    let effective = effective_fields(
        LIST_FIELDS,
        followed.as_ref().unwrap_or(defaults),
        &fields,
        &profile.own,
        &profile.own_entries,
    );
    if effective != fields {
        match from_fields_through(json, effective) {
            Ok(values) => {
                profile.values = values;
                changed = true;
            }
            Err(e) => log::warn!("Profile {}: values not recomputed: {e}", profile.id),
        }
    }
    changed
}

/// The one-time switch from the profile "Standard" to the defaults (P1).
/// Runs while `default_values` is `None` (a store from before them, or a
/// new installation); returns whether it changed anything.
///
/// "Standard"'s values (its latest, the flat ones, while it was in use)
/// become the defaults and it leaves the profiles; applications assigned to
/// it, if any, are dropped. Every other profile keeps its values: those
/// equal to the defaults become coupled, the others its own, lists entry by
/// entry. A profile that differs in nothing stays, fully coupled, with its
/// applications (open question 3, recommendation a). Without "Standard"
/// (deleted, or a store from before profiles) the values in use become the
/// defaults. Other strands' migrations of profile values run before this
/// one (`settings::apply_settings_migrations` runs before
/// `profiles::ensure_profiles`).
pub fn migrate_to_defaults(settings: &mut AppSettings) -> bool {
    if settings.default_values.is_some() {
        return false;
    }
    let flat = ProfileValues::from_settings(settings);
    let in_use = settings.active_profile_id.clone();
    let standard = settings
        .profiles
        .iter()
        .position(|profile| profile.id == DEFAULT_PROFILE_ID)
        .map(|index| settings.profiles.remove(index));
    let defaults = match standard {
        Some(standard) => {
            if !standard.apps.is_empty() {
                log::info!(
                    "The defaults take no applications; dropped from \"Standard\": {}",
                    standard.apps.join(", ")
                );
            }
            if in_use == DEFAULT_PROFILE_ID {
                flat.clone()
            } else {
                standard.values
            }
        }
        None => flat.clone(),
    };
    for profile in settings.profiles.iter_mut() {
        if profile.id == in_use {
            // The flat fields hold its latest values.
            profile.values = flat.clone();
        }
        couple_equal(profile, &defaults);
    }
    if !settings.profiles.iter().any(|profile| profile.id == in_use) {
        settings.active_profile_id = DEFAULT_PROFILE_ID.to_string();
    }
    log::info!(
        "Profiles: the defaults hold what \"Standard\" held; own values per profile: {}",
        settings
            .profiles
            .iter()
            .map(|profile| format!("{} {}", profile.id, own_count(profile)))
            .collect::<Vec<_>>()
            .join(", ")
    );
    settings.default_values = Some(defaults);
    propagate(settings);
    true
}

/// Contract V5 for the defaults: a value the stored defaults lack (a field
/// added since they were stored) gets the flat value it had, as a stored
/// profile does (`profiles::fill_missing_values_from_flat`): every field
/// added so far was a setting for everything before. `raw` is the stored
/// settings as JSON. Returns whether one was missing.
pub fn fill_missing_defaults_from_flat(
    settings: &mut AppSettings,
    raw: &serde_json::Value,
) -> bool {
    let Some(stored) = raw
        .get("default_values")
        .and_then(|values| values.as_object())
    else {
        return false;
    };
    let flat = ProfileValues::from_settings(settings);
    match settings.default_values.as_mut() {
        Some(defaults) => profiles::fill_missing_values(defaults, stored, &flat),
        None => false,
    }
}

/// Couples the fields and entries of `profile` that equal `defaults` and
/// makes the others its own (the switch and an import, P1).
pub fn couple_equal(profile: &mut Profile, defaults: &ProfileValues) {
    let (own, own_entries) = compare_fields(
        LIST_FIELDS,
        &to_fields(defaults),
        &to_fields(&profile.values),
    );
    profile.own = own;
    profile.own_entries = own_entries;
}

/// Makes `field` of `profile` its own where it now differs from `defaults`
/// (a list entry by entry, adding to what it held), so that [`propagate`]
/// keeps it; for a migration that changed the profile's values and the
/// defaults by different rules (`end_keys::migrate`). Returns whether
/// anything changed.
pub fn own_where_different(profile: &mut Profile, defaults: &ProfileValues, field: &str) -> bool {
    let defaults = to_fields(defaults);
    let mine = to_fields(&profile.values);
    let (Some(default), Some(value)) = (defaults.get(field), mine.get(field)) else {
        return false;
    };
    match list_key(LIST_FIELDS, field) {
        Some(key) => {
            let found = compare_list(key, default, value);
            let held = profile.own_entries.entry(field.to_string()).or_default();
            let before = held.clone();
            held.own.extend(found.own);
            held.off.extend(found.off);
            let changed = *held != before;
            if held.is_empty() && held.gone.is_empty() {
                profile.own_entries.remove(field);
            }
            changed
        }
        None => default != value && profile.own.insert(field.to_string()),
    }
}

/// Copies the defaults into every profile's coupled fields and entries and
/// the values in use into the flat fields. Returns whether anything changed.
pub fn propagate(settings: &mut AppSettings) -> bool {
    propagate_through(Serde, settings)
}

/// [`propagate`] with the values converted through `json`.
pub(crate) fn propagate_through(json: impl JsonConversion, settings: &mut AppSettings) -> bool {
    let defaults = to_fields_through(json, &profiles::default_values(settings));
    let mut changed = false;
    for profile in settings.profiles.iter_mut() {
        if recompute(json, profile, &defaults) {
            changed = true;
        }
    }
    let in_use = crate::workflow::stored::followed_as_stored(settings, in_use_values(settings));
    if ProfileValues::from_settings(settings) != in_use {
        in_use.apply_to(settings);
        changed = true;
    }
    changed
}

/// The old write paths: sends every flat field that differs from what is in
/// use where its value came from (rule in the module comment), then
/// [`propagate`]s. Returns whether anything changed.
pub fn route_flat(settings: &mut AppSettings) -> bool {
    route_flat_through(Serde, settings)
}

/// [`route_flat`] with the values converted through `json`.
pub(crate) fn route_flat_through(json: impl JsonConversion, settings: &mut AppSettings) -> bool {
    let mut flat = ProfileValues::from_settings(settings);
    flat.workflow = in_use_values(settings).workflow; // a copy only (workflow::stored)
    let in_use = settings.active_profile_id.clone();
    let routed = route_through(json, settings, &in_use, &flat);
    propagate_through(json, settings) || routed
}

/// [`route_flat`] for profile `id` (or the defaults) instead of what is in
/// use: `values` are its values after a change through an old write path.
pub fn route(settings: &mut AppSettings, id: &str, values: &ProfileValues) -> bool {
    route_through(Serde, settings, id, values)
}

fn route_through(
    json: impl JsonConversion,
    settings: &mut AppSettings,
    id: &str,
    values: &ProfileValues,
) -> bool {
    if id == DEFAULT_PROFILE_ID {
        if settings.default_values.as_ref() == Some(values) {
            return false;
        }
        settings.default_values = Some(values.clone());
        propagate_through(json, settings);
        return true;
    }
    let Some(index) = settings
        .profiles
        .iter()
        .position(|profile| profile.id == id)
    else {
        log::warn!("A change for profile {id}, which doesn't exist, is dropped");
        return false;
    };
    let old = to_fields_through(json, &settings.profiles[index].values);
    let new = to_fields_through(json, values);
    if old == new {
        return false;
    }
    let mut defaults = to_fields_through(json, &profiles::default_values(settings));
    let profile = &mut settings.profiles[index];
    let mut fields = old.clone();
    route_fields(
        LIST_FIELDS,
        &mut defaults,
        &mut fields,
        &profile.own,
        &mut profile.own_entries,
        &old,
        &new,
    );
    match (
        from_fields_through(json, defaults),
        from_fields_through(json, fields),
    ) {
        (Ok(defaults), Ok(values)) => {
            settings.default_values = Some(defaults);
            settings.profiles[index].values = values;
        }
        (Err(e), _) | (_, Err(e)) => {
            log::warn!("A change for profile {id} is dropped: {e}");
            return false;
        }
    }
    propagate_through(json, settings);
    true
}

// ---- Commands with a target ----------------------------------------------

/// The index of profile `id`; the defaults are no profile.
fn index_of(settings: &AppSettings, id: &str) -> Result<usize, String> {
    if id == DEFAULT_PROFILE_ID {
        return Err("The defaults are no profile".to_string());
    }
    settings
        .profiles
        .iter()
        .position(|profile| profile.id == id)
        .ok_or_else(|| format!("Profile '{id}' not found"))
}

/// Runs `change` on a copy of `settings` and keeps it, propagated, only
/// when it succeeds and every layer can still end a recording
/// (`end_keys::check_layers`) and start one (`start_keys::check_layers`)
/// and keeps its instruction and end shortcuts apart
/// (`instruction_keys::check_layers`):
/// removing an entry of the defaults that a profile follows alone counts
/// too, as does a profile switching one off.
fn commit<T>(
    settings: &mut AppSettings,
    change: impl FnOnce(&mut AppSettings) -> Result<T, String>,
) -> Result<T, String> {
    let mut next = settings.clone();
    let out = change(&mut next)?;
    own_keys::take_new(settings, &mut next)?;
    propagate(&mut next);
    crate::end_keys::check_layers(settings, &next)?;
    crate::start_keys::check_layers(settings, &next)?;
    crate::instruction_keys::check_layers(settings, &next)?;
    crate::workflow::stored::bindings_beside_workflows(settings, &next)?;
    *settings = next;
    Ok(out)
}

/// Checks and normalizes `field` of `values` after a change (`entry`: the
/// one entry that changed), as the field's own change command does. Other
/// strands add their fields' checks here. The whole app's shortcuts
/// (`app_keys`) are no layer's: a change of one here is refused
/// (`app-key:<id>`), and the layer's shortcuts are checked against them
/// as against its own.
fn validate(
    settings: &AppSettings,
    values: &mut ProfileValues,
    field: &str,
    entry: Option<&str>,
) -> Result<(), String> {
    if field == "bindings" {
        let id = match entry {
            Some(id) => crate::app_keys::is_app_binding(id).then_some(id),
            None => values
                .bindings
                .keys()
                .map(String::as_str)
                .find(|id| crate::app_keys::is_app_binding(id)),
        };
        if let Some(id) = id {
            return Err(format!("app-key:{id}"));
        }
    }
    let lent = crate::app_keys::lend(values, settings);
    let checked = validate_layer(settings, values, field, entry);
    crate::app_keys::take_back(values, lent);
    checked
}

/// [`validate`] with the whole app's shortcuts lent to `values`.
fn validate_layer(
    settings: &AppSettings,
    values: &mut ProfileValues,
    field: &str,
    entry: Option<&str>,
) -> Result<(), String> {
    // The providers are profile values too: the ones of the changed layer.
    let providers: Vec<String> = values
        .post_process_providers
        .iter()
        .map(|provider| provider.id.clone())
        .collect();
    let provider = |id: &str| {
        if providers.iter().any(|known| known == id) {
            Ok(())
        } else {
            Err(format!("Provider '{id}' not found"))
        }
    };
    match field {
        "post_process_provider_id" => provider(&values.post_process_provider_id),
        "post_process_models" | "post_process_efforts" | "post_process_api_keys" => {
            let keys: Vec<String> = match field {
                "post_process_models" => values.post_process_models.keys().cloned().collect(),
                "post_process_efforts" => values.post_process_efforts.keys().cloned().collect(),
                _ => values.post_process_api_keys.keys().cloned().collect(),
            };
            match entry {
                Some(id) => provider(id),
                None => keys.iter().try_for_each(|id| provider(id)),
            }
        }
        "language_detection_window_secs" => {
            let (min, max) = settings::LANGUAGE_DETECTION_WINDOW_SECS.into_inner();
            values.language_detection_window_secs =
                values.language_detection_window_secs.clamp(min, max);
            Ok(())
        }
        "active_word_list_id" => match &values.active_word_list_id {
            Some(id) if !values.word_lists.iter().any(|list| &list.id == id) => {
                Err(format!("Word list '{id}' not found"))
            }
            _ => Ok(()),
        },
        // Strand D and 2026-11-26, as their change commands check them: the
        // end, start and hold shortcuts, each key combination valid here,
        // taken by no other shortcut and overlapping no entry of another of
        // the three lists but by exactly its combination, "Append" in this
        // system's key names.
        "end_keys" => crate::end_keys::check_end_keys(values, settings.keyboard_implementation),
        "start_keys" => {
            crate::start_keys::check_start_keys(values, settings.keyboard_implementation)
        }
        "hold_keys" => crate::start_keys::check_hold_keys(values, settings.keyboard_implementation),
        "instruction_keys" => crate::instruction_keys::check_instruction_keys(
            values,
            settings.keyboard_implementation,
        ),
        // A shortcut: valid here and taken by no other one of the layer.
        "bindings" => {
            let ids: Vec<String> = match entry {
                Some(id) => vec![id.to_string()],
                None => values.bindings.keys().cloned().collect(),
            };
            for id in ids {
                let Some(binding) = values.bindings.get(&id) else {
                    continue;
                };
                let shortcut = binding.current_binding.trim();
                if shortcut.is_empty() {
                    continue;
                }
                settings.keyboard_implementation.check_shortcut(shortcut)?;
                let mut others = values.bindings.clone();
                others.remove(&id);
                crate::end_keys::check_against_bindings(shortcut, &others)?;
                crate::start_keys::check_binding_against_keys(shortcut, values)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Sets `field` in `scope` to `value`. In a profile this makes it the
/// profile's own (P7.3); a list's changed and added entries become its own,
/// removed entries of the defaults are switched off.
pub fn set_value(
    settings: &mut AppSettings,
    scope: &Scope,
    field: &str,
    value: Value,
) -> Result<(), String> {
    let key = check_field(field)?;
    commit(settings, |s| match scope {
        Scope::Defaults => together::set_in_defaults(s, &[(field, value)]),
        Scope::Profile { id } => {
            let index = index_of(s, id)?;
            let defaults = defaults_fields(s);
            let mut fields = to_fields(&s.profiles[index].values);
            let old = fields.get(field).cloned();
            fields.insert(field.to_string(), value);
            let mut values = from_fields(fields)?;
            validate(s, &mut values, field, None)?;
            let new = to_fields(&values).get(field).cloned();
            let profile = &mut s.profiles[index];
            match key {
                None => {
                    profile.own.insert(field.to_string());
                }
                Some(key) => {
                    let olds = entries(key, old.as_ref());
                    let news = entries(key, new.as_ref());
                    let default_list = entries(key, defaults.get(field));
                    let held = profile.own_entries.entry(field.to_string()).or_default();
                    for (id, entry) in &news {
                        if find(&olds, id) != Some(entry) {
                            held.own.insert(id.clone());
                            held.off.remove(id);
                        }
                    }
                    for (id, _) in &olds {
                        if find(&news, id).is_none() {
                            held.own.remove(id);
                            if find(&default_list, id).is_some() {
                                held.off.insert(id.clone());
                            }
                        }
                    }
                }
            }
            profile.values = values;
            Ok(())
        }
    })
}

/// Holds `field` in profile `id` as its own without changing it (P4); a
/// list's entries all become its own, the defaults' missing ones off.
pub fn hold_value(settings: &mut AppSettings, id: &str, field: &str) -> Result<(), String> {
    let key = check_field(field)?;
    commit(settings, |s| {
        let index = index_of(s, id)?;
        let defaults = defaults_fields(s);
        let profile = &mut s.profiles[index];
        match key {
            None => {
                profile.own.insert(field.to_string());
            }
            Some(key) => {
                let fields = to_fields(&profile.values);
                let mine = entries(key, fields.get(field));
                let default_list = entries(key, defaults.get(field));
                profile.own_entries.insert(
                    field.to_string(),
                    OwnEntries {
                        own: mine.iter().map(|(id, _)| id.clone()).collect(),
                        off: default_list
                            .iter()
                            .filter(|(id, _)| find(&mine, id).is_none())
                            .map(|(id, _)| id.clone())
                            .collect(),
                        gone: BTreeSet::new(),
                    },
                );
            }
        }
        let scope = Scope::Profile { id: id.to_string() };
        crate::server_model_choice::kept_by_person(s, &scope, field);
        Ok(())
    })
}

/// "Change the default instead" (P7.3): the default takes profile `id`'s
/// value of `field`, and the profile is coupled to it again.
pub fn adopt_as_default(settings: &mut AppSettings, id: &str, field: &str) -> Result<(), String> {
    check_field(field)?;
    commit(settings, |s| {
        let index = index_of(s, id)?;
        let value = to_fields(&s.profiles[index].values)
            .get(field)
            .cloned()
            .unwrap_or(Value::Null);
        let mut defaults = defaults_fields(s);
        defaults.insert(field.to_string(), value);
        s.default_values = Some(from_fields(defaults)?);
        let profile = &mut s.profiles[index];
        profile.own.remove(field);
        profile.own_entries.remove(field);
        crate::server_model_choice::kept_by_person(s, &Scope::Defaults, field);
        Ok(())
    })
}

/// The list field `field`, or an error for a plain value.
fn list_field(field: &str) -> Result<EntryKey, String> {
    check_field(field)?.ok_or_else(|| format!("'{field}' has no entries"))
}

/// Sets entry `entry_id` of list `field` in `scope` to `entry`, adding it
/// when there is none; in a profile the entry becomes its own.
pub fn set_entry(
    settings: &mut AppSettings,
    scope: &Scope,
    field: &str,
    entry_id: &str,
    entry: Value,
) -> Result<(), String> {
    let key = list_field(field)?;
    let mut entry = entry;
    if let EntryKey::Property(name) = key {
        let object = entry
            .as_object_mut()
            .ok_or_else(|| format!("An entry of '{field}' is an object"))?;
        match object.get(name) {
            None => {
                object.insert(name.to_string(), Value::String(entry_id.to_string()));
            }
            Some(Value::String(id)) if id == entry_id => {}
            Some(_) => return Err(format!("The entry's {name} isn't '{entry_id}'")),
        }
    }
    let with_entry = |fields: &mut Fields| {
        let mut list = entries(key, fields.get(field));
        upsert(&mut list, entry_id, &entry);
        fields.insert(field.to_string(), assemble(key, list));
    };
    // A new model drops an effort it is known not to take (strand E2).
    let model_changes = field == EFFORT_FOLLOWS;
    commit(settings, |s| match scope {
        Scope::Defaults => {
            let mut fields = defaults_fields(s);
            with_entry(&mut fields);
            let mut values = from_fields(fields)?;
            validate(s, &mut values, field, Some(entry_id))?;
            if model_changes && effort_unsupported(&values, entry_id, s) {
                values.post_process_efforts.remove(entry_id);
            }
            s.default_values = Some(values);
            Ok(())
        }
        Scope::Profile { id } => {
            let index = index_of(s, id)?;
            let effort_in_defaults = profiles::default_values(s)
                .post_process_efforts
                .contains_key(entry_id);
            let mut fields = to_fields(&s.profiles[index].values);
            with_entry(&mut fields);
            let mut values = from_fields(fields)?;
            validate(s, &mut values, field, Some(entry_id))?;
            let drop_effort = model_changes && effort_unsupported(&values, entry_id, s);
            if drop_effort {
                values.post_process_efforts.remove(entry_id);
            }
            let profile = &mut s.profiles[index];
            profile.values = values;
            let held = profile.own_entries.entry(field.to_string()).or_default();
            held.own.insert(entry_id.to_string());
            held.off.remove(entry_id);
            if drop_effort {
                // Its own effort goes; one it followed is switched off.
                let efforts = profile
                    .own_entries
                    .entry("post_process_efforts".to_string())
                    .or_default();
                efforts.own.remove(entry_id);
                if effort_in_defaults {
                    efforts.off.insert(entry_id.to_string());
                }
            }
            Ok(())
        }
    })
}

/// The list field whose change can make an effort unknown to the new model
/// (the model per provider).
const EFFORT_FOLLOWS: &str = "post_process_models";

/// Whether `values` (a layer's: the defaults' or a profile's) hold an effort
/// for provider `provider_id` that its model there is known not to take, as
/// `post_process_effort::drop_if_unsupported` decides for the values in use,
/// by what `from`, the settings changed, carry of the providers' word.
fn effort_unsupported(values: &ProfileValues, provider_id: &str, from: &AppSettings) -> bool {
    let mut layer = AppSettings::default();
    values.apply_to(&mut layer);
    layer.effort_memory = from.effort_memory.clone();
    crate::post_process_effort::drop_if_unsupported(&mut layer, provider_id)
}

/// Removes entry `entry_id` of list `field` in `scope`: from the defaults
/// (and every profile that follows them in it), or from a profile, where
/// one of the defaults' entries is switched off.
pub fn remove_entry(
    settings: &mut AppSettings,
    scope: &Scope,
    field: &str,
    entry_id: &str,
) -> Result<(), String> {
    let key = list_field(field)?;
    let without = |fields: &mut Fields| -> Result<(), String> {
        let mut list = entries(key, fields.get(field));
        if find(&list, entry_id).is_none() {
            return Err(format!("No entry '{entry_id}' in '{field}'"));
        }
        list.retain(|(id, _)| id != entry_id);
        fields.insert(field.to_string(), assemble(key, list));
        Ok(())
    };
    commit(settings, |s| match scope {
        Scope::Defaults => {
            let mut fields = defaults_fields(s);
            without(&mut fields)?;
            s.default_values = Some(from_fields(fields)?);
            Ok(())
        }
        Scope::Profile { id } => {
            let index = index_of(s, id)?;
            let in_defaults =
                find(&entries(key, defaults_fields(s).get(field)), entry_id).is_some();
            let mut fields = to_fields(&s.profiles[index].values);
            without(&mut fields)?;
            let profile = &mut s.profiles[index];
            profile.values = from_fields(fields)?;
            let held = profile.own_entries.entry(field.to_string()).or_default();
            held.own.remove(entry_id);
            if in_defaults {
                held.off.insert(entry_id.to_string());
            }
            Ok(())
        }
    })
}

/// Couples entry `entry_id` of list `field` in profile `id` to the defaults
/// again: a changed or switched-off entry follows them, an added one goes.
pub fn reset_entry(
    settings: &mut AppSettings,
    id: &str,
    field: &str,
    entry_id: &str,
) -> Result<(), String> {
    list_field(field)?;
    commit(settings, |s| {
        let index = index_of(s, id)?;
        if let Some(held) = s.profiles[index].own_entries.get_mut(field) {
            held.own.remove(entry_id);
            held.off.remove(entry_id);
            held.gone.remove(entry_id);
        }
        Ok(())
    })
}

mod in_file;
mod own_keys;
mod reset;
pub mod taken_back;
mod together;
pub use in_file::HeldOwn;
pub use reset::{reset_or_name, reset_profile, reset_values, ResetRefused, ResetValue};
pub use together::{set_default_values, set_profile_values};

#[cfg(test)]
mod tests;

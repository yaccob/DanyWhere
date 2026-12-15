//! Salvaging a stored settings value that doesn't deserialize as a whole
//! (`migrations::loaded_with`), e.g. one with a value a newer version wrote
//! before the person went back to this one.
//!
//! Everything a stored value holds that this version can read stays; what
//! it can't read costs itself and nothing else:
//!
//! - the settings' fields and a profile's values one by one; lists and maps
//!   entry by entry, in their order; an object's fields (as
//!   `dictation_context`'s) one by one, and the lists among them entry by
//!   entry. A container that has entries and keeps none falls back as a
//!   whole. Found through the types: each part is judged by deserializing it
//!   alone in its place ([`Judge`]), so a new field needs no code here;
//! - an entry of a list or a map (a shortcut, a provider, a prompt, an entry
//!   of the prompt order) is kept whole or not at all, since half of it could
//!   do something else than the person set. A word list is the exception: its
//!   words go one by one, and it goes as a whole only without a readable id;
//! - a value of the settings that can't be read takes the factory's; one of
//!   the defaults (`default_values`) too, and they never become `None` for
//!   it; one of a profile follows the person's defaults again
//!   ([`profile`]); a profile without a readable id of its own goes.
//!
//! Each thing dropped is logged once by its place
//! (`profiles[2].values.sound_theme`), never with its value: a value may be
//! a key or a person's text, and so may a serde error's text, which quotes it.
//!
//! The salvage also gives the stored value as it kept it ([`Salvaged::json`]),
//! which the migrations read instead of the stored one: a value it dropped
//! holds what it was replaced with there, so that none of them takes it for
//! a missing one or brings it back.

use serde_json::{Map, Value};

use super::*;
use crate::profile_layers::OwnEntries;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};

/// What a salvage made of a stored value.
pub(super) struct Salvaged {
    /// The settings: what was kept; the factory's value for what couldn't
    /// be read, and for what wasn't stored what a readable store gets.
    pub settings: AppSettings,
    /// The stored value as kept: every part that could be read as stored,
    /// what replaced a part that couldn't, and nothing for what wasn't
    /// stored.
    pub json: Value,
}

/// Rebuilds the settings from `stored`, which failed to deserialize as a
/// whole (module comment).
pub(super) fn salvage(facts: &SystemFacts, stored: &Value) -> Salvaged {
    let factory_settings = get_default_settings_for(facts);
    let Some(stored_map) = stored.as_object() else {
        warn!("Stored settings are not a JSON object; falling back to defaults");
        return Salvaged {
            json: Value::Object(Map::new()),
            settings: factory_settings,
        };
    };
    let factory = to_object(&factory_settings);
    let settings_judge = Judge::new("", |doc| serde_json::from_value::<AppSettings>(doc).is_ok());

    // The settings' own fields first, the defaults with them; the profiles
    // need both.
    let mut kept = Map::new();
    for (key, value) in stored_map {
        match key.as_str() {
            "profiles" => continue,
            "default_values" if value.is_object() || value.is_null() => {
                let defaults = match value {
                    Value::Object(values) => {
                        let factory_values =
                            to_object(&ProfileValues::from_settings(&factory_settings));
                        Value::Object(salvage_values("default_values", values, &factory_values).0)
                    }
                    _ => Value::Null,
                };
                kept.insert(key.clone(), defaults);
            }
            "default_values" => {
                // `None` would start the migration of a store from before
                // the defaults: none of them could be read, so all are
                // filled in as missing (`fill_missing_defaults_from_flat`).
                dropped(key);
                kept.insert(key.clone(), Value::Object(Map::new()));
            }
            _ => match settings_judge.salvage(&[Seg::Key(key)], value, Depth::Field) {
                Some(value) => {
                    kept.insert(key.clone(), value);
                }
                None => {
                    dropped(key);
                    if let Some(value) = factory.get(key) {
                        kept.insert(key.clone(), value.clone());
                    }
                }
            },
        }
    }
    if let Some(profiles) = stored_map.get("profiles") {
        let without_profiles = assemble(&kept).unwrap_or_else(|| factory_settings.clone());
        kept.insert(
            "profiles".into(),
            salvage_profiles(profiles, &kept, &without_profiles),
        );
    }

    let settings = assemble(&kept).unwrap_or_else(|| {
        warn!("Failed to reassemble salvaged settings; falling back to defaults");
        factory_settings
    });
    Salvaged {
        settings,
        json: Value::Object(kept),
    }
}

fn dropped(place: &str) {
    warn!("Dropping invalid settings value '{place}'");
}

/// `kept`, a container that had `stored` entries, unless it lost them all;
/// logs the places `gone` of those it lost when it keeps others.
fn kept_any(kept: Value, stored: usize, gone: Vec<String>) -> Option<Value> {
    if stored > 0 && gone.len() == stored {
        return None;
    }
    for place in gone {
        dropped(&place);
    }
    Some(kept)
}

fn to_object<T: serde::Serialize>(value: &T) -> Map<String, Value> {
    match serde_json::to_value(value) {
        Ok(Value::Object(map)) => map,
        // Plain data always serializes to an object.
        _ => Map::new(),
    }
}

/// The settings `kept` holds, read as a readable store is: a field not
/// stored takes its default as it would there.
fn assemble(kept: &Map<String, Value>) -> Option<AppSettings> {
    serde_json::from_value(Value::Object(kept.clone())).ok()
}

// ---- Judging a part alone ------------------------------------------------

/// A step from a value into one of its parts.
#[derive(Clone, Copy)]
enum Seg<'a> {
    /// A field of an object or an entry of a map.
    Key(&'a str),
    /// An entry of a list, by its position in the stored list.
    Item(usize),
}

/// How far a salvage goes into a value.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Depth {
    /// A field of the settings or of a profile's values: a list entry by
    /// entry, an object (a map or a struct) member by member.
    Field,
    /// A member of such an object: a list entry by entry, an object (a map
    /// entry such as a shortcut) whole.
    Member,
}

/// Whether a part, put alone into an otherwise empty document at its
/// place, deserializes as the root type: every field of the settings and
/// of a profile's values has a default, so this judges the part by its
/// own type without knowing it.
struct Judge {
    /// The place of the root, for the log (`profiles[2].values`).
    root: String,
    reads: fn(Value) -> bool,
}

impl Judge {
    fn new(root: &str, reads: fn(Value) -> bool) -> Self {
        Self {
            root: root.to_string(),
            reads,
        }
    }

    fn reads_at(&self, path: &[Seg], value: &Value) -> bool {
        let doc = path
            .iter()
            .rev()
            .fold(value.clone(), |inner, seg| match seg {
                Seg::Key(key) => {
                    let mut map = Map::new();
                    map.insert(key.to_string(), inner);
                    Value::Object(map)
                }
                Seg::Item(_) => Value::Array(vec![inner]),
            });
        (self.reads)(doc)
    }

    fn place(&self, path: &[Seg]) -> String {
        let mut place = self.root.clone();
        for seg in path {
            match seg {
                Seg::Key(key) if place.is_empty() => place.push_str(key),
                Seg::Key(key) => {
                    place.push('.');
                    place.push_str(key);
                }
                Seg::Item(index) => place.push_str(&format!("[{index}]")),
            }
        }
        place
    }

    /// What of `value` at `path` can be read; `None`: nothing. Logs each
    /// part dropped inside it; the caller logs `value` itself.
    fn salvage(&self, path: &[Seg], value: &Value, depth: Depth) -> Option<Value> {
        if self.reads_at(path, value) {
            return Some(value.clone());
        }
        let kept = match (value, depth) {
            (Value::Array(items), _) => self.salvage_items(path, items)?,
            (Value::Object(members), Depth::Field) => self.salvage_members(path, members)?,
            _ => return None,
        };
        self.reads_at(path, &kept).then_some(kept)
    }

    /// The entries of `items` that can be read; `None` when it has some
    /// and none can. A dropped entry is logged only when others stay; else
    /// the caller logs the list.
    fn salvage_items(&self, path: &[Seg], items: &[Value]) -> Option<Value> {
        let mut kept = Vec::new();
        let mut gone = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let mut at = path.to_vec();
            at.push(Seg::Item(index));
            if self.reads_at(&at, item) {
                kept.push(item.clone());
            } else if let Some(list) = self.word_list(&at, item) {
                kept.push(list);
            } else {
                gone.push(self.place(&at));
            }
        }
        kept_any(Value::Array(kept), items.len(), gone)
    }

    /// The members of `members` that can be read, each as far as it can;
    /// `None` when it has some and none can.
    fn salvage_members(&self, path: &[Seg], members: &Map<String, Value>) -> Option<Value> {
        let mut kept = Map::new();
        let mut gone = Vec::new();
        for (key, member) in members {
            let mut at = path.to_vec();
            at.push(Seg::Key(key));
            match self.salvage(&at, member, Depth::Member) {
                Some(member) => {
                    kept.insert(key.clone(), member);
                }
                None => gone.push(self.place(&at)),
            }
        }
        kept_any(Value::Object(kept), members.len(), gone)
    }

    /// A word list (an entry of `word_lists`) that can't be read whole,
    /// without the words that can't be read, as long as its id can be.
    fn word_list(&self, at: &[Seg], item: &Value) -> Option<Value> {
        let [.., Seg::Key("word_lists"), Seg::Item(_)] = at else {
            return None;
        };
        let list = item.as_object()?;
        if !list
            .get("id")
            .and_then(Value::as_str)
            .is_some_and(|id| !id.is_empty())
        {
            return None;
        }
        let mut list = list.clone();
        if let Some(Value::Array(words)) = list.get("words") {
            let mut kept = Vec::new();
            for (index, word) in words.iter().enumerate() {
                if word.is_string() {
                    kept.push(word.clone());
                } else {
                    let mut place = at.to_vec();
                    place.push(Seg::Key("words"));
                    place.push(Seg::Item(index));
                    dropped(&self.place(&place));
                }
            }
            list.insert("words".into(), Value::Array(kept));
        }
        let list = Value::Object(list);
        self.reads_at(at, &list).then_some(list)
    }
}

// ---- A profile's values and the defaults ---------------------------------

/// `stored` values (of a profile or the defaults at `root`) without what
/// can't be read, which takes its value from `fallback`; and the names of
/// the values that fell back as a whole.
fn salvage_values(
    root: &str,
    stored: &Map<String, Value>,
    fallback: &Map<String, Value>,
) -> (Map<String, Value>, Vec<String>) {
    let judge = Judge::new(root, |doc| {
        serde_json::from_value::<ProfileValues>(doc).is_ok()
    });
    let mut kept = Map::new();
    let mut fell_back = Vec::new();
    for (name, value) in stored {
        match judge.salvage(&[Seg::Key(name)], value, Depth::Field) {
            Some(value) => {
                kept.insert(name.clone(), value);
            }
            None => {
                dropped(&judge.place(&[Seg::Key(name)]));
                // Present, so no migration takes it for one missing.
                if let Some(value) = fallback.get(name) {
                    kept.insert(name.clone(), value.clone());
                }
                fell_back.push(name.clone());
            }
        }
    }
    (kept, fell_back)
}

/// The person's defaults as a profile's unreadable value follows them:
/// the stored defaults as kept, a value they lack as the migration fills it
/// in (the flat one, `fill_missing_defaults_from_flat`); in a store from
/// before them what `profiles::default_values` takes for them, the profile
/// "Standard" while another is in use, else the flat values.
fn persons_defaults(
    kept: &Map<String, Value>,
    stored_profiles: &[Value],
    settings: &AppSettings,
) -> Map<String, Value> {
    let flat = to_object(&ProfileValues::from_settings(settings));
    let own = match kept.get("default_values") {
        Some(Value::Object(defaults)) => defaults.clone(),
        _ => {
            let standard = stored_profiles.iter().find(|profile| {
                profile.get("id").and_then(Value::as_str) == Some(DEFAULT_PROFILE_ID)
            });
            match standard
                .and_then(|profile| profile.get("values"))
                .and_then(Value::as_object)
            {
                Some(values) if settings.active_profile_id != DEFAULT_PROFILE_ID => {
                    // Its unreadable values are logged with the profile.
                    let judge = Judge::new("", |doc| {
                        serde_json::from_value::<ProfileValues>(doc).is_ok()
                    });
                    values
                        .iter()
                        .filter(|(name, value)| judge.reads_at(&[Seg::Key(name)], value))
                        .map(|(name, value)| (name.clone(), value.clone()))
                        .collect()
                }
                _ => Map::new(),
            }
        }
    };
    let mut defaults = flat;
    for (name, value) in own {
        if defaults.contains_key(&name) {
            defaults.insert(name, value);
        }
    }
    defaults
}

// ---- Profiles ------------------------------------------------------------

/// The stored `profiles` without those that can't be told apart and
/// without what can't be read of the others.
fn salvage_profiles(stored: &Value, kept: &Map<String, Value>, settings: &AppSettings) -> Value {
    let Value::Array(stored) = stored else {
        dropped("profiles");
        return Value::Array(Vec::new());
    };
    let defaults = persons_defaults(kept, stored, settings);
    let mut ids = std::collections::HashSet::new();
    let mut profiles = Vec::new();
    for (index, profile) in stored.iter().enumerate() {
        let root = format!("profiles[{index}]");
        let id = profile
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty());
        let Some(id) = id.filter(|id| ids.insert(id.to_string())) else {
            dropped(&root);
            continue;
        };
        if serde_json::from_value::<crate::profiles::Profile>(profile.clone()).is_ok() {
            profiles.push(profile.clone());
            continue;
        }
        match self::profile(&root, id, profile, &defaults) {
            Some(profile) => profiles.push(profile),
            None => dropped(&root),
        }
    }
    Value::Array(profiles)
}

/// Profile `id` at `root` (its place, for the log) without what can't be
/// read: a value that can't be read follows the person's `defaults` again,
/// so it takes their value and leaves `own` (and, for a list, `own_entries`).
fn profile(root: &str, id: &str, stored: &Value, defaults: &Map<String, Value>) -> Option<Value> {
    let mut profile = stored.as_object()?.clone();
    if !profile.get("name").is_some_and(Value::is_string) {
        dropped(&format!("{root}.name"));
        profile.insert("name".into(), Value::String(id.to_string()));
    }
    let fell_back = match profile.get("values") {
        Some(Value::Object(values)) => {
            let (values, fell_back) = salvage_values(&format!("{root}.values"), values, defaults);
            profile.insert("values".into(), Value::Object(values));
            Some(fell_back)
        }
        _ => {
            // No value can be read: the profile follows the defaults in all.
            dropped(&format!("{root}.values"));
            profile.insert("values".into(), Value::Object(defaults.clone()));
            None
        }
    };
    let strings = |value: &Value| serde_json::from_value::<String>(value.clone()).is_ok();
    let own_entries = |value: &Value| serde_json::from_value::<OwnEntries>(value.clone()).is_ok();
    let apps = items(&format!("{root}.apps"), profile.get("apps"), strings);
    profile.insert("apps".into(), apps);
    let mut own = items(&format!("{root}.own"), profile.get("own"), strings);
    let mut entries = members(
        &format!("{root}.own_entries"),
        profile.get("own_entries"),
        own_entries,
    );
    match fell_back {
        Some(names) => {
            if let (Value::Array(own), Value::Object(entries)) = (&mut own, &mut entries) {
                own.retain(|name| !names.iter().any(|fell| name == fell));
                for name in &names {
                    entries.remove(name);
                }
            }
        }
        None => {
            own = Value::Array(Vec::new());
            entries = Value::Object(Map::new());
        }
    }
    profile.insert("own".into(), own);
    profile.insert("own_entries".into(), entries);
    let profile = Value::Object(profile);
    serde_json::from_value::<crate::profiles::Profile>(profile.clone())
        .is_ok()
        .then_some(profile)
}

/// The entries of the list `value` at `place` that `reads`; an empty list
/// for what isn't one.
fn items(place: &str, value: Option<&Value>, reads: impl Fn(&Value) -> bool) -> Value {
    match value {
        None => Value::Array(Vec::new()),
        Some(Value::Array(items)) => Value::Array(
            items
                .iter()
                .enumerate()
                .filter(|(index, item)| {
                    let keep = reads(item);
                    if !keep {
                        dropped(&format!("{place}[{index}]"));
                    }
                    keep
                })
                .map(|(_, item)| item.clone())
                .collect(),
        ),
        Some(_) => {
            dropped(place);
            Value::Array(Vec::new())
        }
    }
}

/// The entries of the map `value` at `place` that `reads`; an empty map
/// for what isn't one.
fn members(place: &str, value: Option<&Value>, reads: impl Fn(&Value) -> bool) -> Value {
    match value {
        None => Value::Object(Map::new()),
        Some(Value::Object(map)) => Value::Object(
            map.iter()
                .filter(|(key, entry)| {
                    let keep = reads(entry);
                    if !keep {
                        dropped(&format!("{place}.{key}"));
                    }
                    keep
                })
                .map(|(key, entry)| (key.clone(), entry.clone()))
                .collect(),
        ),
        Some(_) => {
            dropped(place);
            Value::Object(Map::new())
        }
    }
}

#[cfg(test)]
mod tests;

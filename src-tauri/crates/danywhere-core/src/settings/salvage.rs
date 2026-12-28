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
//!   the defaults (`default_values`) the value a profile that follows them
//!   holds ([`followed_by_profiles`]), else the factory's too, and they never
//!   become `None` for it; one of a profile follows the person's defaults
//!   again ([`profile`]); a profile without a readable id of its own goes;
//! - a limit of History that can't be read takes neither, but one that
//!   deletes nothing, and so does one that isn't there (`unread_limits`);
//! - except for what is in use, whose values stand in the store twice, in
//!   the profile in use (or the defaults) and in the flat fields: a copy
//!   that can't be read takes the other one ([`in_use`]), so that the
//!   routing of the flat values after the salvage
//!   (`profile_layers::route_flat`) changes neither the person's defaults
//!   nor another profile. Not in a store from before the defaults, whose
//!   flat values become them.
//!
//! Each thing dropped is logged once by its place
//! (`profiles[2].values.sound_theme`), never with its value: a value may be
//! a key or a person's text, and so may a serde error's text, which quotes it.
//!
//! The salvage also gives the stored value as it kept it ([`Salvaged::json`]),
//! which the migrations read instead of the stored one: a value it dropped
//! holds what it was replaced with there, so that none of them takes it for
//! a missing one or brings it back.

use std::collections::HashSet;

use serde_json::{Map, Value};

use super::*;
use crate::json_conversion::JsonConversion;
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

/// The factory's settings a salvage fills in with: a new installation's,
/// with the end and hold shortcuts of an installation from before the
/// simple workflow of 2026-12-16 (`end_keys::variant_b_end_keys_on`,
/// `start_keys::variant_b_hold_keys_on`). A store that is salvaged belongs
/// to somebody who used DanyWhere before, whose shortcuts a migration never
/// turned into the new installation's one combination; an unreadable list
/// or entry of theirs takes the value it most likely held. Its limits of
/// History delete nothing (`unread_limits`).
pub(super) fn factory_of_before(facts: &SystemFacts) -> AppSettings {
    let mut settings = get_default_settings_for(facts);
    let platform = facts.platform();
    settings.end_keys = crate::end_keys::variant_b_end_keys_on(
        platform,
        &crate::end_keys::FactoryEndNames::for_locale(&settings.app_language),
    );
    settings.hold_keys = crate::start_keys::variant_b_hold_keys_on(platform);
    super::unread_limits::delete_nothing(&mut settings);
    settings
}

/// Rebuilds the settings from `stored`, which failed to deserialize as a
/// whole (module comment), each part converted through `json`.
pub(super) fn salvage(json: impl JsonConversion, facts: &SystemFacts, stored: &Value) -> Salvaged {
    let factory_settings = factory_of_before(facts);
    let Some(stored_map) = stored.as_object() else {
        // Nothing of the person's is left, not even that the first setup
        // was finished: it runs again. The shortcuts aren't a new
        // installation's all the same: the migrations then read the object
        // kept here, which holds only the limits of History, as a store
        // from before the end shortcuts and give it the shortcuts they give
        // such a store (on macOS the end shortcuts `plain` and
        // `post_process`).
        warn!("Stored settings are not a JSON object; falling back to defaults");
        super::unread_limits::log_file_unread();
        let mut settings = get_default_settings_for(facts);
        super::unread_limits::delete_nothing(&mut settings);
        let json = super::unread_limits::nothing_deleted();
        let json = Value::Object(json);
        return Salvaged { settings, json };
    };
    let factory = to_object(json, &factory_settings);
    let settings_judge = Judge::new(json, "", |json, doc| json.read::<AppSettings>(doc).is_ok());

    // The settings' own fields first, the defaults with them; the profiles
    // need both.
    let mut kept = Map::new();
    let mut fell_back = HashSet::new();
    let mut defaults_fell_back = Vec::new();
    // The defaults as stored, where a value that can't be read stands as the
    // profile that follows them holds it.
    let mut defaults_as_followed = Map::new();
    let factory_values = to_object(json, &ProfileValues::from_settings(&factory_settings));
    for (key, value) in stored_map {
        match key.as_str() {
            "profiles" => continue,
            "default_values" if value.is_object() || value.is_null() => {
                let defaults = match value {
                    Value::Object(values) => {
                        let (mut kept_values, mut names) =
                            salvage_values(json, "default_values", values, &factory_values);
                        // What a profile that follows them holds instead.
                        let followed = followed_by_profiles(json, stored_map.get("profiles"));
                        defaults_as_followed = values.clone();
                        for (name, value) in followed {
                            if values.get(&name) != kept_values.get(&name) {
                                kept_values.insert(name.clone(), value.clone());
                                defaults_as_followed.insert(name.clone(), value);
                                names.retain(|fell| *fell != name);
                            }
                        }
                        defaults_fell_back = names;
                        Value::Object(kept_values)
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
                    super::unread_limits::log_unread(key);
                    fell_back.insert(key.clone());
                    if let Some(value) = factory.get(key) {
                        kept.insert(key.clone(), value.clone());
                    }
                }
            },
        }
    }

    super::unread_limits::fill_missing(&mut kept);

    // What is in use: the defaults, or the profile with this id. In a store
    // from before the defaults the flat values become them, as they are.
    let flat = Flat {
        stored: stored_map,
        fell_back,
        factory: &factory,
    };
    let active = kept
        .get("active_profile_id")
        .and_then(Value::as_str)
        .unwrap_or(&factory_settings.active_profile_id)
        .to_string();
    let with_defaults = kept.get("default_values").is_some_and(Value::is_object);
    if with_defaults && active == DEFAULT_PROFILE_ID {
        if let Some(Value::Object(mut defaults)) = kept.remove("default_values") {
            // A value neither copy can read takes the factory's.
            flat.reconcile(
                &defaults_as_followed,
                &mut defaults,
                &defaults_fell_back,
                &factory_values,
                &mut kept,
            );
            kept.insert("default_values".into(), Value::Object(defaults));
        }
    }

    if let Some(profiles) = stored_map.get("profiles") {
        let without_profiles = assemble(json, &kept).unwrap_or_else(|| factory_settings.clone());
        let in_use =
            (with_defaults && active != DEFAULT_PROFILE_ID).then_some((&flat, active.as_str()));
        let profiles = salvage_profiles(json, profiles, &without_profiles, in_use, &mut kept);
        kept.insert("profiles".into(), profiles);
    }

    let settings = assemble(json, &kept).unwrap_or_else(|| {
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

fn to_object<T: serde::Serialize>(json: impl JsonConversion, value: &T) -> Map<String, Value> {
    match json.write(value) {
        Ok(Value::Object(map)) => map,
        // Plain data always serializes to an object.
        _ => Map::new(),
    }
}

/// The settings `kept` holds, read as a readable store is: a field not
/// stored takes its default as it would there.
fn assemble(json: impl JsonConversion, kept: &Map<String, Value>) -> Option<AppSettings> {
    json.read(Value::Object(kept.clone())).ok()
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
struct Judge<J> {
    json: J,
    /// The place of the root, for the log (`profiles[2].values`).
    root: String,
    reads: fn(J, Value) -> bool,
}

impl<J: JsonConversion> Judge<J> {
    fn new(json: J, root: &str, reads: fn(J, Value) -> bool) -> Self {
        Self {
            json,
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
        (self.reads)(self.json, doc)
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

// ---- The flat copies of what is in use -------------------------------------

/// The flat fields of the settings as stored and as the salvage keeps them:
/// they hold the values of what is in use ([`in_use`]).
struct Flat<'a> {
    stored: &'a Map<String, Value>,
    /// The fields that couldn't be read at all and took the factory's value.
    fell_back: HashSet<String>,
    factory: &'a Map<String, Value>,
}

/// Where a profile value stands among the flat fields: a field of the
/// settings, or a field inside one.
type FlatPath<'n> = (&'n str, Option<&'n str>);

impl Flat<'_> {
    /// Where profile value `name` stands among the flat fields: the field of
    /// that name, or for `context_…` the field of `dictation_context`
    /// (`ProfileValues::from_settings`).
    fn path<'n>(&self, name: &'n str) -> Option<FlatPath<'n>> {
        if self.factory.contains_key(name) {
            return Some((name, None));
        }
        let inner = name.strip_prefix("context_")?;
        self.factory.get("dictation_context")?.get(inner)?;
        Some(("dictation_context", Some(inner)))
    }

    /// The stored value at `path`; an outer field that isn't an object
    /// stands for each of its fields.
    fn stored_at(&self, (key, inner): FlatPath) -> Option<&Value> {
        let outer = self.stored.get(key)?;
        match (inner, outer) {
            (Some(inner), Value::Object(fields)) => fields.get(inner),
            _ => Some(outer),
        }
    }

    /// What `kept` holds at `path` of what was read; `None` where it was
    /// replaced.
    fn kept_at<'k>(
        &self,
        kept: &'k Map<String, Value>,
        (key, inner): FlatPath,
    ) -> Option<&'k Value> {
        if self.fell_back.contains(key) {
            return None;
        }
        let outer = kept.get(key)?;
        match inner {
            Some(inner) => outer.get(inner),
            None => Some(outer),
        }
    }

    fn set(kept: &mut Map<String, Value>, (key, inner): FlatPath, value: Value) {
        match inner {
            None => {
                kept.insert(key.to_string(), value);
            }
            Some(inner) => {
                if let Some(Value::Object(fields)) = kept.get_mut(key) {
                    fields.insert(inner.to_string(), value);
                }
            }
        }
    }

    /// Makes `values`, the values of what is in use as `stored` and as kept
    /// (`fell_back` the names of those that couldn't be read), and their flat
    /// copies in `kept` agree where the salvage touched either
    /// ([`in_use::reconcile`]), where a value or an entry neither copy can
    /// read takes the one of `follows`; returns what follows it again.
    fn reconcile(
        &self,
        stored: &Map<String, Value>,
        values: &mut Map<String, Value>,
        fell_back: &[String],
        follows: &Map<String, Value>,
        kept: &mut Map<String, Value>,
    ) -> Following {
        let mut follow = Following::default();
        for name in crate::profiles::value_names() {
            let Some(path) = self.path(name) else {
                continue;
            };
            let outcome = {
                let mine = in_use::Copy {
                    stored: stored.get(name),
                    kept: values.get(name).filter(|_| !fell_back.contains(name)),
                };
                let theirs = in_use::Copy {
                    stored: self.stored_at(path),
                    kept: self.kept_at(kept, path),
                };
                in_use::reconcile(name, mine, theirs, follows.get(name))
            };
            if let Some(value) = outcome.in_use {
                values.insert(name.clone(), value);
            }
            if let Some(value) = outcome.flat {
                Self::set(kept, path, value);
            }
            if outcome.follows_defaults {
                follow.values.push(name.clone());
            }
            for id in outcome.entries_follow {
                follow.entries.push((name.clone(), id));
            }
        }
        follow
    }
}

/// What of the values in use follows the defaults again after
/// [`Flat::reconcile`].
#[derive(Default)]
struct Following {
    /// Values, by name.
    values: Vec<String>,
    /// Entries of a list, by its name and their id.
    entries: Vec<(String, String)>,
}

// ---- A profile's values and the defaults ---------------------------------

/// `stored` values (of a profile or the defaults at `root`) without what
/// can't be read, which takes its value from `fallback`; and the names of
/// the values that fell back as a whole.
fn salvage_values(
    json: impl JsonConversion,
    root: &str,
    stored: &Map<String, Value>,
    fallback: &Map<String, Value>,
) -> (Map<String, Value>, Vec<String>) {
    let judge = Judge::new(json, root, |json, doc| {
        json.read::<ProfileValues>(doc).is_ok()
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

/// The values of the defaults that a stored profile follows, as it holds
/// them: a profile holds the defaults' value wherever it doesn't hold its
/// own (`profile_layers`: a coupled value always equals the default, a list
/// without own entries is the defaults' list), so a value of the defaults
/// that can't be read takes it from there, and no profile that follows it
/// changes. Only values a profile holds readable; the first profile wins.
fn followed_by_profiles(
    json: impl JsonConversion,
    stored_profiles: Option<&Value>,
) -> Map<String, Value> {
    let mut followed = Map::new();
    let Some(Value::Array(profiles)) = stored_profiles else {
        return followed;
    };
    let judge = Judge::new(json, "", |json, doc| {
        json.read::<ProfileValues>(doc).is_ok()
    });
    let names_in = |value: Option<&Value>| -> Vec<String> {
        match value {
            Some(Value::Array(names)) => names
                .iter()
                .filter_map(|name| name.as_str().map(str::to_string))
                .collect(),
            _ => Vec::new(),
        }
    };
    for profile in profiles {
        let Some(Value::Object(values)) = profile.get("values") else {
            continue;
        };
        let own = names_in(profile.get("own"));
        let own_entries = profile.get("own_entries").and_then(Value::as_object);
        for name in crate::profiles::value_names() {
            if followed.contains_key(name) || own.contains(name) {
                continue;
            }
            // A list with entries of its own is the profile's, not the
            // defaults'.
            let held = own_entries.and_then(|entries| entries.get(name));
            if held.is_some_and(|held| {
                !names_in(held.get("own")).is_empty() || !names_in(held.get("off")).is_empty()
            }) {
                continue;
            }
            if let Some(value) = values.get(name) {
                if judge.reads_at(&[Seg::Key(name)], value) {
                    followed.insert(name.clone(), value.clone());
                }
            }
        }
    }
    followed
}

/// The person's defaults as a profile's unreadable value follows them:
/// the stored defaults as kept, a value they lack as the migration fills it
/// in (the flat one, `fill_missing_defaults_from_flat`); in a store from
/// before them what `profiles::default_values` takes for them, the profile
/// "Standard" while another is in use, else the flat values.
fn persons_defaults(
    json: impl JsonConversion,
    kept: &Map<String, Value>,
    stored_profiles: &[Value],
    settings: &AppSettings,
) -> Map<String, Value> {
    let flat = to_object(json, &ProfileValues::from_settings(settings));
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
                    let judge = Judge::new(json, "", |json, doc| {
                        json.read::<ProfileValues>(doc).is_ok()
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
/// without what can't be read of the others; `settings` as kept so far
/// (`kept`, without profiles), `in_use` the flat fields and the id of the
/// profile in use, whose values they hold.
fn salvage_profiles(
    json: impl JsonConversion,
    stored: &Value,
    settings: &AppSettings,
    in_use: Option<(&Flat, &str)>,
    kept: &mut Map<String, Value>,
) -> Value {
    let Value::Array(stored) = stored else {
        dropped("profiles");
        return Value::Array(Vec::new());
    };
    let defaults = persons_defaults(json, kept, stored, settings);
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
        let flat = in_use
            .filter(|(_, active)| *active == id)
            .map(|(flat, _)| (flat, &mut *kept));
        if flat.is_none()
            && json
                .read::<crate::profiles::Profile>(profile.clone())
                .is_ok()
        {
            profiles.push(profile.clone());
            continue;
        }
        match self::profile(json, &root, id, profile, &defaults, flat) {
            Some(profile) => profiles.push(profile),
            None => dropped(&root),
        }
    }
    Value::Array(profiles)
}

/// Profile `id` at `root` (its place, for the log) without what can't be
/// read: a value that can't be read follows the person's `defaults` again,
/// so it takes their value and leaves `own` (and, for a list, `own_entries`);
/// in the profile in use (`flat`: the flat fields, which hold its values)
/// only where its flat copy can't be read either.
fn profile(
    json: impl JsonConversion,
    root: &str,
    id: &str,
    stored: &Value,
    defaults: &Map<String, Value>,
    flat: Option<(&Flat, &mut Map<String, Value>)>,
) -> Option<Value> {
    let mut profile = stored.as_object()?.clone();
    if !profile.get("name").is_some_and(Value::is_string) {
        dropped(&format!("{root}.name"));
        profile.insert("name".into(), Value::String(id.to_string()));
    }
    let names = crate::profiles::value_names();
    let (stored_values, mut values, fell_back) = match profile.get("values") {
        Some(Value::Object(values)) => {
            let (kept, fell_back) =
                salvage_values(json, &format!("{root}.values"), values, defaults);
            (values.clone(), kept, fell_back)
        }
        other => {
            // No value can be read: each stands for one that can't be.
            dropped(&format!("{root}.values"));
            let unreadable = other.cloned().unwrap_or(Value::Null);
            let stored = names
                .iter()
                .map(|name| (name.clone(), unreadable.clone()))
                .collect();
            (stored, defaults.clone(), names.to_vec())
        }
    };
    let follow = match flat {
        Some((flat, kept)) => {
            flat.reconcile(&stored_values, &mut values, &fell_back, defaults, kept)
        }
        None => Following {
            values: fell_back,
            entries: Vec::new(),
        },
    };
    profile.insert("values".into(), Value::Object(values));
    let entries_follow = follow.entries;
    // `None`: the profile follows the defaults in all.
    let fell_back = (follow.values.len() < names.len()).then_some(follow.values);
    let strings = |value: &Value| json.read::<String>(value.clone()).is_ok();
    let own_entries = |value: &Value| json.read::<OwnEntries>(value.clone()).is_ok();
    let apps = items(&format!("{root}.apps"), profile.get("apps"), strings);
    profile.insert("apps".into(), apps);
    if let Some(from) = profile.get("came_from") {
        let from = items(&format!("{root}.came_from"), Some(from), strings);
        profile.insert("came_from".into(), from);
    }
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
                for (name, id) in &entries_follow {
                    if let Some(Value::Array(ids)) =
                        entries.get_mut(name).and_then(|held| held.get_mut("own"))
                    {
                        ids.retain(|held| held != id);
                    }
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
    json.read::<crate::profiles::Profile>(profile.clone())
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

mod in_use;

#[cfg(test)]
mod tests;

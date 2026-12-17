//! DanyWhere: the shortcuts of the collected context
//! ([`crate::context_collection`]): "Add to Context" (stored as "Add
//! Selected Text"), "Add to Text", "Remove Newest Piece", "Clear Text",
//! "Clear Context" and "Remove All Pieces", each a binding of its own beside
//! the other general shortcuts. "Clear Text" and "Clear Context" have no
//! combination out of the box and took the place of "Remove All Pieces",
//! which a store from before keeps: keys somebody gave it clear both
//! collections as they did, and the window lists it only while it has
//! keys. A store from before gets the two once ([`migrate_clear_keys`]).
//!
//! Where a selection can be read on request
//! ([`crate::selection_request::reads_on_request`]: macOS, Windows and Linux), "Add to
//! Context" has out of the box the combination "Copy Last Transcript" had (⌃⇧C
//! on macOS, Alt+Shift+C on Windows and Linux), "Add to Text" ⌃⇧T (T for
//! text) or Alt+Shift+X, "Remove Last Piece" ⌃⇧⌫ or Alt+Shift+Backspace,
//! "Remove All Pieces" none, and "Copy Last Transcript" none ([`migrate`]
//! gives a stored one away once). A store from before "Add to Text" gets it
//! once, with its combination only where nothing else of the person's has
//! that ([`migrate_add_to_text`]); a store of a build in between, whose "Add
//! to Text" came with ⌃⇧X, moves to ⌃⇧T once ([`migrate_text_keys`]).
//! Where a selection can't be read, none of the four has a combination and
//! "Copy Last Transcript" keeps its own, so nobody loses a key that worked
//! for one that does nothing; once a later version reads a selection there,
//! [`migrate`] gives it away then.
//!
//! What a press does is [`press`]; the presses run one after the other on
//! a thread of their own ([`ContextKeys`]), so that the reading of a
//! selection never holds up the thread that hears the keys, and none is
//! lost. The menu bar shows the collection's tally as [`tray`] says.

use std::collections::HashMap;

use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, ShortcutBinding};

pub mod press;
pub mod tray;

pub use press::{CollectedNotice, ContextKeyHost, ContextKeys};

/// The binding of "Add to Context" (named "Add Selected Text" before there
/// were two).
pub const ADD_BINDING: &str = "add_collected_context";
/// The binding of "Add to Text".
pub const ADD_TEXT_BINDING: &str = "add_collected_text";
/// The binding of "Remove Last Piece".
pub const REMOVE_NEWEST_BINDING: &str = "remove_newest_collected_context";
/// The binding of "Remove All Pieces", which clears both collections.
pub const REMOVE_ALL_BINDING: &str = "remove_all_collected_context";
/// The binding of "Clear Text".
pub const CLEAR_TEXT_BINDING: &str = "clear_collected_text";
/// The binding of "Clear Context".
pub const CLEAR_CONTEXT_BINDING: &str = "clear_collected_context";
/// The binding that gives its factory combination away.
pub const COPY_LAST_BINDING: &str = "copy_last_transcript";

/// What a shortcut of the collected context does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextKey {
    /// Reads the selection and adds it as one more context piece.
    Add,
    /// Reads the selection and adds it as one more text piece.
    AddToText,
    /// Removes the newest piece.
    RemoveNewest,
    /// Removes every piece of both collections.
    RemoveAll,
    /// Removes every text piece; the context stays.
    ClearText,
    /// Removes every context piece; the text stays.
    ClearContext,
}

impl ContextKey {
    /// The key of the binding `id`, if it is one of these.
    pub fn of(id: &str) -> Option<Self> {
        match id {
            ADD_BINDING => Some(Self::Add),
            ADD_TEXT_BINDING => Some(Self::AddToText),
            REMOVE_NEWEST_BINDING => Some(Self::RemoveNewest),
            REMOVE_ALL_BINDING => Some(Self::RemoveAll),
            CLEAR_TEXT_BINDING => Some(Self::ClearText),
            CLEAR_CONTEXT_BINDING => Some(Self::ClearContext),
            _ => None,
        }
    }

    /// Whether it reads the selection and adds it.
    pub fn adds(self) -> bool {
        matches!(self, Self::Add | Self::AddToText)
    }

    /// Its binding's id.
    pub fn binding(self) -> &'static str {
        match self {
            Self::Add => ADD_BINDING,
            Self::AddToText => ADD_TEXT_BINDING,
            Self::RemoveNewest => REMOVE_NEWEST_BINDING,
            Self::RemoveAll => REMOVE_ALL_BINDING,
            Self::ClearText => CLEAR_TEXT_BINDING,
            Self::ClearContext => CLEAR_CONTEXT_BINDING,
        }
    }
}

/// The modifiers of the general shortcuts on `platform`, as
/// `settings::defaults` gives them.
fn modifier(platform: KeyPlatform) -> &'static str {
    match platform {
        KeyPlatform::Macos => "ctrl",
        KeyPlatform::Windows | KeyPlatform::Linux => "alt",
    }
}

/// The combination "Copy Last Transcript" had out of the box up to now,
/// which "Add to Context" has from now on.
pub fn factory_add_keys(platform: KeyPlatform) -> String {
    format!("{}+shift+c", modifier(platform))
}

/// "Add to Text"'s combination out of the box: T for text on macOS (⌃⇧T);
/// Windows and Linux keep Alt+Shift+X, which the builds before had there
/// (and Linux kept, without a combination, until it read a selection).
pub fn factory_add_text_keys(platform: KeyPlatform) -> String {
    match platform {
        KeyPlatform::Macos => "ctrl+shift+t".to_string(),
        KeyPlatform::Windows | KeyPlatform::Linux => earlier_add_text_keys(platform),
    }
}

/// "Add to Text"'s combination out of the box in the builds between its
/// coming and [`factory_add_text_keys`]; no released version had it on
/// macOS.
fn earlier_add_text_keys(platform: KeyPlatform) -> String {
    format!("{}+shift+x", modifier(platform))
}

/// "Remove Last Piece"'s combination out of the box.
pub fn factory_remove_newest_keys(platform: KeyPlatform) -> String {
    format!("{}+shift+backspace", modifier(platform))
}

fn binding(id: &str, name: &str, description: &str, keys: &str) -> ShortcutBinding {
    ShortcutBinding {
        id: id.to_string(),
        name: name.to_string(),
        description: description.to_string(),
        default_binding: keys.to_string(),
        current_binding: keys.to_string(),
    }
}

/// The bindings as a new installation on `platform` has them;
/// `reads_selection`: a selection can be read on request there, else none
/// of them has a combination.
/// Their names and descriptions go into the settings file as they are;
/// the window shows the locale's texts instead (`ShortcutInput.tsx`), which
/// call the collection "Pieces", so these stay as stored before.
pub fn factory_bindings(platform: KeyPlatform, reads_selection: bool) -> Vec<ShortcutBinding> {
    let keys = |keys: String| if reads_selection { keys } else { String::new() };
    vec![
        binding(
            ADD_BINDING,
            "Add Selected Text",
            "Adds the selected text to the collected context.",
            &keys(factory_add_keys(platform)),
        ),
        binding(
            ADD_TEXT_BINDING,
            "Add to Text",
            "Adds the selected text to the text of the next dictation.",
            &keys(factory_add_text_keys(platform)),
        ),
        binding(
            REMOVE_NEWEST_BINDING,
            "Remove Newest Piece",
            "Removes the newest piece of the collected context.",
            &keys(factory_remove_newest_keys(platform)),
        ),
        binding(
            REMOVE_ALL_BINDING,
            "Remove All Pieces",
            "Removes every piece of the collected context.",
            "",
        ),
        binding(
            CLEAR_TEXT_BINDING,
            "Clear Text",
            "Removes every piece of the text.",
            "",
        ),
        binding(
            CLEAR_CONTEXT_BINDING,
            "Clear Context",
            "Removes every piece of the context.",
            "",
        ),
    ]
}

/// The one-time step for settings stored before "Clear Text" and "Clear
/// Context": the whole app's shortcuts (the flat `bindings`) get both,
/// without a combination; "Remove All Pieces" keeps what it has. A store
/// whose flat shortcuts have them already isn't touched. Returns whether
/// anything changed.
pub fn migrate_clear_keys(settings: &mut AppSettings, platform: KeyPlatform) -> bool {
    let mut changed = false;
    for new in factory_bindings(platform, false) {
        if (new.id == CLEAR_TEXT_BINDING || new.id == CLEAR_CONTEXT_BINDING)
            && !settings.bindings.contains_key(&new.id)
        {
            settings.bindings.insert(new.id.clone(), new);
            changed = true;
        }
    }
    changed
}

/// "Copy Last Transcript" as a new installation on `platform` has it:
/// without a combination where "Add to Context" took it
/// (`reads_selection`), else with its own.
pub fn factory_copy_last(platform: KeyPlatform, reads_selection: bool) -> ShortcutBinding {
    let keys = if reads_selection {
        String::new()
    } else {
        factory_add_keys(platform)
    };
    binding(
        COPY_LAST_BINDING,
        "End Without Inserting",
        "Puts the most recent transcript on the clipboard.",
        &keys,
    )
}

/// The steps for settings stored before the shortcuts of the collected
/// context, in the flat values, the defaults and every profile alike; a
/// profile whose result differs from the defaults' holds it as its own.
/// Returns whether anything changed.
///
/// - Once, where the stored flat shortcuts don't have "Add to Context"
///   yet: the three bindings come in. Where a selection can be read
///   (`reads_selection`), "Copy Last Transcript" loses its combination
///   where it is still the factory one, and each of the three gets its
///   factory combination where that is free in the layer, else none; a
///   changed or removed combination of "Copy Last Transcript" stays.
///   Where none can be read, "Copy Last Transcript" stays as it is and the
///   three come in without a combination.
/// - Where a selection can be read and the flat "Add to Context" came
///   in without its factory combination (its `default_binding` is empty: a
///   version that couldn't read one here brought it), the same giving
///   away, once, in each layer that has it: "Add to Context" and
///   "Remove Last Piece" get their factory combinations where they have
///   none and that is free in every layer's shortcuts, "Copy Last Transcript" loses the factory one
///   only where "Add to Context" takes it, and keys given by hand stay
///   (the same press recorded again with a side too: then "Add to
///   Context" stays without).
pub fn migrate(
    settings: &mut AppSettings,
    stored: &serde_json::Value,
    platform: KeyPlatform,
    reads_selection: bool,
) -> bool {
    let done_before = stored
        .get("bindings")
        .and_then(|bindings| bindings.get(ADD_BINDING))
        .is_some();
    // Every layer's shortcut lists, as they are before the steps (which
    // change no list): a key given to one of the whole app's shortcuts has
    // to be free in all of them.
    let layers: Vec<ProfileValues> = settings
        .default_values
        .iter()
        .chain(settings.profiles.iter().map(|profile| &profile.values))
        .cloned()
        .collect();
    let step: fn(&mut ProfileValues, KeyPlatform, bool, &[ProfileValues]) = if !done_before {
        introduce
    } else if reads_selection
        && settings
            .bindings
            .get(ADD_BINDING)
            .is_some_and(|add| add.default_binding.is_empty())
    {
        give_later
    } else {
        return false;
    };
    let mut flat = ProfileValues::from_settings(settings);
    // With the whole app's shortcuts, which the profile values leave out.
    flat.bindings = settings.bindings.clone();
    step(&mut flat, platform, reads_selection, &layers);
    settings.bindings = flat.bindings;
    let Some(defaults) = settings.default_values.as_mut() else {
        // A store from before the defaults: they are made from the flat
        // values (`profiles::ensure_profiles`), which have it now.
        return true;
    };
    step(defaults, platform, reads_selection, &layers);
    let defaults = defaults.clone();
    for profile in settings.profiles.iter_mut() {
        step(&mut profile.values, platform, reads_selection, &layers);
        crate::profile_layers::own_where_different(profile, &defaults, "bindings");
    }
    true
}

/// The one-time step for settings stored before "Add to Text": the whole
/// app's shortcuts (the flat `bindings`, where `app_keys::migrate` keeps
/// them) get it, with its factory combination where a selection can be read
/// (`reads_selection`) and no shortcut of the person's, of the app's or of
/// any profile's or the defaults' lists, has that press; else without one.
/// A store whose flat shortcuts have it already isn't touched. Run after
/// `app_keys::migrate`. Returns whether anything changed.
pub fn migrate_add_to_text(
    settings: &mut AppSettings,
    platform: KeyPlatform,
    reads_selection: bool,
    taken_before: bool,
) -> bool {
    if settings.bindings.contains_key(ADD_TEXT_BINDING) {
        return false;
    }
    let Some(mut new) = factory_bindings(platform, reads_selection)
        .into_iter()
        .find(|binding| binding.id == ADD_TEXT_BINDING)
    else {
        return false;
    };
    let keys = new.current_binding.clone();
    let mut flat = ProfileValues::from_settings(settings);
    flat.bindings = settings.bindings.clone();
    let layers_free = settings
        .default_values
        .iter()
        .chain(settings.profiles.iter().map(|profile| &profile.values))
        .all(|values| free_in(&keys, values, &[]));
    if taken_before || !(free_in(&keys, &flat, &[]) && layers_free) {
        log::info!("\"Add to Text\" gets no combination: {keys} is taken by another shortcut");
        new.current_binding = String::new();
    }
    settings.bindings.insert(new.id.clone(), new);
    true
}

/// The one-time step for a store of a build in between, in which "Add to
/// Text" came with [`earlier_add_text_keys`] (its `default_binding`): its
/// factory combination becomes [`factory_add_text_keys`], so that a reset
/// gives that, and where it still has the combination it came with and no
/// other shortcut of the person's, of the app's or of the defaults' or any
/// profile's lists has the new press, it gets the new one. A combination of
/// the person's own stays, an empty one too, and so does the earlier one
/// where the new one is taken. Nothing happens where the two are the same
/// (Windows and Linux). Run after [`migrate_add_to_text`]. Returns whether
/// anything changed.
pub fn migrate_text_keys(settings: &mut AppSettings, platform: KeyPlatform) -> bool {
    let earlier = earlier_add_text_keys(platform);
    let now = factory_add_text_keys(platform);
    if crate::key_sides::identical_press(&earlier, &now) {
        return false;
    }
    let came_with_earlier = settings
        .bindings
        .get(ADD_TEXT_BINDING)
        .is_some_and(|text| crate::key_sides::identical_press(&text.default_binding, &earlier));
    if !came_with_earlier {
        return false;
    }
    let mut flat = ProfileValues::from_settings(settings);
    flat.bindings = settings.bindings.clone();
    let free = free_in(&now, &flat, &[ADD_TEXT_BINDING])
        && settings
            .default_values
            .iter()
            .chain(settings.profiles.iter().map(|profile| &profile.values))
            .all(|values| free_in(&now, values, &[ADD_TEXT_BINDING]));
    let text = settings
        .bindings
        .get_mut(ADD_TEXT_BINDING)
        .expect("looked at above");
    text.default_binding = now.clone();
    if crate::key_sides::identical_press(&text.current_binding, &earlier) {
        if free {
            log::info!("\"Add to Text\" moves from {earlier} to {now}");
            text.current_binding = now;
        } else {
            log::info!("\"Add to Text\" keeps {earlier}: {now} is taken by another shortcut");
        }
    }
    true
}

/// Whether a store without "Add to Text" has its factory combination in a
/// layer's shortcuts of the whole app, before `app_keys::migrate` takes them
/// out of the layers (keeping only one combination per shortcut): a profile
/// that pasted the last dictation with it keeps that press from "Add to
/// Text", which then comes without a combination ([`migrate_add_to_text`]'s
/// `taken_before`).
pub fn text_keys_in_layers(
    settings: &AppSettings,
    platform: KeyPlatform,
    reads_selection: bool,
) -> bool {
    if settings.bindings.contains_key(ADD_TEXT_BINDING) {
        return false;
    }
    let Some(keys) = factory_bindings(platform, reads_selection)
        .into_iter()
        .find(|binding| binding.id == ADD_TEXT_BINDING)
        .map(|binding| binding.current_binding)
        .filter(|keys| !keys.trim().is_empty())
    else {
        return false;
    };
    settings
        .default_values
        .iter()
        .chain(settings.profiles.iter().map(|profile| &profile.values))
        .flat_map(|values| values.bindings.values())
        .any(|binding| crate::key_sides::same_press(&binding.current_binding, &keys))
}

/// One layer's first step of [`migrate`].
fn introduce(
    values: &mut ProfileValues,
    platform: KeyPlatform,
    reads_selection: bool,
    _: &[ProfileValues],
) {
    let new = factory_copy_last(platform, reads_selection);
    let copy_last = values
        .bindings
        .entry(COPY_LAST_BINDING.to_string())
        .or_insert_with(|| new.clone());
    if reads_selection {
        let factory = factory_add_keys(platform);
        if crate::key_sides::identical_press(&copy_last.current_binding, &factory) {
            copy_last.current_binding = String::new();
        }
    }
    copy_last.default_binding = new.default_binding;
    copy_last.name = new.name;
    copy_last.description = new.description;
    for mut binding in factory_bindings(platform, reads_selection) {
        // "Add to Text" comes later, among the whole app's shortcuts alone,
        // where no layer has its keys (`migrate_add_to_text`).
        if binding.id == ADD_TEXT_BINDING || values.bindings.contains_key(&binding.id) {
            continue;
        }
        let keys = binding.current_binding.clone();
        if !keys.is_empty() && !free_in(&keys, values, &[&binding.id]) {
            binding.current_binding = String::new();
        }
        values.bindings.insert(binding.id.clone(), binding);
    }
}

/// One layer's later step of [`migrate`], for a version that reads a
/// selection where an earlier one couldn't; a key is given only where it
/// is free in `values` and in the bindings and shortcut lists of every one
/// of `layers` (the defaults and each profile: a profile's own cancel).
fn give_later(
    values: &mut ProfileValues,
    platform: KeyPlatform,
    _: bool,
    layers: &[ProfileValues],
) {
    if !values.bindings.contains_key(ADD_BINDING) {
        return;
    }
    let factory = factory_add_keys(platform);
    let mut copy_last_gives = false;
    if let Some(copy_last) = values.bindings.get_mut(COPY_LAST_BINDING) {
        copy_last.default_binding = String::new();
        copy_last_gives = crate::key_sides::identical_press(&copy_last.current_binding, &factory);
    }
    for (id, keys) in [
        (ADD_BINDING, factory.clone()),
        (ADD_TEXT_BINDING, factory_add_text_keys(platform)),
        (REMOVE_NEWEST_BINDING, factory_remove_newest_keys(platform)),
    ] {
        let Some(binding) = values.bindings.get(id) else {
            continue;
        };
        let without = binding.current_binding.trim().is_empty();
        // "Copy Last Transcript"'s factory keys are free for "Add to
        // Context", which takes them from it; keys given to it by hand, the
        // same press with a side too (`key_sides::same_press`), are not.
        let except: &[&str] = if id == ADD_BINDING && copy_last_gives {
            &[ADD_BINDING, COPY_LAST_BINDING]
        } else {
            &[id]
        };
        let takes = without
            && free_in(&keys, values, except)
            && layers.iter().all(|layer| free_in(&keys, layer, except));
        let binding = values.bindings.get_mut(id).expect("looked at above");
        binding.default_binding = keys.clone();
        if takes {
            binding.current_binding = keys;
            if id == ADD_BINDING && copy_last_gives {
                if let Some(copy_last) = values.bindings.get_mut(COPY_LAST_BINDING) {
                    copy_last.current_binding = String::new();
                }
            }
        }
    }
}

/// Whether `keys` are free in `bindings` and the shortcut lists of
/// `values`, but for the bindings in `except`.
fn free_in(keys: &str, values: &ProfileValues, except: &[&str]) -> bool {
    let bindings: HashMap<String, ShortcutBinding> = values
        .bindings
        .iter()
        .filter(|(id, _)| !except.contains(&id.as_str()))
        .map(|(id, binding)| (id.clone(), binding.clone()))
        .collect();
    if crate::end_keys::check_against_bindings(keys, &bindings).is_err() {
        return false;
    }
    lists_free(keys, values)
}

/// Whether no start, hold, end or instruction shortcut of `values` has the
/// press of `keys`.
fn lists_free(keys: &str, values: &ProfileValues) -> bool {
    let lists = values
        .start_keys
        .iter()
        .map(|key| key.shortcut.as_str())
        .chain(values.hold_keys.iter().map(|key| key.shortcut.as_str()))
        .chain(values.end_keys.iter().map(|key| key.shortcut.as_str()))
        .chain(
            values
                .instruction_keys
                .iter()
                .map(|key| key.shortcut.as_str()),
        );
    !lists
        .filter(|shortcut| !shortcut.trim().is_empty())
        .any(|shortcut| crate::key_sides::same_press(shortcut, keys))
}

#[cfg(test)]
mod tests;

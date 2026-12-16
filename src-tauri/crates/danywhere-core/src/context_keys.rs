//! DanyWhere: the shortcuts of the collected context
//! ([`crate::context_collection`]): "Add Selected Text", "Remove Newest
//! Piece" and "Remove All Pieces", each a binding of its own beside the
//! other general shortcuts.
//!
//! Out of the box "Add Selected Text" has the combination "Copy Last
//! Transcript" had (⌃⇧C on macOS, Alt+Shift+C on Windows and Linux),
//! "Remove Last Piece" ⌃⇧⌫ or Alt+Shift+Backspace, and "Remove All
//! Pieces" none. "Copy Last Transcript" stays as it was and has no
//! combination out of the box ([`migrate`] gives a stored one away once).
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

/// The binding of "Add Selected Text".
pub const ADD_BINDING: &str = "add_collected_context";
/// The binding of "Remove Last Piece".
pub const REMOVE_NEWEST_BINDING: &str = "remove_newest_collected_context";
/// The binding of "Remove All Pieces".
pub const REMOVE_ALL_BINDING: &str = "remove_all_collected_context";
/// The binding that gives its factory combination away.
pub const COPY_LAST_BINDING: &str = "copy_last_transcript";

/// What a shortcut of the collected context does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextKey {
    /// Reads the selection and adds it as one more piece.
    Add,
    /// Removes the newest piece.
    RemoveNewest,
    /// Removes every piece.
    RemoveAll,
}

impl ContextKey {
    /// The key of the binding `id`, if it is one of the three.
    pub fn of(id: &str) -> Option<Self> {
        match id {
            ADD_BINDING => Some(Self::Add),
            REMOVE_NEWEST_BINDING => Some(Self::RemoveNewest),
            REMOVE_ALL_BINDING => Some(Self::RemoveAll),
            _ => None,
        }
    }

    /// Its binding's id.
    pub fn binding(self) -> &'static str {
        match self {
            Self::Add => ADD_BINDING,
            Self::RemoveNewest => REMOVE_NEWEST_BINDING,
            Self::RemoveAll => REMOVE_ALL_BINDING,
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
/// which "Add Selected Text" has from now on.
pub fn factory_add_keys(platform: KeyPlatform) -> String {
    format!("{}+shift+c", modifier(platform))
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

/// The three bindings as a new installation on `platform` has them.
/// Their names and descriptions go into the settings file as they are;
/// the window shows the locale's texts instead (`ShortcutInput.tsx`), which
/// call the collection "Pieces", so these stay as stored before.
pub fn factory_bindings(platform: KeyPlatform) -> Vec<ShortcutBinding> {
    vec![
        binding(
            ADD_BINDING,
            "Add Selected Text",
            "Adds the selected text to the collected context.",
            &factory_add_keys(platform),
        ),
        binding(
            REMOVE_NEWEST_BINDING,
            "Remove Newest Piece",
            "Removes the newest piece of the collected context.",
            &factory_remove_newest_keys(platform),
        ),
        binding(
            REMOVE_ALL_BINDING,
            "Remove All Pieces",
            "Removes every piece of the collected context.",
            "",
        ),
    ]
}

/// "Copy Last Transcript" as a new installation has it: without a
/// combination, since "Add Selected Text" took it.
pub fn factory_copy_last() -> ShortcutBinding {
    binding(
        COPY_LAST_BINDING,
        "End Without Inserting",
        "Puts the most recent transcript on the clipboard.",
        "",
    )
}

/// The one-time step for settings stored before the shortcuts of the
/// collected context: in the flat values, the defaults and every profile
/// alike, "Copy Last Transcript" loses its combination where it is still
/// the factory one, and the three bindings come in, each with its factory
/// combination where that is free in the layer, else without one. A
/// changed or removed combination of "Copy Last Transcript" stays. A
/// profile whose result differs from the defaults' holds it as its own.
/// `stored` is the settings as read; a store whose flat shortcuts already
/// have "Add Selected Text" isn't touched, so a second start changes
/// nothing. Returns whether anything changed.
pub fn migrate(
    settings: &mut AppSettings,
    stored: &serde_json::Value,
    platform: KeyPlatform,
) -> bool {
    let done_before = stored
        .get("bindings")
        .and_then(|bindings| bindings.get(ADD_BINDING))
        .is_some();
    if done_before {
        return false;
    }
    let mut flat = ProfileValues::from_settings(settings);
    give_away(&mut flat, platform);
    settings.bindings = flat.bindings;
    let Some(defaults) = settings.default_values.as_mut() else {
        // A store from before the defaults: they are made from the flat
        // values (`profiles::ensure_profiles`), which have it now.
        return true;
    };
    give_away(defaults, platform);
    let defaults = defaults.clone();
    for profile in settings.profiles.iter_mut() {
        give_away(&mut profile.values, platform);
        crate::profile_layers::own_where_different(profile, &defaults, "bindings");
    }
    true
}

/// [`migrate`] for one profile's values read from a file to import, where
/// they lack the bindings.
pub fn prepare_import(values: &mut ProfileValues, platform: KeyPlatform) {
    if !values.bindings.contains_key(ADD_BINDING) {
        give_away(values, platform);
    }
}

/// One layer's step of [`migrate`].
fn give_away(values: &mut ProfileValues, platform: KeyPlatform) {
    let factory = factory_add_keys(platform);
    let copy_last = values
        .bindings
        .entry(COPY_LAST_BINDING.to_string())
        .or_insert_with(factory_copy_last);
    if crate::key_sides::identical_press(&copy_last.current_binding, &factory) {
        copy_last.current_binding = String::new();
    }
    copy_last.default_binding = String::new();
    let new = factory_copy_last();
    copy_last.name = new.name;
    copy_last.description = new.description;
    for mut binding in factory_bindings(platform) {
        if values.bindings.contains_key(&binding.id) {
            continue;
        }
        let keys = binding.current_binding.clone();
        if !keys.is_empty() && !free_in(&keys, values, &[&binding.id]) {
            binding.current_binding = String::new();
        }
        values.bindings.insert(binding.id.clone(), binding);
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

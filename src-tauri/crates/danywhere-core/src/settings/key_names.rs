//! DanyWhere: one name per key in the stored combinations.
//!
//! Up to 0.12 "delete" stood for two keys: handy-keys' recorder wrote it for
//! ⌫, the window's own recorder, which records where the system's shortcuts
//! listen, for ⌦ (Entf), and each library registered it as it meant it. Both
//! recorders write "backspace" and "forwarddelete" since, so a "delete" that
//! is stored is from before, and the library in use says which key it has
//! been: [`migrate`] gives it that key's plain name, and no key of a person
//! becomes another one. Without a library (None) nothing was registered; it
//! is then the key of the system's factory library, which the page showed.
//!
//! Where the system's shortcuts listen, a few keys had the browser's names,
//! which the core can't read, so that such a key was in no workflow and no
//! check saw that it was taken; they get the names of `key_combo::key`.
//!
//! The workflows hold combinations too. One a person changed notes the lists
//! it was changed beside, and would be replaced by the lists' if only those
//! were renamed: it is renamed and noted anew with them
//! (`workflow::stored::with_renamed_keys`).

use std::collections::HashMap;

use super::{AppSettings, KeyboardImplementation, ShortcutBinding};
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::profiles::ProfileValues;
use crate::start_keys::StartKey;
use crate::workflow::stored::{library_stored_for, with_renamed_keys};

/// The one name of the key `part` names on `platform` with `library`;
/// `None` where it has it already.
fn one_name(
    part: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Option<&'static str> {
    let part = part.trim().to_ascii_lowercase();
    if library != KeyboardImplementation::Tauri {
        return (part == "delete").then_some("backspace");
    }
    match (part.as_str(), platform) {
        ("delete", _) => Some("forwarddelete"),
        ("mediastop", _) => Some("stop"),
        ("mediatrackprevious", _) => Some("prevtrack"),
        ("mediatracknext", _) => Some("nexttrack"),
        // Under X11 none of these registers, whatever it is called.
        (_, KeyPlatform::Linux) => None,
        ("mediaplaypause", _) => Some("playpause"),
        ("numpadenter", KeyPlatform::Macos) => Some("keypadenter"),
        // One virtual key on Windows, VK_RETURN.
        ("numpadenter", KeyPlatform::Windows) => Some("enter"),
        ("numpadequal", KeyPlatform::Macos) => Some("keypadequals"),
        // The Clear key of a Mac keyboard.
        ("numlock", KeyPlatform::Macos) => Some("keypadclear"),
        _ => None,
    }
}

/// `combination` with [`one_name`] for its key; `None` where it stays.
fn renamed(
    combination: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Option<String> {
    let mut changed = false;
    let parts: Vec<&str> = combination
        .split('+')
        .map(|part| match one_name(part, platform, library) {
            Some(name) => {
                changed = true;
                name
            }
            None => part,
        })
        .collect();
    changed.then(|| parts.join("+"))
}

/// Every combination in one set of values.
struct Lists<'a> {
    bindings: &'a mut HashMap<String, ShortcutBinding>,
    start_keys: &'a mut Vec<StartKey>,
    others: [&'a mut Vec<EndKey>; 3],
}

impl Lists<'_> {
    /// Renames every combination by `rename`; whether one changed.
    fn rename(self, rename: &dyn Fn(&str) -> Option<String>) -> bool {
        let mut changed = false;
        self.bindings
            .values_mut()
            .map(|binding| &mut binding.current_binding)
            .chain(self.start_keys.iter_mut().map(|key| &mut key.shortcut))
            .chain(
                self.others
                    .into_iter()
                    .flat_map(|list| list.iter_mut().map(|key| &mut key.shortcut)),
            )
            .for_each(|keys| {
                if let Some(now) = rename(keys) {
                    *keys = now;
                    changed = true;
                }
            });
        changed
    }
}

/// Gives every stored combination of `settings` one name per key (module
/// comment), in the flat values, the defaults, every profile and their
/// workflows; whether anything changed. A second run finds nothing.
pub(super) fn migrate(settings: &mut AppSettings, platform: KeyPlatform) -> bool {
    let library = library_stored_for(settings, platform);
    let hold_ms = settings.hold_threshold_ms;
    let rename = |keys: &str| renamed(keys, platform, library);

    let mut changed = Lists {
        bindings: &mut settings.bindings,
        start_keys: &mut settings.start_keys,
        others: [
            &mut settings.hold_keys,
            &mut settings.end_keys,
            &mut settings.instruction_keys,
        ],
    }
    .rename(&rename);
    let layers = settings.default_values.iter_mut().chain(
        settings
            .profiles
            .iter_mut()
            .map(|profile| &mut profile.values),
    );
    // Every read of the settings comes here: nothing is copied, and no
    // workflow read, unless a name in it changes.
    for values in layers {
        let workflow = values.workflow.take();
        let before = has_older_name(values, &rename).then(|| values.clone());
        changed |= lists_of(values).rename(&rename);
        let now = workflow.as_ref().and_then(|stored| {
            let lists = before.as_ref().map(|before| (before, &*values));
            with_renamed_keys(stored, lists, (hold_ms, platform, library), &rename)
        });
        changed |= now.is_some();
        values.workflow = now.or(workflow);
    }
    changed
}

/// Whether one of the combinations of `values` is renamed by `rename`.
fn has_older_name(values: &ProfileValues, rename: &dyn Fn(&str) -> Option<String>) -> bool {
    let of_list = |list: &[EndKey]| list.iter().any(|key| rename(&key.shortcut).is_some());
    values
        .bindings
        .values()
        .any(|binding| rename(&binding.current_binding).is_some())
        || values
            .start_keys
            .iter()
            .any(|key| rename(&key.shortcut).is_some())
        || of_list(&values.hold_keys)
        || of_list(&values.end_keys)
        || of_list(&values.instruction_keys)
}

fn lists_of(values: &mut ProfileValues) -> Lists<'_> {
    Lists {
        bindings: &mut values.bindings,
        start_keys: &mut values.start_keys,
        others: [
            &mut values.hold_keys,
            &mut values.end_keys,
            &mut values.instruction_keys,
        ],
    }
}

#[cfg(test)]
mod tests;

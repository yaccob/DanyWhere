//! DanyWhere: the shortcuts of the whole app (user, 2026-12-16): those that
//! do the same whatever is going on and leave it as it is, so that they
//! belong to no profile: "Paste Last Transcript", "Copy Last Transcript",
//! "Choose Profile by Application", "Switch Profile" and the three of the
//! collected context ([`APP_BINDINGS`]). The shortcuts that start, end,
//! cancel and instruct a dictation stay profile values.
//!
//! Where they are kept: in the flat `AppSettings::bindings` alone, beside
//! the profile's shortcuts there, and never in the defaults' or a
//! profile's values. `ProfileValues::from_settings` leaves them out and
//! `ProfileValues::apply_to` leaves them where they are, so a switch of
//! the profile, by hand or with the application in front
//! (`app_profiles::settings_now`), changes none of them, and so registers
//! none of them anew (`shortcut::profile_sync` in the app). A change of
//! one goes through the app's `change_binding` into the flat values, and
//! no layer of the profiles takes it (`profile_layers::route_flat` sees
//! only the profile values).
//!
//! A shortcut of a profile and one of these may not share a press
//! ([`check`] when one of these changes, [`lend`] for the checks of a
//! layer's shortcuts), as before, when they all were a profile's.
//!
//! "Switch Profile" ([`CYCLE_PROFILE_BINDING`]) took the place of "Switch
//! Word List" (`cycle_word_list`, [`RETIRED_CYCLE_WORD_LIST`]): which word
//! list is active stays a profile value, chosen in the settings and the
//! menu bar. [`migrate`] carries the stored shortcuts over once;
//! [`leave_out_of_import`] keeps them out of a profile's file from before.

use std::collections::HashMap;

use crate::profiles::{self, ProfilePorts, ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, ShortcutBinding};

/// "Switch Profile": the next profile in the order of the settings.
pub const CYCLE_PROFILE_BINDING: &str = "cycle_profile";
/// "Switch Word List", which "Switch Profile" replaced.
pub const RETIRED_CYCLE_WORD_LIST: &str = "cycle_word_list";
/// "Paste Last Transcript".
pub const PASTE_LAST_BINDING: &str = "paste_last_transcript";

/// The shortcuts of the whole app, in the order the settings show them.
pub const APP_BINDINGS: [&str; 7] = [
    PASTE_LAST_BINDING,
    crate::context_keys::COPY_LAST_BINDING,
    CYCLE_PROFILE_BINDING,
    crate::app_profiles::TOGGLE_BINDING,
    crate::context_keys::ADD_BINDING,
    crate::context_keys::REMOVE_NEWEST_BINDING,
    crate::context_keys::REMOVE_ALL_BINDING,
];

/// Whether the binding `id` is one of the whole app's.
pub fn is_app_binding(id: &str) -> bool {
    APP_BINDINGS.contains(&id)
}

/// Whether the binding `id` is kept out of the profiles' values: one of
/// the whole app's, or the retired "Switch Word List".
fn kept_out(id: &str) -> bool {
    is_app_binding(id) || id == RETIRED_CYCLE_WORD_LIST
}

/// The bindings of `bindings` that a profile's values hold, without the
/// whole app's.
pub fn profile_bindings(
    bindings: &HashMap<String, ShortcutBinding>,
) -> HashMap<String, ShortcutBinding> {
    bindings
        .iter()
        .filter(|(id, _)| !kept_out(id))
        .map(|(id, binding)| (id.clone(), binding.clone()))
        .collect()
}

/// `flat` (the flat bindings) with the profile's bindings `profile`
/// instead of its own profile's: the whole app's stay as they are.
pub fn with_profile_bindings(
    flat: &HashMap<String, ShortcutBinding>,
    profile: &HashMap<String, ShortcutBinding>,
) -> HashMap<String, ShortcutBinding> {
    flat.iter()
        .filter(|(id, _)| is_app_binding(id))
        .chain(profile.iter().filter(|(id, _)| !kept_out(id)))
        .map(|(id, binding)| (id.clone(), binding.clone()))
        .collect()
}

/// "Switch Profile" as a new installation has it: the combination "Switch
/// Word List" had (L for "list"; Control on macOS, Alt elsewhere, like the
/// other general shortcuts).
pub fn factory_cycle_profile(modifier: &str) -> ShortcutBinding {
    let keys = format!("{modifier}+shift+l");
    ShortcutBinding {
        id: CYCLE_PROFILE_BINDING.to_string(),
        name: "Switch Profile".to_string(),
        description: "Switches to the next profile.".to_string(),
        default_binding: keys.clone(),
        current_binding: keys,
    }
}

/// Puts the whole app's shortcuts of `settings` into `values`, a layer's
/// values to be checked, where `values` has none of that id; returns the
/// ids it put in, for [`take_back`]. So a shortcut of a profile is checked
/// against the whole app's as it was when they were the profile's.
pub fn lend(values: &mut ProfileValues, settings: &AppSettings) -> Vec<String> {
    let mut lent = Vec::new();
    for id in APP_BINDINGS {
        if values.bindings.contains_key(id) {
            continue;
        }
        if let Some(binding) = settings.bindings.get(id) {
            values.bindings.insert(id.to_string(), binding.clone());
            lent.push(id.to_string());
        }
    }
    lent
}

/// The profile values in the flat fields of `settings` with the whole
/// app's shortcuts beside the profile's, for a check of the shortcuts in
/// use that is to see them all, as before they were the whole app's. Never
/// to be stored in a layer.
pub fn values_to_check(settings: &AppSettings) -> ProfileValues {
    let mut values = ProfileValues::from_settings(settings);
    values.bindings = settings.bindings.clone();
    values
}

/// Takes what [`lend`] put into `values` out again.
pub fn take_back(values: &mut ProfileValues, lent: Vec<String>) {
    for id in lent {
        values.bindings.remove(&id);
    }
}

/// Checks `shortcut` for the whole app's shortcut `id` against every other
/// shortcut it would share a press with (`key_sides::same_press`): the
/// whole app's others, and in the defaults and every profile their
/// shortcuts, start, hold, end and instruction shortcuts, as a change of a
/// profile's shortcut is checked (`profile_layers`). The error names the
/// other one as there (`conflict:<binding id>`, `conflict:start_key:<id>`
/// …), and for one of a layer the layer after an `@` (`@default` for the
/// defaults, else the profile's id), since the factory's start shortcut has
/// the same id in every layer. No combination is always fine.
pub fn check(settings: &AppSettings, id: &str, shortcut: &str) -> Result<(), String> {
    let shortcut = shortcut.trim();
    if shortcut.is_empty() {
        return Ok(());
    }
    let others: HashMap<String, ShortcutBinding> = settings
        .bindings
        .iter()
        .filter(|(other, _)| is_app_binding(other) && other.as_str() != id)
        .map(|(other, binding)| (other.clone(), binding.clone()))
        .collect();
    crate::end_keys::check_against_bindings(shortcut, &others)?;
    for (layer, values) in layers(settings) {
        taken_in(shortcut, &values).map_err(|conflict| format!("{conflict}@{layer}"))?;
    }
    Ok(())
}

pub fn factory_where_free(_settings: &AppSettings, id: &str) -> String {
    crate::settings::get_default_settings()
        .bindings
        .get(id)
        .map(|b| b.current_binding.clone())
        .unwrap_or_default()
}

/// The defaults (by [`DEFAULT_PROFILE_ID`]) and every profile (by its id),
/// each with its values.
fn layers(settings: &AppSettings) -> Vec<(String, ProfileValues)> {
    std::iter::once((
        DEFAULT_PROFILE_ID.to_string(),
        profiles::default_values(settings),
    ))
    .chain(
        settings
            .profiles
            .iter()
            .map(|profile| (profile.id.clone(), profile.values.clone())),
    )
    .collect()
}

/// Whether one of the shortcuts of `values` that belong to a profile, a
/// shortcut such as cancel or a start, hold, end or instruction shortcut,
/// shares a press with `keys` (`key_sides::same_press`); the conflict's
/// code names it.
fn taken_in(keys: &str, values: &ProfileValues) -> Result<(), String> {
    crate::end_keys::check_against_bindings(keys, &profile_bindings(&values.bindings))?;
    crate::start_keys::check_binding_against_keys(keys, values)?;
    match values.end_keys.iter().find(|end| {
        !end.shortcut.trim().is_empty() && crate::key_sides::same_press(&end.shortcut, keys)
    }) {
        Some(end) => Err(format!(
            "conflict:{}{}",
            crate::end_keys::BINDING_PREFIX,
            end.id
        )),
        None => Ok(()),
    }
}

/// A shortcut of an imported profile that was left out, since one of the
/// whole app's shortcuts here has its keys (`left_out_for_import`).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq, specta::Type)]
pub struct LeftOutKey {
    /// Its list: `start`, `hold`, `end` or `instruction`.
    pub list: String,
    /// Its keys.
    pub shortcut: String,
    /// Its name (empty for a start shortcut, which has none).
    pub name: String,
    /// The whole app's shortcut that keeps the keys.
    pub app_binding: String,
}

/// An imported profile's start, hold, end and instruction shortcuts that
/// one press would fire together with one of the whole app's shortcuts of
/// `settings` (`key_sides::same_press`) are left out: the whole app's
/// keeps its keys here, as before the import, and the import says which
/// it left out. Where that leaves no end shortcut, the profile takes the
/// defaults' end shortcuts that are free, so that it can end a recording.
pub fn left_out_for_import(values: &mut ProfileValues, settings: &AppSettings) -> Vec<LeftOutKey> {
    let app: Vec<(&str, &str)> = APP_BINDINGS
        .iter()
        .filter_map(|id| {
            settings
                .bindings
                .get(*id)
                .map(|binding| (*id, binding.current_binding.trim()))
        })
        .filter(|(_, keys)| !keys.is_empty())
        .collect();
    let holder = |shortcut: &str| -> Option<String> {
        let shortcut = shortcut.trim();
        if shortcut.is_empty() {
            return None;
        }
        app.iter()
            .find(|(_, keys)| crate::key_sides::same_press(keys, shortcut))
            .map(|(id, _)| id.to_string())
    };
    let mut left_out = Vec::new();
    let mut note = |list: &str, shortcut: &str, name: &str, app_binding: String| {
        log::info!(
            "Imported profile: its {list} shortcut {shortcut} is left out; {app_binding} has those keys here"
        );
        left_out.push(LeftOutKey {
            list: list.to_string(),
            shortcut: shortcut.to_string(),
            name: name.to_string(),
            app_binding,
        });
    };
    values.start_keys.retain(|key| match holder(&key.shortcut) {
        Some(app_binding) => {
            note("start", &key.shortcut, "", app_binding);
            false
        }
        None => true,
    });
    for (list, keys) in [
        ("hold", &mut values.hold_keys),
        ("end", &mut values.end_keys),
    ] {
        keys.retain(|key| match holder(&key.shortcut) {
            Some(app_binding) => {
                note(list, &key.shortcut, &key.name, app_binding);
                false
            }
            None => true,
        });
    }
    values
        .instruction_keys
        .retain(|key| match holder(&key.shortcut) {
            Some(app_binding) => {
                note("instruction", &key.shortcut, &key.name, app_binding);
                false
            }
            None => true,
        });
    if values.end_keys.is_empty() && !left_out.is_empty() {
        values.end_keys = profiles::default_values(settings)
            .end_keys
            .into_iter()
            .filter(|end| holder(&end.shortcut).is_none())
            .collect();
    }
    left_out
}

/// A profile's file to import, from before the whole app's shortcuts: its
/// keys for them are left out, with a line in the log each (the profile's
/// name `name`, the shortcut and its keys); the whole app's stay as they
/// are here. Returns whether the file had any.
pub fn leave_out_of_import(values: &mut ProfileValues, name: &str) -> bool {
    let mut ids: Vec<String> = values
        .bindings
        .keys()
        .filter(|id| kept_out(id))
        .cloned()
        .collect();
    ids.sort();
    for id in &ids {
        if let Some(binding) = values.bindings.remove(id) {
            log::info!(
                "Profile file \"{name}\": its keys for {id} ({}) are left out; that shortcut is the whole app's",
                keys_for_log(&binding.current_binding)
            );
        }
    }
    !ids.is_empty()
}

/// Keys for the log: "none" for no combination.
fn keys_for_log(keys: &str) -> &str {
    match keys.trim() {
        "" => "none",
        keys => keys,
    }
}

/// The one-time step for settings stored while these shortcuts were
/// profile values; on every read, and a store without any of them in a
/// layer is left as it is, so a second read changes nothing. Run after the
/// other steps of the shortcuts (`context_keys::migrate`). `factory`: the
/// bindings of a new installation on this system.
///
/// - "Switch Word List" becomes "Switch Profile" in the flat values, the
///   defaults and every profile, with the keys it had, changed or removed
///   (a profile that had switched it off has it switched off); where
///   "Switch Profile" is there already (an older DanyWhere wrote the
///   store again), "Switch Word List" just goes.
/// - Each of the whole app's shortcuts, in the order of [`APP_BINDINGS`],
///   takes the first of these combinations that no shortcut of the
///   defaults or any profile shares a press with (a start, hold, end or
///   instruction shortcut, cancel, …; `key_sides::same_press`), nor one
///   of the whole app's shortcuts that took its keys before: the
///   defaults'; the profile in use's; those of the other profiles, in
///   their order; the factory's. An empty combination is none of them,
///   so a profile's own keys count where the defaults have none. Where
///   none is free it has no combination: a dictation's shortcut never
///   changes what it does. Where none has it but one switched it off, it
///   has no combination. A profile whose keys differ from what counts now
///   is named in the log with the shortcut and its keys.
/// - The defaults and every profile lose them, with their marks of own
///   and switched-off entries; nothing else of a profile changes.
///
/// Returns whether anything changed.
pub fn migrate(
    settings: &mut AppSettings,
    stored: &serde_json::Value,
    factory: &HashMap<String, ShortcutBinding>,
) -> bool {
    let renamed_before = stored
        .get("bindings")
        .and_then(|bindings| bindings.get(CYCLE_PROFILE_BINDING))
        .is_some();
    let renamed = rename_cycle(settings, renamed_before, factory);
    let layers_hold_them = settings
        .default_values
        .iter()
        .chain(settings.profiles.iter().map(|profile| &profile.values))
        .any(|values| values.bindings.keys().any(|id| kept_out(id)))
        || settings.profiles.iter().any(|profile| {
            profile
                .own_entries
                .get("bindings")
                .is_some_and(|held| held.own.iter().chain(&held.off).any(|id| kept_out(id)))
        });
    if !layers_hold_them {
        return renamed;
    }
    let mut given = Vec::new();
    for id in APP_BINDINGS {
        take_over(settings, id, factory.get(id), &mut given);
    }
    if let Some(defaults) = settings.default_values.as_mut() {
        defaults.bindings.retain(|id, _| !kept_out(id));
    }
    for profile in settings.profiles.iter_mut() {
        profile.values.bindings.retain(|id, _| !kept_out(id));
        if let Some(held) = profile.own_entries.get_mut("bindings") {
            held.own.retain(|id| !kept_out(id));
            held.off.retain(|id| !kept_out(id));
            if held.is_empty() {
                profile.own_entries.remove("bindings");
            }
        }
    }
    true
}

/// "Switch Word List" to "Switch Profile" in every layer and its marks;
/// see [`migrate`]. Returns whether anything changed.
fn rename_cycle(
    settings: &mut AppSettings,
    renamed_before: bool,
    factory: &HashMap<String, ShortcutBinding>,
) -> bool {
    let factory = factory
        .get(CYCLE_PROFILE_BINDING)
        .cloned()
        .unwrap_or_else(|| {
            let modifier = match crate::settings::system_platform() {
                crate::append_text::KeyPlatform::Macos => "ctrl",
                _ => "alt",
            };
            factory_cycle_profile(modifier)
        });
    let rename = |bindings: &mut HashMap<String, ShortcutBinding>| -> bool {
        let Some(old) = bindings.remove(RETIRED_CYCLE_WORD_LIST) else {
            return false;
        };
        if !renamed_before {
            let mut new = factory.clone();
            new.current_binding = old.current_binding;
            bindings.insert(CYCLE_PROFILE_BINDING.to_string(), new);
        }
        true
    };
    let mut changed = rename(&mut settings.bindings);
    if let Some(defaults) = settings.default_values.as_mut() {
        changed |= rename(&mut defaults.bindings);
    }
    for profile in settings.profiles.iter_mut() {
        changed |= rename(&mut profile.values.bindings);
        if let Some(held) = profile.own_entries.get_mut("bindings") {
            for marks in [&mut held.own, &mut held.off] {
                if marks.remove(RETIRED_CYCLE_WORD_LIST) {
                    if !renamed_before {
                        marks.insert(CYCLE_PROFILE_BINDING.to_string());
                    }
                    changed = true;
                }
            }
        }
    }
    changed
}

/// The keys that count for the whole app's shortcut `id`, into the flat
/// values, and the log's lines for the profiles that had others; see
/// [`migrate`]. `factory`: its binding in a new installation; `given`: the
/// keys the whole app's shortcuts before it took, to which its own are
/// added.
fn take_over(
    settings: &mut AppSettings,
    id: &str,
    factory: Option<&ShortcutBinding>,
    given: &mut Vec<String>,
) {
    let layers = layers(settings);
    let own = |values: &ProfileValues| {
        values
            .bindings
            .get(id)
            .filter(|binding| !binding.current_binding.trim().is_empty())
            .cloned()
    };
    let defaults = &layers[0].1;
    let in_use = profiles::active_profile(settings).map(|profile| &profile.values);
    let mut candidates: Vec<ShortcutBinding> = own(defaults)
        .into_iter()
        .chain(in_use.and_then(own))
        .chain(
            settings
                .profiles
                .iter()
                .filter_map(|profile| own(&profile.values)),
        )
        .collect();
    let has_own = !candidates.is_empty();
    // The binding as the layers have it (its name, description and factory
    // keys), the keys aside.
    let template = defaults
        .bindings
        .get(id)
        .or_else(|| in_use.and_then(|values| values.bindings.get(id)))
        .or_else(|| {
            settings
                .profiles
                .iter()
                .find_map(|profile| profile.values.bindings.get(id))
        })
        .cloned();
    if has_own {
        if let Some(factory) = factory.filter(|f| !f.current_binding.trim().is_empty()) {
            let mut binding = template.clone().unwrap_or_else(|| factory.clone());
            binding.current_binding = factory.current_binding.clone();
            candidates.push(binding);
        }
    }
    let free = |keys: &str| {
        let keys = keys.trim();
        keys.is_empty()
            || (!given
                .iter()
                .any(|taken| crate::key_sides::same_press(taken, keys))
                && layers
                    .iter()
                    .all(|(_, values)| taken_in(keys, values).is_ok()))
    };
    let switched_off = settings.profiles.iter().any(|profile| {
        profile
            .own_entries
            .get("bindings")
            .is_some_and(|held| held.off.contains(id))
    });
    let without_keys = |binding: Option<ShortcutBinding>| {
        binding.map(|mut binding| {
            binding.current_binding = String::new();
            binding
        })
    };
    let counts = match candidates
        .iter()
        .find(|binding| free(&binding.current_binding))
    {
        Some(chosen) => Some(chosen.clone()),
        None if has_own => {
            log::warn!(
                "{id}: every combination it had is a dictation's shortcut's somewhere; it has none now"
            );
            without_keys(template)
        }
        // None has keys for it: an empty one stays empty.
        None if template.is_some() => template,
        None if switched_off => without_keys(
            settings
                .bindings
                .get(id)
                .cloned()
                .or_else(|| factory.cloned()),
        ),
        // Nobody has it: the flat values keep theirs where they are free,
        // or get the factory's with the bindings a new version brings
        // (`settings::load`).
        None => match settings.bindings.get(id) {
            Some(flat) if !free(&flat.current_binding) => without_keys(Some(flat.clone())),
            flat => flat.cloned(),
        },
    };
    let keys = counts
        .as_ref()
        .map(|binding| binding.current_binding.clone())
        .unwrap_or_default();
    for profile in &settings.profiles {
        // A profile without it had it switched off: no keys.
        let theirs = profile
            .values
            .bindings
            .get(id)
            .map(|binding| binding.current_binding.clone())
            .unwrap_or_default();
        if theirs.trim() == keys.trim() {
            continue;
        }
        log::info!(
            "Profile \"{}\" had {} for {id}; the whole app's shortcut has {} now",
            profiles::display_name(profile, &profiles::default_profile_name(settings)),
            keys_for_log(&theirs),
            keys_for_log(&keys),
        );
    }
    if !keys.trim().is_empty() {
        given.push(keys);
    }
    if let Some(binding) = counts {
        settings.bindings.insert(id.to_string(), binding);
    }
}

/// The profile after the one in use, in the order of the settings (the
/// defaults first, then the profiles as listed), after the last the first;
/// `None` while there are no profiles beside the defaults.
pub fn next_profile(settings: &AppSettings) -> Option<String> {
    if settings.profiles.is_empty() {
        return None;
    }
    let order: Vec<&str> = std::iter::once(DEFAULT_PROFILE_ID)
        .chain(settings.profiles.iter().map(|profile| profile.id.as_str()))
        .collect();
    let at = order
        .iter()
        .position(|id| *id == settings.active_profile_id)
        .unwrap_or(0);
    Some(order[(at + 1) % order.len()].to_string())
}

/// How long the overlay says that there is only one profile.
const ONE_PROFILE_NOTICE: std::time::Duration = std::time::Duration::from_millis(2000);

/// "Switch Profile" was pressed: the next profile ([`next_profile`]) is put
/// in use as choosing it in the menu bar does (`profiles::select_from_tray`:
/// the overlay names it, refused while a dictation runs, whether the
/// profile follows the application or not); with no profile beside the
/// defaults, the overlay says so, unless a dictation has it. The next
/// profile is worked out under the lock of the change
/// (`profiles::switch_stored_by`), so two presses in a row are two steps.
pub fn switch_to_next<A: ProfilePorts>(app: &A) {
    let mut only_one = false;
    let switched = profiles::switch_stored_by(app, |settings| {
        next_profile(settings).ok_or_else(|| {
            only_one = true;
            "there is only one profile".to_string()
        })
    });
    match switched {
        Ok(_) => {}
        Err(_) if only_one => {
            log::info!("Switch Profile: there is only one profile");
            if !app.overlay_session_showing() {
                app.show_one_profile_notice(ONE_PROFILE_NOTICE);
            }
        }
        Err(e) => log::warn!("Switch Profile: {e}"),
    }
}

#[cfg(test)]
mod tests;

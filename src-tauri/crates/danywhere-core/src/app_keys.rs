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
pub const APP_BINDINGS: [&str; 10] = [
    PASTE_LAST_BINDING,
    crate::context_keys::COPY_LAST_BINDING,
    CYCLE_PROFILE_BINDING,
    crate::app_profiles::TOGGLE_BINDING,
    crate::context_keys::ADD_BINDING,
    crate::context_keys::ADD_TEXT_BINDING,
    crate::context_keys::REMOVE_NEWEST_BINDING,
    crate::context_keys::REMOVE_ALL_BINDING,
    crate::context_keys::CLEAR_TEXT_BINDING,
    crate::context_keys::CLEAR_CONTEXT_BINDING,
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
    check_while(settings, id, shortcut, None)
}

/// [`check`] while a recording runs that follows `running`, a workflow it
/// kept (`workflow::Followed`): until rest the shortcuts registered are
/// its keys (`shortcut::profile_sync::desired_in`), not the lists' of now,
/// so none of the whole app's may take one of them either
/// (`conflict:workflow:<exit>@<layer>`).
pub fn check_while(
    settings: &AppSettings,
    id: &str,
    shortcut: &str,
    running: Option<&crate::workflow::Followed>,
) -> Result<(), String> {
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
        taken_in_workflow(
            shortcut,
            crate::workflow::stored::of_layer(settings, &layer),
        )
        .map_err(|conflict| format!("{conflict}@{layer}"))?;
    }
    if let Some(running) = running {
        taken_by_exits(shortcut, &running.kept.made.workflow)
            .map_err(|conflict| format!("{conflict}@{}", running.layer))?;
    }
    Ok(())
}

/// Whether a key of an exit of `workflow` shares a press with `keys`
/// (`conflict:workflow:<exit>`).
fn taken_by_exits(keys: &str, workflow: &crate::workflow::Workflow) -> Result<(), String> {
    match workflow.exits.iter().find(|exit| {
        exit.on != crate::workflow::On::Command
            && exit.keys.as_deref().is_some_and(|own| {
                own != crate::workflow::OTHER_KEY && crate::key_sides::same_press(own, keys)
            })
    }) {
        Some(exit) => Err(format!("conflict:workflow:{}", exit.id)),
        None => Ok(()),
    }
}

/// Whether a key of `stored`, a layer's workflow a person changed beyond
/// what its lists say (W10), shares a press with `keys`: such a workflow
/// may start or end on keys no list has, which the shortcuts register
/// (`workflow::registration::at_rest_of`). The conflict's code names the
/// exit (`conflict:workflow:<exit>`). A workflow the lists say all of has
/// only their keys, which [`taken_in`] looked at.
fn taken_in_workflow(keys: &str, stored: Option<&serde_json::Value>) -> Result<(), String> {
    let Some(stored) = stored else {
        return Ok(());
    };
    if crate::workflow::stored::from_lists_of(stored).is_none_or(|note| note.lossless) {
        return Ok(());
    }
    let Ok(workflow) = crate::workflow::Workflow::from_json(stored) else {
        return Ok(());
    };
    taken_by_exits(keys, &workflow)
}

/// The factory's keys of the whole app's shortcut `id` on this system
/// where [`check`] finds them free in every layer and of the whole app's
/// others, else none (empty): for a shortcut whose keys the system can't
/// register, which goes back to them (`shortcut::backend::reset_invalid`
/// in the app), so that it never takes a dictation's keys.
pub fn factory_where_free(settings: &AppSettings, id: &str) -> String {
    let factory = crate::settings::get_default_settings()
        .bindings
        .get(id)
        .map(|binding| binding.current_binding.trim().to_string())
        .unwrap_or_default();
    match check(settings, id, &factory) {
        Ok(()) => factory,
        Err(conflict) => {
            log::info!("{id}: its factory keys {factory} are {conflict}'s; it has none now");
            String::new()
        }
    }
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

/// The cancel shortcut's binding id.
const CANCEL: &str = "cancel";

/// A shortcut of an imported profile that was left out, since one of the
/// whole app's shortcuts here has its keys (`left_out_for_import`).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq, specta::Type)]
pub struct LeftOutKey {
    /// Its list: `start`, `hold`, `end` or `instruction`, or `cancel` for
    /// the cancel shortcut.
    pub list: String,
    /// Its keys.
    pub shortcut: String,
    /// Its name (empty for a start shortcut and cancel, which have none).
    pub name: String,
    /// The whole app's shortcut that keeps the keys.
    pub app_binding: String,
}

/// The whole app's shortcut of `settings` that one press of `shortcut` would
/// fire too (`key_sides::same_press`).
pub fn app_binding_on(shortcut: &str, settings: &AppSettings) -> Option<String> {
    let shortcut = shortcut.trim();
    if shortcut.is_empty() {
        return None;
    }
    let holds = |id: &&&str| {
        settings.bindings.get(**id).is_some_and(|binding| {
            let keys = binding.current_binding.trim();
            !keys.is_empty() && crate::key_sides::same_press(keys, shortcut)
        })
    };
    APP_BINDINGS.iter().find(holds).map(|id| id.to_string())
}

/// An imported profile's start, hold, end and instruction shortcuts and
/// its cancel shortcut that one press would fire together with one of the
/// whole app's shortcuts of `settings` (`key_sides::same_press`) are left
/// out: the whole app's keeps its keys here, as before the import, and the
/// import says which it left out. With the whole app's shortcut
/// registered all along, the profile's would get no press on any system:
/// cancel's registration during a recording is refused on macOS and
/// Windows (Tauri's plugin and handy-keys take a combination once), and
/// Linux registers no cancel shortcut.
///
/// What it lost is made up for from the defaults where a profile needs
/// it, each of the defaults' shortcuts only where it is free of the whole
/// app's and fits the profile as its editor would let it
/// (`start_keys::check_combination`, no other entry of its list on that
/// press, cancel against the profile's other shortcuts): without a start
/// and a hold shortcut left, the defaults' start and hold shortcuts, and
/// each of the defaults' end shortcuts with exactly the combination of one
/// of them (Linux ends a locked recording only with one), unless no end
/// shortcut is left; without an end shortcut left, every one of the
/// defaults' end shortcuts that fits; cancel left out, the
/// defaults' cancel, else none.
pub fn left_out_for_import(values: &mut ProfileValues, settings: &AppSettings) -> Vec<LeftOutKey> {
    use crate::start_keys::KeyList;
    let holder = |shortcut: &str| app_binding_on(shortcut, settings);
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
    let starting = !values.start_keys.is_empty() || !values.hold_keys.is_empty();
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
        ("instruction", &mut values.instruction_keys),
    ] {
        keys.retain(|key| match holder(&key.shortcut) {
            Some(app_binding) => {
                note(list, &key.shortcut, &key.name, app_binding);
                false
            }
            None => true,
        });
    }
    let mut cancel_left_out = false;
    if let Some(cancel) = values.bindings.get_mut(CANCEL) {
        if let Some(app_binding) = holder(&cancel.current_binding) {
            note("cancel", &cancel.current_binding, "", app_binding);
            cancel.current_binding = String::new();
            cancel_left_out = true;
        }
    }
    if left_out.is_empty() {
        return left_out;
    }
    let defaults = profiles::default_values(settings);
    // Whether `keys` may join `list` of the profile as it is now.
    let fits = |values: &ProfileValues, list: KeyList, keys: &str| -> bool {
        let keys = keys.trim();
        let same_list: Vec<&str> = match list {
            KeyList::Start => values
                .start_keys
                .iter()
                .map(|key| key.shortcut.as_str())
                .collect(),
            KeyList::Hold => values
                .hold_keys
                .iter()
                .map(|key| key.shortcut.as_str())
                .collect(),
            KeyList::End => values
                .end_keys
                .iter()
                .map(|key| key.shortcut.as_str())
                .collect(),
            KeyList::Instruction => values
                .instruction_keys
                .iter()
                .map(|key| key.shortcut.as_str())
                .collect(),
        };
        !keys.is_empty()
            && holder(keys).is_none()
            && !same_list
                .iter()
                .any(|other| crate::key_sides::same_press(other, keys))
            && crate::start_keys::check_combination(keys, list, values).is_ok()
    };
    // Noted before the start shortcuts take their end shortcuts along: a
    // list left empty by the import gets every one that fits below.
    let no_end_left = values.end_keys.is_empty();
    if starting && values.start_keys.is_empty() && values.hold_keys.is_empty() {
        for key in &defaults.start_keys {
            if fits(values, KeyList::Start, &key.shortcut) {
                values.start_keys.push(key.clone());
            }
        }
        for key in &defaults.hold_keys {
            if fits(values, KeyList::Hold, &key.shortcut) {
                values.hold_keys.push(key.clone());
            }
        }
        let started: Vec<String> = values
            .start_keys
            .iter()
            .map(|key| key.shortcut.clone())
            .chain(values.hold_keys.iter().map(|key| key.shortcut.clone()))
            .collect();
        for end in defaults.end_keys.iter().filter(|_| !no_end_left) {
            let ends_one = started
                .iter()
                .any(|keys| crate::key_sides::identical_press(keys, &end.shortcut));
            if ends_one
                && !values.end_keys.iter().any(|own| own.id == end.id)
                && fits(values, KeyList::End, &end.shortcut)
            {
                values.end_keys.push(end.clone());
            }
        }
        log::info!(
            "Imported profile: {} start and {} hold shortcuts of the defaults' take the place of those left out",
            values.start_keys.len(),
            values.hold_keys.len()
        );
    }
    if no_end_left {
        for end in &defaults.end_keys {
            if fits(values, KeyList::End, &end.shortcut) {
                values.end_keys.push(end.clone());
            }
        }
    }
    if cancel_left_out {
        let keys = defaults
            .bindings
            .get(CANCEL)
            .map(|cancel| cancel.current_binding.trim().to_string())
            .unwrap_or_default();
        let mut others = values.clone();
        others.bindings.remove(CANCEL);
        let free = !keys.is_empty() && holder(&keys).is_none() && taken_in(&keys, &others).is_ok();
        if let Some(cancel) = values.bindings.get_mut(CANCEL) {
            cancel.current_binding = if free { keys } else { String::new() };
        }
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
///   takes the first of its own combinations that no shortcut of the
///   defaults or any profile shares a press with (a start, hold, end or
///   instruction shortcut, cancel, …; `key_sides::same_press`), nor one
///   of the whole app's shortcuts that took its keys before: the
///   defaults'; the profile in use's; those of the other profiles, in
///   their order. Rank by rank: first every one tries the combination
///   that counts (the first of these), and only then the others, so a
///   combination one has in a profile never takes the keys that count
///   for another. Only once every one had that turn do those still
///   without keys get the factory's where they are free, so a fallback
///   never takes what another one has of its own. An empty combination is
///   none of them, so a profile's own keys count where the defaults have
///   none. Where none is free it has no combination: a dictation's
///   shortcut never changes what it does, and the log says what has each
///   of its combinations. Where none has it but one switched it off, it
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
    // First every one takes a combination of its own where one is free,
    // then those without get their fallbacks, so that a fallback never
    // takes the keys another one has of its own.
    // Rank by rank: first each one's combination that counts, then its
    // others, so that the keys one has in a profile never take those that
    // count for another.
    let mut given = Vec::new();
    let mut settled = Vec::new();
    for rank in [Rank::Counts, Rank::Others] {
        for id in APP_BINDINGS {
            if !settled.contains(&id) && take_own(settings, id, rank, &mut given) {
                settled.push(id);
            }
        }
    }
    for id in APP_BINDINGS {
        if !settled.contains(&id) {
            take_over(settings, id, factory.get(id), &mut given);
        }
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

/// The keys of the whole app's shortcuts settled so far, each with the
/// shortcut that took them.
type Given = Vec<(String, &'static str)>;

/// The combinations of `id` of its own, in the order they count (see
/// [`migrate`]): the defaults', the profile in use's, the other profiles'.
fn own_combinations(settings: &AppSettings, id: &str) -> Vec<ShortcutBinding> {
    let own = |values: &ProfileValues| {
        values
            .bindings
            .get(id)
            .filter(|binding| !binding.current_binding.trim().is_empty())
            .cloned()
    };
    let defaults = profiles::default_values(settings);
    let in_use = profiles::active_profile(settings).map(|profile| &profile.values);
    own(&defaults)
        .into_iter()
        .chain(in_use.and_then(own))
        .chain(
            settings
                .profiles
                .iter()
                .filter_map(|profile| own(&profile.values)),
        )
        .collect()
}

/// What has `keys` already, for the log: one of the whole app's
/// shortcuts that took them (`given`), or a shortcut of a layer (its
/// conflict code, the layer after an `@`); `None` while they are free.
fn holder_of(keys: &str, given: &Given, layers: &[(String, ProfileValues)]) -> Option<String> {
    let keys = keys.trim();
    if keys.is_empty() {
        return None;
    }
    if let Some((_, other)) = given
        .iter()
        .find(|(taken, _)| crate::key_sides::same_press(taken, keys))
    {
        return Some((*other).to_string());
    }
    layers.iter().find_map(|(layer, values)| {
        taken_in(keys, values)
            .err()
            .map(|conflict| format!("{conflict}@{layer}"))
    })
}

/// Which of a shortcut's own combinations [`take_own`] tries.
#[derive(Clone, Copy)]
enum Rank {
    /// The first of [`own_combinations`], the one that counts.
    Counts,
    /// Those after it.
    Others,
}

/// The first combination of `id`'s own of `rank` that is free, into the
/// flat values (see [`migrate`]); whether there was one.
fn take_own(settings: &mut AppSettings, id: &'static str, rank: Rank, given: &mut Given) -> bool {
    let layers = layers(settings);
    let own = own_combinations(settings, id);
    let (counts, others) = own.split_at(own.len().min(1));
    let tried = match rank {
        Rank::Counts => counts,
        Rank::Others => others,
    };
    let chosen = tried
        .iter()
        .find(|binding| holder_of(&binding.current_binding, given, &layers).is_none())
        .cloned();
    match chosen {
        Some(binding) => {
            settle(settings, id, Some(binding), given);
            true
        }
        None => false,
    }
}

/// The keys that count for the whole app's shortcut `id` that had no free
/// combination of its own ([`take_own`]): the factory's where they are
/// free, else none; see [`migrate`]. `factory`: its binding in a new
/// installation; `given`: the keys the whole app's shortcuts took.
fn take_over(
    settings: &mut AppSettings,
    id: &'static str,
    factory: Option<&ShortcutBinding>,
    given: &mut Given,
) {
    let layers = layers(settings);
    let defaults = &layers[0].1;
    let in_use = profiles::active_profile(settings).map(|profile| &profile.values);
    let own = own_combinations(settings, id);
    let has_own = !own.is_empty();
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
    let free = |keys: &str| holder_of(keys, given, &layers).is_none();
    let fallback = factory
        .filter(|f| has_own && !f.current_binding.trim().is_empty())
        .map(|factory| {
            let mut binding = template.clone().unwrap_or_else(|| factory.clone());
            binding.current_binding = factory.current_binding.clone();
            binding
        });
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
    let counts = match fallback.filter(|binding| free(&binding.current_binding)) {
        Some(chosen) => Some(chosen),
        None if has_own => {
            let held: Vec<String> = own
                .iter()
                .map(|binding| binding.current_binding.trim().to_string())
                .chain(
                    factory
                        .map(|f| f.current_binding.trim().to_string())
                        .filter(|keys| !keys.is_empty()),
                )
                .map(|keys| {
                    let holder =
                        holder_of(&keys, given, &layers).unwrap_or_else(|| "nobody".to_string());
                    format!("{keys} is {holder}'s")
                })
                .collect();
            log::warn!(
                "{id}: none of its combinations is free ({}); it has none now",
                held.join(", ")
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
    settle(settings, id, counts, given);
}

/// `counts` as the keys of the whole app's shortcut `id` in the flat
/// values, its keys added to `given`, and the log's lines for the profiles
/// that had others.
fn settle(
    settings: &mut AppSettings,
    id: &'static str,
    counts: Option<ShortcutBinding>,
    given: &mut Given,
) {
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
        given.push((keys, id));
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

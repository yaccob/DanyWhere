//! The shortcuts beside a layer's workflow, the whole app's and the layer's
//! own bindings (cancel): none may share a press with a key of the workflow,
//! whichever of the two changes ([`keys_beside_layers`],
//! [`bindings_beside_workflows`]).

use serde_json::Value;

use super::{
    from_lists_of, keep_changed, layer_values, lists_checksum, lists_own, lossless, of_layer,
    switch_own, Refused, FIELD,
};
use crate::profiles::{Profile, ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::AppSettings;
use crate::workflow::model::{On, Workflow, OTHER_KEY};

/// The shortcuts beside a layer's workflow that a press of an exit's key
/// must never fire too: the whole app's (`app_keys`) and the layer's own
/// bindings, cancel among them; each by its binding id with its keys.
pub(super) fn shortcuts_beside(
    settings: &AppSettings,
    values: &ProfileValues,
) -> Vec<(String, String)> {
    let mut beside: Vec<(String, String)> = settings
        .bindings
        .iter()
        .filter(|(id, _)| crate::app_keys::is_app_binding(id))
        .chain(
            values
                .bindings
                .iter()
                .filter(|(id, _)| !crate::app_keys::is_app_binding(id)),
        )
        .map(|(id, binding)| (id.clone(), binding.current_binding.trim().to_string()))
        .filter(|(_, keys)| !keys.is_empty())
        .collect();
    beside.sort();
    beside
}

/// Each exit of `workflow` whose key shares a press with one of `beside`
/// (`key_sides::same_press`): the shortcut's id, the exit's id and key.
pub(super) fn on_keys_beside<'a>(
    workflow: &'a Workflow,
    beside: &'a [(String, String)],
) -> Vec<(&'a str, &'a str, &'a str)> {
    let mut found = Vec::new();
    for exit in &workflow.exits {
        if exit.on == On::Command {
            continue;
        }
        let Some(keys) = exit.keys.as_deref() else {
            continue;
        };
        if keys == OTHER_KEY {
            continue;
        }
        for (id, theirs) in beside {
            if crate::key_sides::same_press(theirs, keys) {
                found.push((id.as_str(), exit.id.as_str(), keys));
            }
        }
    }
    found
}

/// Refuses `changed` where one of its keys shares a press with a whole
/// app's shortcut or one of the layer's own bindings (cancel) that the
/// same exit of `before` didn't share a press with by the same keys: the
/// page checks every key it brings as a change of the lists checks it
/// (`profile_layers`, `start_keys::check_combination`), so one press never
/// fires a dictation's key and another shortcut together
/// (`key-of-shortcut:<binding id>:<exit>`, and `@<profile id>` after it
/// for a profile's own binding where `profile` names it). What an older
/// file already had stays as it is, but no other exit joins it there.
fn keys_beside(
    settings: &AppSettings,
    values: &ProfileValues,
    before: &Workflow,
    changed: &Workflow,
    profile: Option<&str>,
) -> Result<(), Refused> {
    let beside = shortcuts_beside(settings, values);
    let had = on_keys_beside(before, &beside);
    match on_keys_beside(changed, &beside)
        .into_iter()
        .find(|(id, exit, keys)| {
            !had.iter().any(|(had_id, had_exit, had_keys)| {
                had_id == id
                    && had_exit == exit
                    && crate::key_sides::identical_press(had_keys, keys)
            })
        }) {
        Some((id, exit, _)) => Err(Refused::new(match profile {
            Some(profile) if !crate::app_keys::is_app_binding(id) => {
                format!("key-of-shortcut:{id}:{exit}@{profile}")
            }
            _ => format!("key-of-shortcut:{id}:{exit}"),
        })),
        None => Ok(()),
    }
}

/// [`keys_beside`] for layer `id` and, where it is the defaults, for
/// every profile that follows their workflow ([`of_layer`]): a key the
/// defaults' workflow takes is one in each such profile too, beside its
/// own cancel.
pub(super) fn keys_beside_layers(
    settings: &AppSettings,
    id: &str,
    before: &Workflow,
    changed: &Workflow,
) -> Result<(), Refused> {
    let values = layer_values(settings, id)?;
    keys_beside(settings, &values, before, changed, None)?;
    if id != DEFAULT_PROFILE_ID {
        return Ok(());
    }
    for profile in &settings.profiles {
        let follows = !(profile.own.contains(FIELD) && profile.values.workflow.is_some());
        if follows {
            keys_beside(
                settings,
                &profile.values,
                before,
                changed,
                Some(&profile.id),
            )?;
        }
    }
    Ok(())
}

/// The workflow layer `id` of `next` runs once [`super::settle`] brought it in
/// line, as far as the lists and notes tell without the system: a changed
/// workflow ([`lossless`] not) stays only where it still stands for its
/// layer's lists (they are unchanged since `before`, or noted as these),
/// else the lists make it anew and it holds nothing beyond them (`None`);
/// a profile whose lists no longer are its own and whose workflow so
/// stays no longer follows the defaults' workflow as it is then. A
/// profile that takes its own ends back so comes to follow a changed
/// workflow of the defaults, and its own bindings meet that one's keys;
/// a change of what the defaults' lists or mode do replaces their changed
/// workflow, and a profile's own changed one whose lists follow them, so
/// neither is checked any more; one that leaves it moved the note already
/// ([`keep_changed`]).
fn settled_of_layer<'a>(
    before: &AppSettings,
    next: &'a AppSettings,
    id: &str,
) -> Option<&'a Value> {
    let stays = |stored: &'a Value, values: &ProfileValues, then: Option<&ProfileValues>| {
        if lossless(stored) {
            return Some(stored);
        }
        let lists_now = lists_checksum(values);
        let lists_unchanged = then.is_some_and(|then| lists_checksum(then) == lists_now);
        let noted_as_these = from_lists_of(stored).is_some_and(|note| note.lists == lists_now);
        (lists_unchanged || noted_as_these).then_some(stored)
    };
    let defaults = || {
        let values = next.default_values.as_ref()?;
        stays(
            values.workflow.as_ref()?,
            values,
            before.default_values.as_ref(),
        )
    };
    if id == DEFAULT_PROFILE_ID {
        return defaults();
    }
    let profile = next.profiles.iter().find(|profile| profile.id == id)?;
    let defaults_switch = next.default_values.as_ref()?.word_list_llm_check;
    let holds_own = lists_own(profile) || switch_own(profile, defaults_switch);
    let own = match &profile.values.workflow {
        Some(own) if profile.own.contains(FIELD) => own,
        // Lists of its own and no workflow noted yet (an import): it runs
        // the one made from them, which has no exit but its lists' own and
        // is settled afterwards, never the defaults' changed one.
        _ if holds_own => return None,
        _ => return defaults(),
    };
    let then = before
        .profiles
        .iter()
        .find(|profile| profile.id == id)
        .map(|profile| &profile.values);
    if holds_own {
        return stays(own, &profile.values, then);
    }
    match stays(own, &profile.values, then) {
        Some(own) if !lossless(own) => Some(own),
        _ => defaults(),
    }
}

/// The bindings profile `id` follows that have other keys in `next` than it
/// had in `before`, each by its id with its keys: what the defaults' change
/// brings into it, or a reset. None for a profile that wasn't there or whose
/// lists are the defaults': the check of their layer looked at those.
fn followed_anew(before: &AppSettings, next: &AppSettings, id: &str) -> Vec<(String, String)> {
    let of = |settings: &AppSettings| {
        let mut profiles = settings.profiles.iter();
        profiles.find(|profile| profile.id == id).cloned()
    };
    let (Some(then), Some(now)) = (of(before), of(next)) else {
        return Vec::new();
    };
    if !lists_own(&now) {
        return Vec::new();
    }
    let held = now.own_entries.get("bindings");
    let follows = |binding: &String| held.is_none_or(|held| !held.own.contains(binding));
    let keys = |profile: &Profile, binding: &str| {
        let binding = profile.values.bindings.get(binding);
        binding.map(|binding| binding.current_binding.trim().to_string())
    };
    let bindings = now.values.bindings.keys();
    let mut anew: Vec<(String, String)> = bindings
        .filter(|binding| !crate::app_keys::is_app_binding(binding) && follows(binding))
        .filter(|binding| keys(&then, binding) != keys(&now, binding))
        .filter_map(|binding| Some((binding.clone(), keys(&now, binding)?)))
        .filter(|(_, keys)| !keys.is_empty())
        .collect();
    anew.sort();
    anew
}

/// The exit of `workflow`, made from the lists of a profile that has some of
/// its own, on a key of one of `anew` ([`followed_anew`]). One the defaults'
/// workflow has on the same keys is their layer's matter.
fn kept_on(
    workflow: &Workflow,
    defaults: Option<&Workflow>,
    anew: &[(String, String)],
) -> Option<String> {
    let theirs = defaults.map(|theirs| on_keys_beside(theirs, anew));
    let theirs = theirs.unwrap_or_default();
    let is_theirs = |keys: &str| {
        let mut theirs = theirs.iter();
        theirs.any(|(_, _, other)| crate::key_sides::identical_press(other, keys))
    };
    let mut kept = on_keys_beside(workflow, anew).into_iter();
    kept.find(|(_, _, keys)| !is_theirs(keys))
        .map(|(_, exit, _)| exit.to_string())
}

/// Refuses a change of the settings from `before` to `next` that puts one
/// of a layer's own bindings (cancel) onto a key of the workflow it runs,
/// a changed one ([`lossless`] not), that it didn't share before: the way
/// back of [`keys_beside`], since a list's keys are checked against the
/// bindings by the lists' own checks, but a changed workflow may have keys
/// no list has (`conflict:workflow:<exit>@<layer>`, as `app_keys` names
/// one of the whole app's shortcuts on such a key). The lists' own checks know
/// the layer that is changed alone, so one a profile follows is refused here
/// too where it would come onto a key only that profile's lists have, which it
/// added or kept as the defaults renamed theirs. Called by every change of the
/// layers (`profile_layers::commit`).
pub fn bindings_beside_workflows(before: &AppSettings, next: &AppSettings) -> Result<(), String> {
    // As the store keeps them: a changed workflow stays beside lists that
    // do what they did, with the keys they renamed.
    let mut kept = next.clone();
    keep_changed(before, &mut kept, crate::settings::system_platform());
    let next = &kept;
    type Bindings = std::collections::HashMap<String, crate::settings::ShortcutBinding>;
    let layer_ids = std::iter::once(DEFAULT_PROFILE_ID.to_string())
        .chain(next.profiles.iter().map(|profile| profile.id.clone()));
    for id in layer_ids {
        let Some(stored) = settled_of_layer(before, next, &id) else {
            continue;
        };
        if lossless(stored) {
            let anew = followed_anew(before, next, &id);
            let read = |stored: &Value| Workflow::from_json(stored).ok();
            let defaults = of_layer(next, DEFAULT_PROFILE_ID).and_then(read);
            let made = read(stored).filter(|_| !anew.is_empty());
            if let Some(exit) = made.and_then(|made| kept_on(&made, defaults.as_ref(), &anew)) {
                return Err(format!("conflict:workflow:{exit}@{id}"));
            }
            continue;
        }
        let bindings_of = |settings: &AppSettings| {
            if id == DEFAULT_PROFILE_ID {
                settings
                    .default_values
                    .as_ref()
                    .map(|values| values.bindings.clone())
            } else {
                settings
                    .profiles
                    .iter()
                    .find(|profile| profile.id == id)
                    .map(|profile| profile.values.bindings.clone())
            }
        };
        let now = bindings_of(next);
        let then = bindings_of(before);
        let unchanged = |a: &Option<Bindings>, b: &Option<Bindings>| match (a, b) {
            (Some(a), Some(b)) => {
                a.len() == b.len()
                    && a.iter().all(|(key, binding)| {
                        b.get(key)
                            .is_some_and(|other| other.current_binding == binding.current_binding)
                    })
            }
            _ => false,
        };
        if unchanged(&now, &then) && of_layer(before, &id) == Some(stored) {
            continue;
        }
        let Ok(workflow) = Workflow::from_json(stored) else {
            continue;
        };
        let own = |bindings: Option<Bindings>| {
            let mut own: Vec<(String, String)> = bindings
                .unwrap_or_default()
                .into_iter()
                .filter(|(binding, _)| !crate::app_keys::is_app_binding(binding))
                .map(|(binding, shortcut)| (binding, shortcut.current_binding.trim().to_string()))
                .filter(|(_, keys)| !keys.is_empty())
                .collect();
            own.sort();
            own
        };
        let own_now = own(now);
        let own_then = own(then);
        let before_workflow =
            of_layer(before, &id).and_then(|value| Workflow::from_json(value).ok());
        let had = before_workflow
            .as_ref()
            .map(|workflow| on_keys_beside(workflow, &own_then))
            .unwrap_or_default();
        if let Some((_, exit, _)) =
            on_keys_beside(&workflow, &own_now)
                .into_iter()
                .find(|(binding, exit, keys)| {
                    !had.iter().any(|(had_binding, had_exit, had_keys)| {
                        had_binding == binding
                            && had_exit == exit
                            && crate::key_sides::identical_press(had_keys, keys)
                    })
                })
        {
            return Err(format!("conflict:workflow:{exit}@{id}"));
        }
    }
    Ok(())
}

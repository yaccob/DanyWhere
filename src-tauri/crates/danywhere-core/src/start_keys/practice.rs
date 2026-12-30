//! The keys the onboarding practises with ("Demo" and "Try It"): tapping
//! with the first start shortcut, holding with the first hold shortcut,
//! out of the box the same keys. Changing them there is one change of the
//! lists ([`practice_change`]).

use super::*;

/// The combination the onboarding practises with: the first start
/// shortcut's (tapping), else the first hold shortcut's (holding).
pub fn practised(values: &ProfileValues) -> Option<&str> {
    values
        .start_keys
        .first()
        .map(|key| key.shortcut.as_str())
        .or_else(|| values.hold_keys.first().map(|hold| hold.shortcut.as_str()))
}

/// The active profile's lists after the onboarding changed the practised
/// keys to `shortcut`, in one change: the first start shortcut takes them,
/// the first hold shortcut if it had the practised keys (it practises
/// holding), and the end shortcut that had them, so that a tapped
/// recording also ends with the new keys. An end shortcut on other keys
/// stays. Changed again, the same entries move on, so only the last choice
/// counts.
///
/// Keys that any other start, hold, end, instruction or app shortcut has,
/// or overlaps (`key_sides::same_press`), are refused with the conflict the
/// settings name (`conflict:<binding id>`), and nothing changes; so is
/// whatever the change commands of the lists refuse.
pub fn practice_change(
    settings: &mut AppSettings,
    shortcut: &str,
    platform: KeyPlatform,
) -> Result<(), String> {
    let before = crate::app_keys::values_to_check(settings);
    let Some(old) = practised(&before).map(str::to_string) else {
        return Ok(());
    };
    let shortcut = shortcut.trim();
    let moves = |keys: &str| identical_press(keys, &old);
    let mut after = before.clone();
    let start = after.start_keys.first_mut().map(|key| {
        key.shortcut = shortcut.to_string();
        key.id.clone()
    });
    let hold = after
        .hold_keys
        .first_mut()
        .filter(|hold| moves(&hold.shortcut))
        .map(|hold| {
            hold.shortcut = shortcut.to_string();
            hold.id.clone()
        });
    let end = after
        .end_keys
        .iter_mut()
        .find(|end| moves(&end.shortcut))
        .map(|end| {
            end.shortcut = shortcut.to_string();
            end.id.clone()
        });

    crate::end_keys::check_against_bindings(shortcut, &after.bindings)?;
    let others = after
        .start_keys
        .iter()
        .filter(|key| Some(&key.id) != start.as_ref())
        .map(|key| (KeyList::Start, &key.id, &key.shortcut))
        .chain(
            after
                .hold_keys
                .iter()
                .filter(|key| Some(&key.id) != hold.as_ref())
                .map(|key| (KeyList::Hold, &key.id, &key.shortcut)),
        )
        .chain(
            after
                .end_keys
                .iter()
                .filter(|key| Some(&key.id) != end.as_ref())
                .map(|key| (KeyList::End, &key.id, &key.shortcut)),
        )
        .chain(
            after
                .instruction_keys
                .iter()
                .map(|key| (KeyList::Instruction, &key.id, &key.shortcut)),
        );
    for (list, id, keys) in others {
        if crate::key_sides::same_press(keys, shortcut) {
            return Err(format!("conflict:{}{id}", list.prefix()));
        }
    }

    let implementation = settings.keyboard_implementation;
    check_start_keys(&after, implementation)?;
    check_hold_keys(&mut after, implementation)?;
    crate::end_keys::check_end_keys(&mut after, implementation)?;
    still_starts(&before, &after, platform == KeyPlatform::Linux)?;
    crate::end_keys::still_ends(&before, &after)?;
    let mut next = settings.clone();
    next.start_keys = after.start_keys;
    next.hold_keys = after.hold_keys;
    next.end_keys = after.end_keys;
    follow_in_workflow(&mut next, &old, shortcut, platform)?;
    *settings = next;
    Ok(())
}

/// Moves the practised keys from `old` to `new` in every exit of the
/// workflow the keys in use run, where a person changed it (a template, an
/// exit added on the page "Workflow"): the lists can't say it, so it is
/// renamed as the page renames a key (`workflow::Edit::RenameKey`, with
/// every check of a change), and a workflow the lists make follows them
/// by itself. Refused with the change's code, nothing changed.
fn follow_in_workflow(
    settings: &mut AppSettings,
    old: &str,
    new: &str,
    platform: KeyPlatform,
) -> Result<(), String> {
    let layer = match crate::profiles::active_profile(settings) {
        Some(profile) if profile.own.contains(crate::workflow::stored::FIELD) => profile.id.clone(),
        _ => crate::profiles::DEFAULT_PROFILE_ID.to_string(),
    };
    let changed = crate::workflow::stored::of_layer(settings, &layer)
        .is_some_and(|stored| !crate::workflow::stored::lossless(stored));
    if !changed || identical_press(old, new) {
        return Ok(());
    }
    crate::workflow::stored::change_layer(
        settings,
        &layer,
        &crate::workflow::edit::Edit::RenameKey {
            from: old.to_string(),
            to: new.to_string(),
        },
        platform,
    )
    .map(|_| ())
    .map_err(|refused| refused.code)
}

/// The system's answer about `shortcut` as the practised keys, asked
/// before the settings' lock is taken (`key_choice::AskedBefore`), only
/// where [`practice_choice`]'s rule would ask it.
pub fn practice_keys_asked(
    settings: &AppSettings,
    shortcut: &str,
    platform: KeyPlatform,
    system: &dyn crate::key_choice::KeysTaken,
) -> crate::key_choice::AskedBefore {
    let shortcut = shortcut.trim();
    let binding = practised_binding(settings).unwrap_or_default();
    crate::key_choice::AskedBefore::where_the_rule_asks(
        &binding,
        shortcut,
        platform,
        if binding.is_empty() {
            crate::settings::KeyboardImplementation::None
        } else {
            settings.keyboard_implementation
        },
        system,
    )
}

/// The binding whose keys are practised: the first start shortcut's, else
/// the first hold shortcut's.
fn practised_binding(settings: &AppSettings) -> Option<String> {
    let values = ProfileValues::from_settings(settings);
    match (values.start_keys.first(), values.hold_keys.first()) {
        (Some(start), _) => Some(start_binding_id(&start.id)),
        (None, Some(hold)) => Some(hold_binding_id(&hold.id)),
        (None, None) => None,
    }
}

/// [`practice_change`] for keys the person just chose in the onboarding:
/// keys that can't work on this computer (`key_choice::problem`, asked of
/// `system`) are refused with their [`key_choice::refusal`], and what was
/// set before stays. Today's lists change only once keys that work are
/// chosen.
pub fn practice_choice(
    settings: &mut AppSettings,
    shortcut: &str,
    platform: KeyPlatform,
    system: &dyn crate::key_choice::KeysTaken,
) -> Result<(), String> {
    let Some(binding) = practised_binding(settings) else {
        return Ok(());
    };
    let shortcut = shortcut.trim();
    if let Some(problem) = crate::key_choice::problem(
        &binding,
        shortcut,
        platform,
        settings.keyboard_implementation,
        system,
    ) {
        return Err(crate::key_choice::refusal(problem));
    }
    practice_change(settings, shortcut, platform)
}

#[cfg(test)]
#[path = "practice_tests.rs"]
mod tests;

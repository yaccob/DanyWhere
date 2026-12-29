//! Several fields of the defaults changed in one step.

use serde_json::Value;

use super::{
    check_field, commit, defaults_fields, entries, find, from_fields, index_of, own_keys,
    to_fields, validate,
};
use crate::settings::AppSettings;

/// Sets several `fields` of the defaults at once, each checked as
/// [`super::set_value`] checks it but against the others' new values, so
/// lists that only fit together (a start and the end on its keys) change
/// in one step; nothing changes where one is refused.
pub fn set_default_values(
    settings: &mut AppSettings,
    changes: &[(&str, Value)],
) -> Result<(), String> {
    for (field, _) in changes {
        check_field(field)?;
    }
    commit(settings, |s| set_in_defaults(s, changes))
}

/// Puts `changes` into the defaults of `settings` and checks each field
/// against the values with all of them, inside a `commit`.
pub(super) fn set_in_defaults(
    settings: &mut AppSettings,
    changes: &[(&str, Value)],
) -> Result<(), String> {
    let mut fields = defaults_fields(settings);
    for (field, value) in changes {
        fields.insert(field.to_string(), value.clone());
    }
    let mut values = from_fields(fields)?;
    for (field, _) in changes {
        validate(settings, &mut values, field, None)?;
    }
    settings.default_values = Some(values);
    Ok(())
}

/// Sets several `fields` of profile `id` at once as its own, each checked
/// as [`super::set_value`] checks it but against the others' new values
/// (as [`set_default_values`] does for the defaults); a list's changed and
/// added entries become its own, the defaults' entries it no longer has
/// are switched off, also one that wasn't there because a shortcut of the
/// profile's own had its keys (`own_keys`) and has them no longer. Nothing
/// changes where one is refused.
pub fn set_profile_values(
    settings: &mut AppSettings,
    id: &str,
    changes: &[(&str, Value)],
) -> Result<(), String> {
    let mut keys = Vec::new();
    for (field, _) in changes {
        keys.push(check_field(field)?);
    }
    commit(settings, |s| {
        let index = index_of(s, id)?;
        let defaults = defaults_fields(s);
        let mut fields = to_fields(&s.profiles[index].values);
        let followed = own_keys::as_followed(&s.profiles[index], &fields, &defaults);
        let defaults = followed.unwrap_or(defaults);
        let olds: Vec<Option<Value>> = changes
            .iter()
            .map(|(field, _)| fields.get(*field).cloned())
            .collect();
        for (field, value) in changes {
            fields.insert(field.to_string(), value.clone());
        }
        let mut values = from_fields(fields)?;
        for (field, _) in changes {
            validate(s, &mut values, field, None)?;
        }
        let news = to_fields(&values);
        let profile = &mut s.profiles[index];
        for (((field, _), key), old) in changes.iter().zip(&keys).zip(&olds) {
            match key {
                None => {
                    profile.own.insert(field.to_string());
                }
                Some(key) => {
                    let olds = entries(*key, old.as_ref());
                    let news = entries(*key, news.get(*field));
                    let default_list = entries(*key, defaults.get(*field));
                    let held = profile.own_entries.entry(field.to_string()).or_default();
                    for (entry_id, entry) in &news {
                        if find(&olds, entry_id) != Some(entry) {
                            held.own.insert(entry_id.clone());
                            held.off.remove(entry_id);
                        }
                    }
                    for (entry_id, _) in &olds {
                        if find(&news, entry_id).is_none() {
                            held.own.remove(entry_id);
                            if find(&default_list, entry_id).is_some() {
                                held.off.insert(entry_id.clone());
                            }
                        }
                    }
                    // Neither followed till now nor switched off: covered.
                    for (entry_id, entry) in &default_list {
                        let had = [&olds, &news].iter().any(|l| find(l, entry_id).is_some());
                        if !had && !own_keys::covered(entry, &news) {
                            held.off.insert(entry_id.clone());
                        }
                    }
                }
            }
        }
        profile.values = values;
        Ok(())
    })
}

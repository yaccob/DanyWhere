//! "Restore Settings": the backup before a reset brought back, except
//! what the reset left as it was and what the person wrote since.
//!
//! Only what the reset changed comes back: every setting of
//! [`RESET`](super::RESET) as
//! the backup has it, the profiles with their own keys, lists and prompts
//! among them. What stays through a reset stays through its restore as it
//! is now: [`KEPT`] whole, and in the defaults each entry of
//! [`MERGED`](super::MERGED)
//! (an API key, an own provider, a word list, a word, an own prompt) that
//! the person added, changed or removed since the reset; an entry that is
//! still as the reset left it is the backup's again.
//!
//! The workflow the person built last in the defaults since the reset gives
//! way to the backup's and is the defaults' previous state then, also where
//! a template or a shortcut of the lists took its place meanwhile
//! (`workflow::stored::keep_built`).

use serde_json::{Map, Value};

use super::{reset_value, Backup, ResetBackup, ResetFailure, KEPT, LAYER_MERGED};
use crate::profile_layers::{set_value, Scope};
use crate::settings::facts::system_facts;
use crate::settings::migrations::loaded_keeping;
use crate::settings::{
    kept_workflows, load, stored_value, system_platform, with_change_lock, SettingsFile,
};

/// Brings back the settings of the backup in `backup` and removes it, by
/// the rule of this module. `signed_in` as for
/// [`reset_all`](super::reset_all).
pub fn restore(
    file: &dyn SettingsFile,
    backup: &dyn ResetBackup,
    signed_in: &dyn Fn(&str) -> bool,
) -> Result<(), ResetFailure> {
    let kept_sign_in = super::kept_sign_in(file, signed_in);
    with_change_lock(|| {
        let kept = match backup.read() {
            Ok(Some(value)) => Backup::read(&value).ok_or(ResetFailure::NoBackup)?,
            Ok(None) => return Err(ResetFailure::NoBackup),
            Err(error) => {
                log::warn!("The backup before a reset can't be read: {error}");
                return Err(ResetFailure::NoBackup);
            }
        };
        let settings_today = load(file);
        let workflows_today = kept_workflows(file);
        let today = stored_value(&settings_today);
        let workflows = kept
            .workflows
            .as_ref()
            .and_then(crate::workflow::stored::Kept::read);
        let (mut settings, _, mut now) =
            loaded_keeping(system_facts(), Some(kept.settings), workflows.as_ref());
        let restored = stored_value(&settings);
        // What the reset left, as the reset wrote it and a load completed it.
        let fresh = stored_value(&loaded_keeping(system_facts(), None, None).0);
        let after_reset = stored_value(
            &loaded_keeping(system_facts(), Some(reset_value(&restored, &fresh)), None).0,
        );
        let defaults = |settings: &Value| settings.get("default_values").cloned();
        let (restored_defaults, reset_defaults, today_defaults) = (
            defaults(&restored).unwrap_or(Value::Null),
            defaults(&after_reset).unwrap_or(Value::Null),
            defaults(&today).unwrap_or(Value::Null),
        );
        let mut changed_since = 0;
        for field in LAYER_MERGED {
            let (was, left, now) = (
                restored_defaults.get(*field),
                reset_defaults.get(*field),
                today_defaults.get(*field),
            );
            let value = since_reset(field, was, left, now);
            if Some(&value) == was {
                continue;
            }
            changed_since += 1;
            if let Err(error) = set_value(&mut settings, &Scope::Defaults, field, value) {
                log::warn!(
                    "The defaults' {field} as changed since the reset can't be kept: {error}"
                );
            }
        }
        let prompts = since_reset(
            "post_process_prompts",
            restored.get("post_process_prompts"),
            after_reset.get("post_process_prompts"),
            today.get("post_process_prompts"),
        );
        if Some(&prompts) != restored.get("post_process_prompts") {
            changed_since += 1;
            match serde_json::from_value(prompts) {
                Ok(prompts) => settings.post_process_prompts = prompts,
                Err(error) => {
                    log::warn!("The prompts changed since the reset can't be kept: {error}")
                }
            }
        }
        let mut value = stored_value(&settings);
        if let Some(map) = value.as_object_mut() {
            for key in KEPT {
                if let Some(now) = today.get(*key) {
                    map.insert((*key).to_string(), now.clone());
                }
            }
        }
        crate::workflow::stored::keep_built(
            &settings_today,
            workflows_today.as_ref(),
            &settings,
            &mut now,
            system_platform(),
            chrono::Utc::now().timestamp_millis(),
        );
        super::note_sign_in(&mut value, kept_sign_in.as_deref());
        file.write(value);
        file.keep_workflows(now.to_json());
        let _ = load(file);
        if let Err(error) = backup.remove() {
            log::warn!("The backup before a reset stays after its restore: {error}");
        }
        log::info!(
            "The settings of before the reset were restored, with {changed_since} of what stays changed since"
        );
        Ok(())
    })?;
    file.changed();
    Ok(())
}

/// The value of the merged `field` after the restore: the backup's (`was`)
/// with each entry the person added, changed or removed since the reset
/// (`now` beside `left`, what the reset left).
fn since_reset(
    field: &str,
    was: Option<&Value>,
    left: Option<&Value>,
    now: Option<&Value>,
) -> Value {
    let was = was.cloned().unwrap_or(Value::Null);
    if now == left {
        return was;
    }
    match field {
        "post_process_api_keys" => by_key(&was, left, now),
        "word_lists" | "post_process_providers" | "post_process_prompts" => by_id(&was, left, now),
        "custom_words" | "profile_words" => by_word(&was, left, now),
        _ => now.cloned().unwrap_or(Value::Null),
    }
}

/// A map's entries, by their keys.
fn by_key(was: &Value, left: Option<&Value>, now: Option<&Value>) -> Value {
    let empty = Map::new();
    let left = left.and_then(Value::as_object).unwrap_or(&empty);
    let now = now.and_then(Value::as_object).unwrap_or(&empty);
    let mut out = was.as_object().cloned().unwrap_or_default();
    let names: std::collections::BTreeSet<&String> = left.keys().chain(now.keys()).collect();
    for name in names {
        if now.get(name) == left.get(name) {
            continue;
        }
        match now.get(name) {
            Some(entry) => out.insert(name.clone(), entry.clone()),
            None => out.remove(name),
        };
    }
    Value::Object(out)
}

/// A list's entries, by their `id`.
fn by_id(was: &Value, left: Option<&Value>, now: Option<&Value>) -> Value {
    let list = |value: Option<&Value>| value.and_then(Value::as_array).cloned().unwrap_or_default();
    let (left, now) = (list(left), list(now));
    let id = |entry: &Value| entry.get("id").cloned();
    let find = |list: &[Value], wanted: &Option<Value>| {
        list.iter().find(|entry| &id(entry) == wanted).cloned()
    };
    let mut out = list(Some(was));
    let mut ids: Vec<Option<Value>> = Vec::new();
    for entry in left.iter().chain(&now) {
        if !ids.contains(&id(entry)) {
            ids.push(id(entry));
        }
    }
    for wanted in ids {
        let (then, today) = (find(&left, &wanted), find(&now, &wanted));
        if today == then {
            continue;
        }
        let at = out.iter().position(|entry| id(entry) == wanted);
        match (today, at) {
            (Some(entry), Some(at)) => out[at] = entry,
            (Some(entry), None) => out.push(entry),
            (None, Some(at)) => {
                out.remove(at);
            }
            (None, None) => {}
        }
    }
    Value::Array(out)
}

/// A list of words, each word once.
fn by_word(was: &Value, left: Option<&Value>, now: Option<&Value>) -> Value {
    let list = |value: Option<&Value>| value.and_then(Value::as_array).cloned().unwrap_or_default();
    let (left, now) = (list(left), list(now));
    let mut out: Vec<Value> = list(Some(was))
        .into_iter()
        .filter(|word| !left.contains(word) || now.contains(word))
        .collect();
    for word in now {
        if !left.contains(&word) && !out.contains(&word) {
            out.push(word);
        }
    }
    Value::Array(out)
}

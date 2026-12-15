//! The secrets among the settings as the window sees them: whether a key
//! is stored, never the key.
//!
//! The settings hold the providers' API keys (`post_process_api_keys`: the
//! values in use, the defaults' and each profile's) and the access key of a
//! DanyWhere server (`server_access_key`, and `sharplight_access_key`
//! where an earlier build kept a Sharplight server's). Whatever hands
//! settings or a profile to the window passes them through [`hidden`] or
//! [`hide_in_profile`] first: a stored secret becomes a mark, an empty one
//! stays empty.
//!
//! A mark ([`WindowMarks`]) is [`STORED_SECRET`] and a random tail, the
//! same for the same key during a run: the window can tell that a key is
//! stored and whether two places hold the same one (a profile's key and
//! the defaults'), and a key that was replaced gets another mark, so the
//! page asks the provider's models again. Nothing in a mark comes from the
//! key.
//!
//! What the window writes back may hold marks where it held them: a whole
//! map, an entry it copies from a profile to the defaults. The app runs
//! every change through [`keep_stored`]: a mark becomes the key it stands
//! for, a mark with a key typed after it that key, and a mark nobody gave
//! out the key stored at that place, or nothing. No mark reaches the file.
//! An empty key is the person's deletion and stays one.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use super::{AppSettings, Secret, SecretMap};
use crate::profiles::{Profile, ProfileValues};

/// How every mark starts: eight bullets, which a password field shows as
/// dots and no API key contains.
pub const STORED_SECRET: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";

/// The marks given out during a run, each with the key it stands for.
/// The app holds one for its run; it never goes to the disk or the log.
#[derive(Default)]
pub struct WindowMarks {
    given: Mutex<Vec<(String, String)>>,
}

impl std::fmt::Debug for WindowMarks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self
            .given
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len();
        f.debug_struct("WindowMarks")
            .field("given", &count)
            .finish()
    }
}

impl WindowMarks {
    pub fn new() -> Self {
        Self::default()
    }

    /// The mark for `key`, the same as before if it got one.
    pub fn mark(&self, key: &str) -> String {
        let mut given = self.given.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((mark, _)) = given.iter().find(|(_, held)| held == key) {
            return mark.clone();
        }
        let mark = format!("{STORED_SECRET}{}", random_tail());
        given.push((mark.clone(), key.to_string()));
        mark
    }

    /// The key `mark` was given out for.
    fn key_of(&self, mark: &str) -> Option<String> {
        let given = self.given.lock().unwrap_or_else(PoisonError::into_inner);
        given
            .iter()
            .find(|(held, _)| held == mark)
            .map(|(_, key)| key.clone())
    }

    /// The key the window means by `entered` where `stored` was stored
    /// ([`keep_stored`]); `None`: no key.
    pub fn meant(&self, stored: Option<&str>, entered: &str) -> Option<String> {
        if !entered.starts_with(STORED_SECRET) {
            return Some(entered.to_string());
        }
        if let Some(key) = self.key_of(entered) {
            return Some(key);
        }
        // A key typed after a mark the window showed.
        let given = self.given.lock().unwrap_or_else(PoisonError::into_inner);
        let typed = given
            .iter()
            .find_map(|(mark, _)| entered.strip_prefix(mark.as_str()))
            .map(str::trim)
            .filter(|typed| !typed.is_empty());
        if let Some(typed) = typed {
            return Some(typed.to_string());
        }
        drop(given);
        stored.map(str::to_string)
    }
}

/// Sixteen hex digits from the system's randomness; the clock's
/// nanoseconds where it has none, as a mark needs to be unique only.
fn random_tail() -> String {
    let mut bytes = [0u8; 8];
    if getrandom::fill(&mut bytes).is_err() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|time| time.as_nanos())
            .unwrap_or_default();
        bytes = (nanos as u64).to_le_bytes();
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `settings` as the window may see them: every stored secret replaced by
/// its mark.
pub fn hidden(mut settings: AppSettings, marks: &WindowMarks) -> AppSettings {
    hide_map(&mut settings.post_process_api_keys, marks);
    hide_secret(&mut settings.server_access_key, marks);
    hide_secret(&mut settings.sharplight_access_key, marks);
    if let Some(values) = settings.default_values.as_mut() {
        hide_in_values(values, marks);
    }
    for profile in &mut settings.profiles {
        hide_in_profile(profile, marks);
    }
    settings
}

/// A profile as the window may see it.
pub fn hide_in_profile(profile: &mut Profile, marks: &WindowMarks) {
    hide_in_values(&mut profile.values, marks);
}

/// A profile's values as the window may see them.
pub fn hide_in_values(values: &mut ProfileValues, marks: &WindowMarks) {
    hide_map(&mut values.post_process_api_keys, marks);
}

fn hide_map(map: &mut SecretMap, marks: &WindowMarks) {
    for key in map.values_mut() {
        if !key.is_empty() {
            *key = marks.mark(key);
        }
    }
}

fn hide_secret(secret: &mut Secret, marks: &WindowMarks) {
    if !secret.is_empty() {
        *secret = Secret::new(marks.mark(secret.expose()));
    }
}

/// Runs `change` on `settings` as a change the window may have asked for:
/// afterwards every mark is the key it stands for ([`keep_stored`]). The
/// app runs every settings change this way.
pub fn change_keeping_secrets<T>(
    settings: &mut AppSettings,
    marks: &WindowMarks,
    change: impl FnOnce(&mut AppSettings) -> Result<T, String>,
) -> Result<T, String> {
    let before = settings.clone();
    let out = change(settings)?;
    keep_stored(&before, settings, marks);
    Ok(out)
}

/// Puts back, after a change, the key each mark the change left stands
/// for ([`WindowMarks::meant`]); `before` holds the settings the change
/// started from.
pub fn keep_stored(before: &AppSettings, after: &mut AppSettings, marks: &WindowMarks) {
    keep_map(
        Some(&before.post_process_api_keys),
        &mut after.post_process_api_keys,
        marks,
    );
    keep_secret(
        &before.server_access_key,
        &mut after.server_access_key,
        marks,
    );
    keep_secret(
        &before.sharplight_access_key,
        &mut after.sharplight_access_key,
        marks,
    );
    if let Some(values) = after.default_values.as_mut() {
        let stored = before
            .default_values
            .as_ref()
            .map(|values| &values.post_process_api_keys);
        keep_map(stored, &mut values.post_process_api_keys, marks);
    }
    let stored_by_profile: HashMap<&str, &SecretMap> = before
        .profiles
        .iter()
        .map(|profile| (profile.id.as_str(), &profile.values.post_process_api_keys))
        .collect();
    for profile in &mut after.profiles {
        let stored = stored_by_profile.get(profile.id.as_str()).copied();
        keep_map(stored, &mut profile.values.post_process_api_keys, marks);
    }
}

fn keep_map(stored: Option<&SecretMap>, map: &mut SecretMap, marks: &WindowMarks) {
    let marked: Vec<String> = map
        .iter()
        .filter(|(_, key)| key.starts_with(STORED_SECRET))
        .map(|(provider, _)| provider.clone())
        .collect();
    for provider in marked {
        let before = stored
            .and_then(|stored| stored.get(&provider))
            .map(String::as_str);
        let entered = map.get(&provider).cloned().unwrap_or_default();
        match marks.meant(before, &entered) {
            Some(key) => {
                map.insert(provider, key);
            }
            None => {
                log::warn!("A key for '{provider}' came back from the window as a mark of none");
                map.remove(&provider);
            }
        }
    }
}

fn keep_secret(stored: &Secret, secret: &mut Secret, marks: &WindowMarks) {
    if secret.expose().starts_with(STORED_SECRET) {
        let before = (!stored.is_empty()).then_some(stored.expose());
        *secret = Secret::new(marks.meant(before, secret.expose()).unwrap_or_default());
    }
}

#[cfg(test)]
mod tests;

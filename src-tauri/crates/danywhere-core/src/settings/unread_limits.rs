//! What nobody can say was chosen deletes nothing: the limits by which
//! History loses recordings and entries by itself, where
//!
//! - the file holds one that this version can't read (`salvage`);
//! - the file doesn't name one, and something says that DanyWhere was here
//!   before ([`SettingsFile::earlier_run`], [`stored_in`]): a file from
//!   before the storage limit (0.8) or one whose entry went, and also where
//!   no settings are there at all;
//! - a damaged file doesn't name one ([`fill_missing`]).
//!
//! Such a limit is "Unlimited", for ever and never from then on, and is
//! stored so, until the person chooses one: the default (500 MB) would
//! delete recordings the person meant to keep, at that start or the next.
//! Only where nothing says that DanyWhere was here before, so that there is
//! nothing to delete, a missing limit takes the default.
//!
//! [`delete_nothing`] is the one place that says which values those are.

use log::{info, warn};
use serde_json::{Map, Value};

use super::{AppSettings, RecordingRetentionPeriod, RecordingStorageLimit, SettingsFile};
use crate::history_keep::HistoryKeepFor;

/// The limits, by their names in the settings file. The retention period
/// deletes nothing itself, but the storage limit a file lacks is taken from
/// it where nothing says that DanyWhere was here before
/// (`RecordingStorageLimit::for_retention`), and a version from before that
/// limit goes by it.
const LIMITS: [&str; 3] = [
    "recording_storage_limit",
    "recording_retention_period",
    "history_keep_for",
];

/// Makes every limit of `settings` one that deletes nothing.
pub(super) fn delete_nothing(settings: &mut AppSettings) {
    settings.recording_storage_limit = RecordingStorageLimit::Unlimited;
    settings.recording_retention_period = RecordingRetentionPeriod::Never;
    settings.history_keep_for = HistoryKeepFor::Forever;
}

/// [`delete_nothing`]'s limits as the file keeps them, by their names.
pub(super) fn nothing_deleted() -> Map<String, Value> {
    let mut settings = super::get_default_settings();
    delete_nothing(&mut settings);
    let mut stored = super::stored_value(&settings);
    LIMITS
        .into_iter()
        .map(|name| (name.to_string(), stored[name].take()))
        .collect()
}

/// [`delete_nothing`] in settings as the file keeps them; nothing where
/// `stored` is no object. For a backup that stands in for an unreadable
/// file: the limits it holds may be older than the last ones chosen.
pub fn delete_nothing_in(stored: &mut Value) {
    if let Some(stored) = stored.as_object_mut() {
        stored.extend(nothing_deleted());
    }
}

/// Gives `stored`, settings as the file keeps them, the limits they lack;
/// whether they lacked one.
pub(super) fn fill_missing(stored: &mut Map<String, Value>) -> bool {
    let mut filled = false;
    for (name, value) in nothing_deleted() {
        if !stored.contains_key(&name) {
            info!("The setting '{name}' is missing, so it deletes nothing from History");
            stored.insert(name, value);
            filled = true;
        }
    }
    filled
}

/// The settings `file` holds, beside what an earlier run left with the
/// limits they lack ([`fill_missing`]); whether they lacked one, which is
/// then to be stored.
pub(super) fn stored_in(file: &dyn SettingsFile) -> (Option<Value>, bool) {
    let mut stored = file.read();
    let filled = match &mut stored {
        Some(Value::Object(stored)) => file.earlier_run() && fill_missing(stored),
        _ => false,
    };
    (stored, filled)
}

/// Says in the log that the setting `name` couldn't be read and therefore
/// deletes nothing, where it is one of the limits.
pub(super) fn log_unread(name: &str) {
    if LIMITS.contains(&name) {
        warn!("The setting '{name}' can't be read, so it deletes nothing from History");
    }
}

/// [`log_unread`] for all of them.
pub fn log_file_unread() {
    warn!(
        "No settings could be read from the file, so these settings delete nothing from History: {}",
        LIMITS.join(", ")
    );
}

#[cfg(test)]
mod tests;

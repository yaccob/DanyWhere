//! What can't be read deletes nothing: the limits by which History loses
//! recordings and entries by itself, where the file held one that this
//! version can't read (`salvage`), or no settings could be read from the
//! file at all ([`SettingsFile::was_unreadable`]).
//!
//! Such a limit is "Unlimited", for ever and never from then on, and is
//! stored so with the next write: the default (500 MB) would delete
//! recordings the person meant to keep, at that start or the next. An entry
//! that is only missing takes the default where all the rest of the file
//! reads; in a damaged file nobody knows whether it was there.
//!
//! [`delete_nothing`] is the one place that says which values those are.

use log::warn;
use serde_json::{Map, Value};

use super::{AppSettings, RecordingRetentionPeriod, RecordingStorageLimit};
use crate::history_keep::HistoryKeepFor;

/// The limits, by their names in the settings file. The retention period
/// deletes nothing itself, but an older file's storage limit is taken from
/// it (`RecordingStorageLimit::for_retention`).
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

/// Gives a damaged file's settings, as `kept` by the salvage, the limits
/// they lack.
pub(super) fn fill_missing(kept: &mut Map<String, Value>) {
    for (name, value) in nothing_deleted() {
        if !kept.contains_key(&name) {
            warn!("The setting '{name}' is missing in a damaged file, so it deletes nothing");
            kept.insert(name, value);
        }
    }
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

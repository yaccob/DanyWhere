//! DanyWhere: the names of History's recordings. A dictation's recording is
//! named after the second it was stopped, `handy-<Unix seconds>.opus`.

use std::path::Path;

use crate::recording::recording_file_name;

/// A name [`take_recording_name`] couldn't take, and why.
#[derive(Debug)]
pub struct NameNotTaken {
    pub name: String,
    pub error: std::io::Error,
}

/// The name of a new recording with the stem `stem` (`handy-<seconds>`) in
/// `recordings_dir`.
pub fn take_recording_name(recordings_dir: &Path, stem: &str) -> Result<String, NameNotTaken> {
    let _ = recordings_dir;
    Ok(recording_file_name(stem))
}

#[cfg(test)]
mod tests;

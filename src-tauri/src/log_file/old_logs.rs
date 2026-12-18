//! The log files of earlier versions removed once, on macOS: up to 0.11.0 a
//! hold shortcut typed as an ordinary key there left a line in the log, so
//! the first start of a version with this module removes every log file
//! the app ever wrote, before the new log begins.
//!
//! Only names from a fixed list go ([`is_old_log`]), and only regular files:
//! a folder, a link or a file of another name stays. The note that it was
//! done ([`NOTE_FILE`]) lies in the app's data folder, not in the log
//! folder that is being cleaned and that a bug report shows; a removal that
//! failed writes no note, so the next start tries again.

use std::io::ErrorKind;
use std::path::Path;

use super::{rotation, LEGACY_LOG_FILE_NAME, LOG_FILE_NAME};

/// The note in the app's data folder that the old logs were removed.
pub const NOTE_FILE: &str = "old_logs_removed.txt";

/// Whether this system ever had the lines: macOS alone.
pub const ON_THIS_SYSTEM: bool = cfg!(target_os = "macos");

/// What [`remove_once`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removal {
    /// Not on this system: nothing looked at, no note.
    NotHere,
    /// Done at an earlier start: nothing looked at.
    DoneBefore,
    /// The files removed now (maybe none), and the note written.
    Removed(usize),
    /// Some files or the note couldn't be handled: no note, the next start
    /// tries again. `removed` went all the same.
    Failed {
        removed: usize,
        failed: usize,
        error: ErrorKind,
    },
}

/// Whether `name` is a log file the app wrote at some version: `danywhere.log`
/// (from 0.6.3 on; tauri-plugin-log's `KeepOne` up to 0.11.0 kept that one
/// file only), `handy.log` (up to 0.6.2, `KeepOne` too) and the older files
/// the rotation keeps, `danywhere_<UTC time>.log` and
/// `danywhere_<UTC time>_<n>.log` ([`rotation::archive_order`], the whole
/// name).
pub fn is_old_log(name: &str) -> bool {
    name == format!("{LOG_FILE_NAME}.log")
        || name == format!("{LEGACY_LOG_FILE_NAME}.log")
        || rotation::archive_order(name).is_some()
}

/// Removes the old log files in `log_dir` once, where `on_this_system`, and
/// notes it in `note`.
pub fn remove_once(log_dir: &Path, note: &Path, on_this_system: bool) -> Removal {
    remove_once_with(log_dir, note, on_this_system, |path| {
        std::fs::remove_file(path)
    })
}

fn remove_once_with(
    log_dir: &Path,
    note: &Path,
    on_this_system: bool,
    remove: impl Fn(&Path) -> std::io::Result<()>,
) -> Removal {
    if !on_this_system {
        return Removal::NotHere;
    }
    if note.symlink_metadata().is_ok() {
        return Removal::DoneBefore;
    }
    let mut removed = 0;
    let mut failed = 0;
    let mut error = None;
    match std::fs::read_dir(log_dir) {
        Ok(entries) => {
            for entry in entries {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(e) => {
                        failed += 1;
                        error.get_or_insert(e.kind());
                        continue;
                    }
                };
                // `file_type` doesn't follow a link: a link is no file here.
                let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
                if !is_file || !entry.file_name().to_str().is_some_and(is_old_log) {
                    continue;
                }
                match remove(&entry.path()) {
                    Ok(()) => removed += 1,
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    Err(e) => {
                        failed += 1;
                        error.get_or_insert(e.kind());
                    }
                }
            }
        }
        // A new installation has no log folder yet.
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => {
            failed += 1;
            error.get_or_insert(e.kind());
        }
    }
    if error.is_none() {
        if let Err(e) = write_note(note) {
            error = Some(e.kind());
        }
    }
    match error {
        None => Removal::Removed(removed),
        Some(error) => Removal::Failed {
            removed,
            failed,
            error,
        },
    }
}

fn write_note(note: &Path) -> std::io::Result<()> {
    if let Some(dir) = note.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(
        note,
        "The log files of earlier versions were removed at this version's first start.\n",
    )
}

/// The log's line for what [`remove_once`] did, without a word from a file.
pub fn log_line(removal: &Removal) -> Option<(log::Level, String)> {
    match removal {
        Removal::NotHere | Removal::DoneBefore => None,
        Removal::Removed(count) => Some((
            log::Level::Info,
            format!("Log file: removed {count} log files of earlier versions, once"),
        )),
        Removal::Failed {
            removed,
            failed,
            error,
        } => Some((
            log::Level::Warn,
            format!(
                "Log file: removed {removed} log files of earlier versions, {failed} could not be removed or the note not written ({error:?}); trying again at the next start"
            ),
        )),
    }
}

#[cfg(test)]
mod tests;

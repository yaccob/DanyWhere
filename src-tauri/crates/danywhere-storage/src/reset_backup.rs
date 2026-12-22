//! DanyWhere: the backup before "Reset All Settings"
//! (`danywhere_core::settings::reset`): `before-reset.json` in the folder of
//! the settings' backups (`settings-backups`), beside the daily backups,
//! whose names it doesn't share, so that their thinning never removes it.
//! Written atomically and for the user only, as the settings file is
//! (`0600`, the folder `0700`); it holds the API keys the settings held.
//! One that doesn't read is set aside beside it, never overwritten.

use std::path::{Path, PathBuf};

use serde_json::Value;

use danywhere_core::settings::reset::ResetBackup;

use crate::private_file::{folder_of, remove_durably, set_aside, write_atomically};

/// The backup's file name in the backups' folder.
pub const FILE_NAME: &str = "before-reset.json";
/// The folder of the settings' backups, beside the settings file.
const BACKUP_FOLDER: &str = "settings-backups";

/// The backup before a reset of the settings file at a path.
pub struct ResetBackupFile {
    path: PathBuf,
}

impl ResetBackupFile {
    /// The backup of the settings file at `settings`.
    pub fn beside(settings: &Path) -> Self {
        Self {
            path: folder_of(settings).join(BACKUP_FOLDER).join(FILE_NAME),
        }
    }

    /// Where it is kept.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl ResetBackup for ResetBackupFile {
    fn read(&self) -> Result<Option<Value>, String> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.to_string()),
        };
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|error| format!("it doesn't read as JSON (line {})", error.line()))
    }

    fn write(&self, value: &Value) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
        write_atomically(&self.path, &bytes).map_err(|error| error.to_string())
    }

    fn remove(&self) -> Result<(), String> {
        remove_durably(&self.path).map_err(|error| error.to_string())
    }

    /// `before-reset.unreadable-<time>.json` beside it, renamed, so its
    /// rights stay the user's only; the daily backups' thinning, which
    /// knows only their own names, never removes it.
    fn set_aside(&self) -> Result<(), String> {
        set_aside(&self.path, chrono::Local::now().naive_local())
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests;

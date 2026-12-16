//! Launch at login: bringing the system's entry in line with the setting
//! `autostart_enabled`, at every start and when the setting changes.
//!
//! The entry itself (a registry value under `Run` on Windows, a `.desktop`
//! file in `~/.config/autostart` on Linux, a launch agent on macOS before 13)
//! sits behind the port [`LoginEntry`]; the app implements it with
//! tauri-plugin-autostart. The log hears of the entry only when it was
//! changed or when changing it failed: an entry that is already as the
//! setting wants it, and one that was to go and isn't there, say nothing.

/// Why the entry couldn't be read, added or removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryError {
    /// There is no entry to remove (Windows: the registry value is missing,
    /// os error 2).
    NotThere,
    /// Anything else: no access, a policy, a file that can't be written. The
    /// reason as the system gave it.
    Failed(String),
}

/// The system's launch-at-login entry for this app.
pub trait LoginEntry {
    /// Whether the entry is there and would start the app at login.
    fn is_there(&self) -> Result<bool, EntryError>;
    /// Writes the entry; one that is there is written again, so that it
    /// names the program where it is now.
    fn add(&self) -> Result<(), EntryError>;
    /// Removes the entry.
    fn remove(&self) -> Result<(), EntryError>;
}

/// What bringing the entry in line did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    /// The entry was already as the setting wants it.
    AsItWas,
    Added,
    Removed,
    /// Adding (`wanted`) or removing the entry failed.
    Failed {
        wanted: bool,
        reason: String,
    },
}

/// Brings the entry in line with `wanted` and logs what was changed or what
/// failed, nothing else.
///
/// Wanted: the entry is written, also when it is there (it then names the
/// program where it is now, as every start did before), and only an entry
/// that wasn't there counts as added. Not wanted: an entry that isn't there
/// is left alone; one that is, or that can't be read, is removed, and a
/// removal that fails while the entry is gone afterwards counts as nothing
/// done, whatever the adapter could tell of the reason.
pub fn bring_in_line(entry: &dyn LoginEntry, wanted: bool) -> Applied {
    let there = entry.is_there();
    let applied = if wanted {
        match entry.add() {
            Ok(()) if there == Ok(true) => Applied::AsItWas,
            Ok(()) => Applied::Added,
            Err(e) => Applied::Failed {
                wanted,
                reason: reason_of(e),
            },
        }
    } else if there == Ok(false) {
        Applied::AsItWas
    } else {
        match entry.remove() {
            Ok(()) => Applied::Removed,
            Err(EntryError::NotThere) => Applied::AsItWas,
            Err(EntryError::Failed(_)) if entry.is_there() == Ok(false) => Applied::AsItWas,
            Err(EntryError::Failed(reason)) => Applied::Failed { wanted, reason },
        }
    };
    log_applied(&applied);
    applied
}

fn reason_of(error: EntryError) -> String {
    match error {
        EntryError::NotThere => "not there".to_string(),
        EntryError::Failed(reason) => reason,
    }
}

fn log_applied(applied: &Applied) {
    match applied {
        Applied::AsItWas => {}
        Applied::Added => log::info!("Added the autostart entry"),
        Applied::Removed => log::info!("Removed the autostart entry"),
        Applied::Failed { wanted, reason } => log::warn!(
            "Failed to apply autostart setting (enabled={}): {}",
            wanted,
            reason
        ),
    }
}

#[cfg(test)]
mod tests;

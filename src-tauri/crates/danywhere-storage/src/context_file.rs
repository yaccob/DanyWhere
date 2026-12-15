//! The collected context's file (`collected_context.json`, beside the
//! settings file): the core's [`CollectionFile`] on the disk, and the
//! opening of the collection from it.
//!
//! The file holds texts the person took from other people, so it is kept
//! as one copy only:
//!
//! - It is written atomically for the user only (`private_file`): a
//!   temporary file created readable by the user only, flushed and renamed
//!   over it. A temporary file of a write that was cut off is removed at
//!   the next start ([`open`]).
//! - There is no backup and nothing else is written: with the last piece
//!   the file is removed.
//! - A file nothing can be read from is set aside, as the settings file
//!   is (`collected_context.unreadable-20261215-101500.json`); one that
//!   can't be read at all stays where it is and nothing is written. The
//!   settings' "Remove All" (`ContextCollection::clear`) removes both, and
//!   every file set aside by an earlier run. Such a file is found again at
//!   every start, so the settings say so until it is gone.
//! - The log gets the number of pieces and the reasons only, never a text
//!   or a window title.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use danywhere_core::context_collection::{CollectionFile, ContextCollection, Opened};

use crate::private_file::{
    remove_durably, remove_set_aside, remove_stale_temporaries, set_aside, set_aside_files,
    write_atomically,
};
use crate::settings_disk::Clock;

/// The file's name, in the folder of the settings file.
pub const FILE_NAME: &str = "collected_context.json";

/// How often a file that exists but can't be read is tried again (another
/// program may hold it for a moment), and how long between the tries.
const READ_TRIES: usize = 3;
const READ_RETRY: Duration = Duration::from_millis(50);

/// The file `collected_context.json` in a folder.
pub struct ContextFile {
    path: PathBuf,
    /// The local time, for the name of a file set aside.
    clock: Clock,
}

impl ContextFile {
    /// The file in `folder`, which is created for the user only with the
    /// first write if it is missing.
    pub fn in_folder(folder: &Path, clock: Clock) -> Self {
        Self {
            path: folder.join(FILE_NAME),
            clock,
        }
    }

    /// The file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl CollectionFile for ContextFile {
    fn read(&self) -> Result<Option<Vec<u8>>, String> {
        let mut tries = 0;
        loop {
            tries += 1;
            match std::fs::read(&self.path) {
                Ok(bytes) => return Ok(Some(bytes)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(error) if tries >= READ_TRIES => {
                    return Err(format!("the file can't be read: {error}"))
                }
                Err(_) => std::thread::sleep(READ_RETRY),
            }
        }
    }

    fn write(&self, bytes: &[u8]) -> Result<(), String> {
        write_atomically(&self.path, bytes).map_err(|error| format!("{error}"))
    }

    fn remove(&self) -> Result<(), String> {
        remove_durably(&self.path).map_err(|error| format!("{error}"))
    }

    fn set_aside(&self) -> Result<String, String> {
        set_aside(&self.path, (self.clock)())
            .map(|target| target.display().to_string())
            .map_err(|error| format!("{error}"))
    }

    fn remove_set_aside(&self) -> Result<usize, String> {
        remove_set_aside(&self.path).map_err(|error| format!("{error}"))
    }

    fn count_set_aside(&self) -> Result<usize, String> {
        set_aside_files(&self.path)
            .map(|files| files.len())
            .map_err(|error| format!("{error}"))
    }
}

/// Opens the collection of the file in `folder` (the settings file's).
pub fn open(folder: &Path) -> (ContextCollection, Opened) {
    open_with(folder, Arc::new(|| chrono::Local::now().naive_local()))
}

/// [`open`] with `clock` for the name of a file set aside.
pub fn open_with(folder: &Path, clock: Clock) -> (ContextCollection, Opened) {
    let file = ContextFile::in_folder(folder, clock);
    remove_stale_temporaries(file.path());
    let (collection, opened) = ContextCollection::load(Box::new(file));
    match &opened {
        Opened::Fresh | Opened::Read { .. } => {}
        Opened::Partly { kept, dropped } => log::warn!(
            "The collected context's file holds {dropped} pieces that can't be read; \
             {kept} stay"
        ),
        Opened::SetAside { place, reason } => log::error!(
            "The collected context's file was unreadable ({reason}); moved aside to {place}"
        ),
        Opened::Blocked { reason } => log::error!(
            "The collected context's file can't be used ({reason}); nothing is written in \
             this run"
        ),
    }
    (collection, opened)
}

#[cfg(test)]
mod tests;

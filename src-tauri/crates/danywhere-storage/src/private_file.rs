//! Writing a private file of the app's data folder: atomically, readable
//! and writable by the user only, and setting aside a file that can't be
//! read, so that it is never overwritten unread. The settings file
//! (`settings_disk`) and the collected context's file (`context_file`)
//! are written this way.

use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::NaiveDateTime;

/// The time in the names of the files set aside (and of the settings'
/// backups).
pub(crate) const STAMP: &str = "%Y%m%d-%H%M%S";

/// The file's name without its extension, and the extension with its dot.
pub(crate) fn name_parts(path: &Path) -> (String, String) {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "settings".to_string());
    let extension = path
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()))
        .unwrap_or_default();
    (stem, extension)
}

pub(crate) fn folder_of(path: &Path) -> &Path {
    path.parent().unwrap_or_else(|| Path::new("."))
}

/// Moves an unreadable file to a name of its own beside it, with the time
/// in it (`history.db` becomes `history.unreadable-20261205-041500.db`); a
/// file already there keeps its name. For every file of the app's data
/// folder that must never be overwritten unread.
pub(crate) fn set_aside(path: &Path, now: NaiveDateTime) -> std::io::Result<PathBuf> {
    let (stem, extension) = name_parts(path);
    let stamp = now.format(STAMP);
    let mut target = folder_of(path).join(format!("{stem}.unreadable-{stamp}{extension}"));
    let mut count = 1;
    while target.exists() {
        count += 1;
        target = folder_of(path).join(format!("{stem}.unreadable-{stamp}-{count}{extension}"));
    }
    std::fs::rename(path, &target)?;
    Ok(target)
}

/// Removes every file [`set_aside`] made of `path`, of any run
/// ([`set_aside_files`]), each durably, and says how many went.
pub(crate) fn remove_set_aside(path: &Path) -> std::io::Result<usize> {
    let files = set_aside_files(path)?;
    for file in &files {
        remove_durably(file)?;
    }
    Ok(files.len())
}

/// Every file [`set_aside`] made of `path`, of any run
/// (`<stem>.unreadable-<stamp>[-<count>]<extension>` beside it). A folder
/// that isn't there holds none; a folder of such a name is left out.
pub(crate) fn set_aside_files(path: &Path) -> std::io::Result<Vec<PathBuf>> {
    let (stem, extension) = name_parts(path);
    let prefix = format!("{stem}.unreadable-");
    let entries = match std::fs::read_dir(folder_of(path)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let stamp_and_count = name
            .strip_prefix(&prefix)
            .and_then(|rest| rest.strip_suffix(&extension));
        let is_stamp = stamp_and_count.is_some_and(|middle| {
            !middle.is_empty() && middle.chars().all(|c| c.is_ascii_digit() || c == '-')
        });
        if is_stamp && entry.file_type()?.is_file() {
            files.push(entry.path());
        }
    }
    Ok(files)
}

/// What a path is, for [`FileRights::restrict`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
}

/// Who may read a file of the app's data folder: the system's rights, or
/// a test's stand-in for a file system without them.
pub trait FileRights: Send + Sync {
    /// Makes `path` readable and writable by its owner only (`0600`, a
    /// folder `0700`) where others may reach it now; says whether it
    /// changed anything.
    fn restrict(&self, path: &Path, kind: Kind) -> std::io::Result<bool>;
}

/// The system's rights.
pub struct SystemRights;

/// On Windows the app's data folder lies in the user's profile, whose
/// rights (the user, SYSTEM and the administrators) every file in it
/// inherits; other users can't read it, so nothing is changed there.
impl FileRights for SystemRights {
    #[cfg(unix)]
    fn restrict(&self, path: &Path, kind: Kind) -> std::io::Result<bool> {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::symlink_metadata(path)?.permissions().mode();
        if mode & 0o077 == 0 {
            return Ok(false);
        }
        let private = match kind {
            Kind::File => 0o600,
            Kind::Folder => 0o700,
        };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(private))?;
        Ok(true)
    }

    #[cfg(not(unix))]
    fn restrict(&self, _path: &Path, _kind: Kind) -> std::io::Result<bool> {
        Ok(false)
    }
}

/// Creates the file at `path`, which must not exist, readable and
/// writable by the user only from the start.
pub(crate) fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

pub(crate) fn temporary_for(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    folder_of(path).join(format!(".{name}.{}.tmp", std::process::id()))
}

/// Removes temporary files of earlier runs that ended while writing.
pub(crate) fn remove_stale_temporaries(path: &Path) {
    let Some(name) = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
    else {
        return;
    };
    let prefix = format!(".{name}.");
    let Ok(entries) = std::fs::read_dir(folder_of(path)) else {
        return;
    };
    for entry in entries.flatten() {
        let entry_name = entry.file_name().to_string_lossy().into_owned();
        if entry_name.starts_with(&prefix) && entry_name.ends_with(".tmp") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Writes `bytes` into a temporary file beside `path`, readable by the user
/// only, flushes it to the disk and renames it over `path`.
pub(crate) fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let folder = folder_of(path);
    create_private_folder(folder)?;
    let temporary = temporary_for(path);
    let _ = std::fs::remove_file(&temporary);
    let written = create_private(&temporary)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&temporary, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
        return written;
    }
    // The rename itself reaches the disk with the folder.
    sync_folder(folder);
    Ok(())
}

/// Creates `folder` if it is missing, for the user only.
pub(crate) fn create_private_folder(folder: &Path) -> std::io::Result<()> {
    if folder.is_dir() {
        return Ok(());
    }
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(folder)
}

/// Removes the file at `path`; a file that isn't there counts as removed.
/// The removal reaches the disk with the folder.
pub(crate) fn remove_durably(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    sync_folder(folder_of(path));
    Ok(())
}

/// Flushes a folder's entries (a rename, a removal) to the disk, where the
/// system lets a folder be opened for it.
fn sync_folder(folder: &Path) {
    #[cfg(unix)]
    if let Ok(folder) = std::fs::File::open(folder) {
        let _ = folder.sync_all();
    }
    #[cfg(not(unix))]
    let _ = folder;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[cfg(unix)]
    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// The temporary file is the one a write fills: it is for the user from
    /// its creation on, before a byte is in it.
    #[cfg(unix)]
    #[test]
    fn the_temporary_file_is_for_the_user_from_its_creation() {
        let dir = tempfile::TempDir::new().unwrap();
        let temporary = dir.path().join(".settings_store.json.1.tmp");
        let file = create_private(&temporary).unwrap();
        assert_eq!(mode_of(&temporary), 0o600);
        drop(file);
    }

    #[cfg(unix)]
    #[test]
    fn the_system_closes_what_others_may_reach_and_says_so() {
        let dir = tempfile::TempDir::new().unwrap();
        let file = dir.path().join("settings_store.json");
        std::fs::write(&file, b"{}").unwrap();
        set_mode(&file, 0o664);
        let folder = dir.path().join("settings-backups");
        std::fs::create_dir(&folder).unwrap();
        set_mode(&folder, 0o755);

        assert!(SystemRights.restrict(&file, Kind::File).unwrap());
        assert!(SystemRights.restrict(&folder, Kind::Folder).unwrap());
        assert_eq!(mode_of(&file), 0o600);
        assert_eq!(mode_of(&folder), 0o700);
        assert!(
            !SystemRights.restrict(&file, Kind::File).unwrap(),
            "nothing to do"
        );
    }

    /// A file the user made only less open stays as it is.
    #[cfg(unix)]
    #[test]
    fn a_file_closed_further_stays_as_it_is() {
        let dir = tempfile::TempDir::new().unwrap();
        let file = dir.path().join("settings_store.json");
        std::fs::write(&file, b"{}").unwrap();
        set_mode(&file, 0o400);

        assert!(!SystemRights.restrict(&file, Kind::File).unwrap());
        assert_eq!(mode_of(&file), 0o400);
    }
}

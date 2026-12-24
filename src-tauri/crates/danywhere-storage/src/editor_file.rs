//! The editor's file (`editor_sheet.json`, beside the settings file): the
//! core's [`SheetFile`] on the disk, and the opening of the sheet from it.
//!
//! It holds what the person writes, so it is kept as one copy only, written
//! atomically and readable by the user only (`private_file`), and removed
//! with its last character. One nothing can be read from is set aside
//! (`editor_sheet.unreadable-20261224-101500.json`), never written over. An
//! older version, which has no editor, leaves the file as it is.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use danywhere_core::editor_sheet::{EditorSheet, SheetFile};

use crate::private_file::{
    read_retrying, remove_durably, remove_stale_temporaries, set_aside, set_aside_files,
    write_atomically,
};
use crate::settings_disk::Clock;

/// The file's name, in the folder of the settings file.
pub const FILE_NAME: &str = "editor_sheet.json";

/// The file `editor_sheet.json` in a folder.
struct EditorFile {
    path: PathBuf,
    /// The local time, for the name of a file set aside.
    clock: Clock,
}

impl SheetFile for EditorFile {
    fn read(&self) -> Result<Option<Vec<u8>>, String> {
        read_retrying(&self.path).map_err(|error| error.to_string())
    }

    fn write(&self, bytes: &[u8]) -> Result<(), String> {
        write_atomically(&self.path, bytes).map_err(|error| error.to_string())
    }

    fn remove(&self) -> Result<(), String> {
        remove_durably(&self.path).map_err(|error| error.to_string())
    }

    fn set_aside(&self) -> Result<String, String> {
        set_aside(&self.path, (self.clock)())
            .map(|place| place.display().to_string())
            .map_err(|error| error.to_string())
    }

    /// The time in their names says which one is the newest.
    fn set_aside_before(&self) -> Option<String> {
        set_aside_files(&self.path)
            .ok()?
            .into_iter()
            .max()
            .map(|place| place.display().to_string())
    }
}

/// Opens the sheet of the file in `folder` (the settings file's).
pub fn open(folder: &Path) -> EditorSheet {
    let path = folder.join(FILE_NAME);
    remove_stale_temporaries(&path);
    EditorSheet::open(Box::new(EditorFile {
        path,
        clock: Arc::new(|| chrono::Local::now().naive_local()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::editor_sheet::Sheet;

    fn sheet(text: &str) -> Sheet {
        Sheet {
            title: "Mail an Anna".into(),
            text: text.into(),
        }
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn the_sheet_comes_back_from_the_disk_and_leaves_no_copy_once_it_is_empty() {
        let dir = tempfile::TempDir::new().unwrap();
        // The folder too is made with the first character.
        let folder = dir.path().join("data");
        let kept = open(&folder);
        for text in ["H", "Ha", "Hallo Anna,\n😀"] {
            kept.keep(sheet(text), None).unwrap();
            assert_eq!(open(&folder).view().sheet, sheet(text));
            assert_eq!(names(&folder), [FILE_NAME]);
        }
        kept.keep(Sheet::default(), Some(sheet("x"))).unwrap();
        assert!(names(&folder).is_empty());
        assert!(open(&folder).view().sheet.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_reads_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::TempDir::new().unwrap();
        let kept = open(dir.path());
        for text in ["one", "one two"] {
            kept.keep(sheet(text), None).unwrap();
            let file = std::fs::metadata(dir.path().join(FILE_NAME)).unwrap();
            assert_eq!(file.permissions().mode() & 0o777, 0o600);
        }
    }

    /// A crash in the middle of a write leaves the temporary file; the sheet
    /// of before is whole, and the next start takes the rest away.
    #[test]
    fn a_crash_while_it_is_written_leaves_the_last_sheet_and_no_rest() {
        let dir = tempfile::TempDir::new().unwrap();
        open(dir.path()).keep(sheet("whole"), None).unwrap();
        let half = dir.path().join(format!(
            ".{FILE_NAME}.{}.7.tmp",
            std::process::id().wrapping_add(1)
        ));
        std::fs::write(&half, b"{\"text\":\"who").unwrap();
        assert_eq!(open(dir.path()).view().sheet, sheet("whole"));
        assert_eq!(names(dir.path()), [FILE_NAME]);
    }

    #[test]
    fn an_unreadable_file_stays_beside_it() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join(FILE_NAME), b"{\"text\":\"cut o").unwrap();
        let kept = open(dir.path());
        let place = kept.view().set_aside.unwrap();
        assert_eq!(std::fs::read(&place).unwrap(), b"{\"text\":\"cut o");
        kept.keep(sheet("new"), None).unwrap();
        assert_eq!(open(dir.path()).view().sheet, sheet("new"));
        assert_eq!(names(dir.path()).len(), 2);
    }

    /// Nobody opened the editor in the run that set the file aside: the next
    /// one says it still, the newest where there are several.
    #[test]
    fn a_file_set_aside_in_an_earlier_run_is_named() {
        let dir = tempfile::TempDir::new().unwrap();
        for stamp in ["20261224-101500", "20270103-080000", "20261231-235959"] {
            let name = format!("editor_sheet.unreadable-{stamp}.json");
            std::fs::write(dir.path().join(name), b"cut o").unwrap();
        }
        let place = open(dir.path()).view().set_aside.unwrap();
        assert!(place.ends_with("editor_sheet.unreadable-20270103-080000.json"));
    }
}

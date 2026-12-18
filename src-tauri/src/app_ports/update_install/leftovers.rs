//! DanyWhere: the system's temporary folder as the core's `TempFolder`, and
//! the round at each start that removes what an update of DanyWhere left
//! there (`danywhere_core::updates::leftovers`: the folder of the updater's
//! installer on Windows, which nothing else removes).

use std::path::PathBuf;

use danywhere_core::updates::leftovers::{self, FolderEntry, TempFolder};
use log::{debug, info, warn};

/// A folder on disk as the temporary folder.
pub(crate) struct SystemTemp {
    root: PathBuf,
}

impl SystemTemp {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self { root }
    }
}

impl TempFolder for SystemTemp {
    fn folders(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return Vec::new();
        };
        entries
            .flatten()
            // `file_type` doesn't follow a link, so a link or junction to a
            // folder is no folder here.
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect()
    }

    fn entries(&self, folder: &str) -> Option<Vec<FolderEntry>> {
        let entries = std::fs::read_dir(self.root.join(folder)).ok()?;
        let mut found = Vec::new();
        for entry in entries {
            let entry = entry.ok()?;
            let name = entry.file_name().into_string().ok()?;
            let is_file = entry.file_type().ok()?.is_file();
            found.push(FolderEntry { name, is_file });
        }
        Some(found)
    }

    fn remove(&self, folder: &str, files: &[String]) -> Result<(), String> {
        let dir = self.root.join(folder);
        for file in files {
            std::fs::remove_file(dir.join(file)).map_err(|error| error.to_string())?;
        }
        // Only an empty folder goes: what came in since it was looked at stays.
        std::fs::remove_dir(&dir).map_err(|error| error.to_string())
    }
}

/// Removes, on a thread of its own, what updates of `app` to `running` or
/// before left in the system's temporary folder, and tries again what is
/// still held (an installer that is ending as this version starts).
pub(crate) fn remove_in_background(app: String, running: String) {
    let temp = SystemTemp::new(std::env::temp_dir());
    let spawned = std::thread::Builder::new()
        .name("update-leftovers".into())
        .spawn(move || {
            let mut pauses = leftovers::AGAIN_AFTER.iter();
            loop {
                let tidied = leftovers::tidy(&temp, &app, &running);
                for name in &tidied.removed {
                    info!("Updates: removed {name} from the temporary folder, left by an update");
                }
                if tidied.failed.is_empty() {
                    return;
                }
                let Some(pause) = pauses.next() else {
                    for (name, why) in &tidied.failed {
                        warn!("Updates: couldn't remove {name} from the temporary folder: {why}");
                    }
                    return;
                };
                for (name, why) in &tidied.failed {
                    debug!("Updates: {name} isn't removed yet ({why}); tried again");
                }
                std::thread::sleep(*pause);
            }
        });
    if let Err(error) = spawned {
        warn!("Updates: no thread to remove what an update left: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "DanyWhere";

    fn folder_with(root: &std::path::Path, name: &str, files: &[&str]) {
        std::fs::create_dir(root.join(name)).unwrap();
        for file in files {
            std::fs::write(root.join(name).join(file), b"x").unwrap();
        }
    }

    fn names(root: &std::path::Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(root)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn on_disk_only_the_updaters_folders_of_done_updates_go() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        folder_with(
            root,
            "DanyWhere-0.99.0-updater-Ab3xQ9",
            &["DanyWhere-0.99.0-installer.exe"],
        );
        folder_with(
            root,
            "DanyWhere-0.98.0-updater-zzzzzz",
            &["DanyWhere-0.98.0-installer.msi"],
        );
        folder_with(
            root,
            "DanyWhere-0.99.0-updater-keepme",
            &["DanyWhere-0.99.0-installer.exe", "mine.txt"],
        );
        folder_with(
            root,
            "DanyWhere-1.0.0-updater-later1",
            &["DanyWhere-1.0.0-installer.exe"],
        );
        folder_with(root, "other", &["DanyWhere-0.99.0-installer.exe"]);
        std::fs::write(root.join("DanyWhere-0.99.0-updater-file01"), b"x").unwrap();

        let tidied = leftovers::tidy(&SystemTemp::new(root.to_path_buf()), APP, "0.99.0");

        let mut removed = tidied.removed.clone();
        removed.sort();
        assert_eq!(
            removed,
            vec![
                "DanyWhere-0.98.0-updater-zzzzzz",
                "DanyWhere-0.99.0-updater-Ab3xQ9"
            ]
        );
        assert!(tidied.failed.is_empty(), "{:?}", tidied.failed);
        assert_eq!(
            names(root),
            vec![
                "DanyWhere-0.99.0-updater-file01",
                "DanyWhere-0.99.0-updater-keepme",
                "DanyWhere-1.0.0-updater-later1",
                "other"
            ]
        );
        assert_eq!(
            names(&root.join("DanyWhere-0.99.0-updater-keepme")),
            vec!["DanyWhere-0.99.0-installer.exe", "mine.txt"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_named_as_the_updaters_folder_is_never_followed() {
        let root = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        std::fs::write(
            elsewhere.path().join("DanyWhere-0.99.0-installer.exe"),
            b"x",
        )
        .unwrap();
        std::os::unix::fs::symlink(
            elsewhere.path(),
            root.path().join("DanyWhere-0.99.0-updater-Ab3xQ9"),
        )
        .unwrap();

        let tidied = leftovers::tidy(&SystemTemp::new(root.path().to_path_buf()), APP, "0.99.0");

        assert!(tidied.removed.is_empty());
        assert_eq!(
            names(elsewhere.path()),
            vec!["DanyWhere-0.99.0-installer.exe"]
        );
    }
}

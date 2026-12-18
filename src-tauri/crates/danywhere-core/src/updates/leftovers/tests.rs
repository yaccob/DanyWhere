use super::*;
use std::cell::RefCell;
use std::collections::BTreeMap;

const APP: &str = "DanyWhere";

/// A temporary folder in memory: each folder with what it holds, and the
/// folders whose removal fails.
#[derive(Default)]
struct FakeTemp {
    folders: RefCell<BTreeMap<String, Option<Vec<FolderEntry>>>>,
    held: Vec<String>,
    asked: RefCell<Vec<(String, Vec<String>)>>,
}

impl FakeTemp {
    fn with(mut self, name: &str, entries: Vec<FolderEntry>) -> Self {
        self.folders
            .get_mut()
            .insert(name.to_string(), Some(entries));
        self
    }

    fn unreadable(mut self, name: &str) -> Self {
        self.folders.get_mut().insert(name.to_string(), None);
        self
    }

    fn holding(mut self, name: &str) -> Self {
        self.held.push(name.to_string());
        self
    }

    fn left(&self) -> Vec<String> {
        self.folders.borrow().keys().cloned().collect()
    }
}

impl TempFolder for FakeTemp {
    fn folders(&self) -> Vec<String> {
        self.left()
    }

    fn entries(&self, folder: &str) -> Option<Vec<FolderEntry>> {
        self.folders.borrow().get(folder).cloned().flatten()
    }

    fn remove(&self, folder: &str, files: &[String]) -> Result<(), String> {
        self.asked
            .borrow_mut()
            .push((folder.to_string(), files.to_vec()));
        if self.held.iter().any(|held| held == folder) {
            return Err("in use".into());
        }
        self.folders.borrow_mut().remove(folder);
        Ok(())
    }
}

fn nsis(version: &str) -> Vec<FolderEntry> {
    vec![FolderEntry::file(&format!("{APP}-{version}-installer.exe"))]
}

#[test]
fn the_folder_of_the_update_just_installed_goes_and_nothing_else() {
    let temp = FakeTemp::default()
        .with("DanyWhere-0.99.0-updater-Ab3xQ9", nsis("0.99.0"))
        .with("some-other-program", vec![FolderEntry::file("a.txt")])
        .with("tauri_current_app1x2y3z", vec![])
        .with("Handy-0.99.0-updater-Ab3xQ9", nsis("0.99.0"));
    let tidied = tidy(&temp, APP, "0.99.0");
    assert_eq!(tidied.removed, vec!["DanyWhere-0.99.0-updater-Ab3xQ9"]);
    assert!(tidied.failed.is_empty());
    assert_eq!(
        temp.left(),
        vec![
            "Handy-0.99.0-updater-Ab3xQ9",
            "some-other-program",
            "tauri_current_app1x2y3z"
        ]
    );
    assert_eq!(
        *temp.asked.borrow(),
        vec![(
            "DanyWhere-0.99.0-updater-Ab3xQ9".to_string(),
            vec!["DanyWhere-0.99.0-installer.exe".to_string()]
        )]
    );
}

#[test]
fn the_folders_of_every_earlier_update_go_too() {
    let temp = FakeTemp::default()
        .with("DanyWhere-0.10.1-updater-aaaaaa", nsis("0.10.1"))
        .with(
            "DanyWhere-0.11.0-updater-bbbbbb",
            vec![FolderEntry::file("DanyWhere-0.11.0-installer.msi")],
        )
        .with("DanyWhere-0.99.0-updater-cccccc", nsis("0.99.0"));
    let tidied = tidy(&temp, APP, "0.99.0");
    assert_eq!(
        tidied.removed,
        vec![
            "DanyWhere-0.10.1-updater-aaaaaa",
            "DanyWhere-0.11.0-updater-bbbbbb",
            "DanyWhere-0.99.0-updater-cccccc"
        ]
    );
    assert!(temp.left().is_empty());
}

#[test]
fn a_newer_versions_folder_stays_since_that_update_isnt_done() {
    let temp = FakeTemp::default()
        .with("DanyWhere-1.0.0-updater-cccccc", nsis("1.0.0"))
        .with("DanyWhere-0.99.1-updater-dddddd", nsis("0.99.1"));
    let tidied = tidy(&temp, APP, "0.99.0");
    assert!(tidied.removed.is_empty());
    assert_eq!(temp.left().len(), 2);
    assert!(temp.asked.borrow().is_empty());
}

#[test]
fn a_folder_that_holds_anything_else_stays() {
    let cases: Vec<(&str, Vec<FolderEntry>)> = vec![
        (
            "a file of the person's beside the installer",
            vec![
                FolderEntry::file("DanyWhere-0.99.0-installer.exe"),
                FolderEntry::file("notes.txt"),
            ],
        ),
        (
            "a folder inside",
            vec![
                FolderEntry::file("DanyWhere-0.99.0-installer.exe"),
                FolderEntry::other("sub"),
            ],
        ),
        (
            "a link named as the installer",
            vec![FolderEntry::other("DanyWhere-0.99.0-installer.exe")],
        ),
        (
            "another version's installer",
            vec![FolderEntry::file("DanyWhere-0.98.0-installer.exe")],
        ),
        (
            "another program's installer",
            vec![FolderEntry::file("Other-0.99.0-installer.exe")],
        ),
        (
            "an installer of another kind",
            vec![FolderEntry::file("DanyWhere-0.99.0-installer.bat")],
        ),
    ];
    for (case, entries) in cases {
        assert!(
            !removable("DanyWhere-0.99.0-updater-Ab3xQ9", &entries, APP, "0.99.0"),
            "{case}"
        );
    }
}

#[test]
fn what_a_zip_held_and_an_empty_folder_go() {
    for entries in [
        vec![FolderEntry::file("DanyWhere_0.99.0_x64-setup.exe")],
        vec![FolderEntry::file("DanyWhere_0.99.0_x64_en-US.msi")],
        vec![],
    ] {
        assert!(
            removable("DanyWhere-0.99.0-updater-Ab3xQ9", &entries, APP, "0.99.0"),
            "{entries:?}"
        );
    }
}

#[test]
fn only_a_name_exactly_the_updaters_counts() {
    for name in [
        "DanyWhere-0.99.0-updater-Ab3xQ",
        "DanyWhere-0.99.0-updater-Ab3xQ9z",
        "DanyWhere-0.99.0-updater-Ab3x.9",
        "DanyWhere-0.99.0-updater-",
        "danywhere-0.99.0-updater-Ab3xQ9",
        "DanyWhere-0.99-updater-Ab3xQ9",
        "DanyWhere--updater-Ab3xQ9",
        "DanyWhere-0.99.0-Ab3xQ9",
        "XDanyWhere-0.99.0-updater-Ab3xQ9",
        "DanyWhere-0.99.0-updater-Ab3xQ9-old",
        "DanyWhere- 0.99.0-updater-Ab3xQ9",
        "DanyWhere-v0.99.0-updater-Ab3xQ9",
        "DanyWhere-0.99.0+abc-updater-Ab3xQ9",
    ] {
        assert_eq!(folder_version(name, APP), None, "{name}");
        assert!(!removable(name, &nsis("0.99.0"), APP, "0.99.0"), "{name}");
    }
    assert_eq!(
        folder_version("DanyWhere-0.99.0-updater-Ab3xQ9", APP),
        Some("0.99.0")
    );
}

#[test]
fn a_pre_release_counts_by_its_order() {
    let name = "DanyWhere-1.0.0-beta.1-updater-Ab3xQ9";
    assert_eq!(folder_version(name, APP), Some("1.0.0-beta.1"));
    assert!(removable(name, &nsis("1.0.0-beta.1"), APP, "1.0.0"));
    assert!(removable(name, &nsis("1.0.0-beta.1"), APP, "1.0.0-beta.1"));
    assert!(!removable(
        name,
        &nsis("1.0.0-beta.1"),
        APP,
        "1.0.0-alpha.3"
    ));
}

#[test]
fn a_folder_held_or_unreadable_stays_and_is_said() {
    let temp = FakeTemp::default()
        .with("DanyWhere-0.99.0-updater-aaaaaa", nsis("0.99.0"))
        .unreadable("DanyWhere-0.98.0-updater-bbbbbb")
        .holding("DanyWhere-0.99.0-updater-aaaaaa");
    let tidied = tidy(&temp, APP, "0.99.0");
    assert!(tidied.removed.is_empty());
    assert_eq!(
        tidied.failed,
        vec![(
            "DanyWhere-0.99.0-updater-aaaaaa".to_string(),
            "in use".to_string()
        )]
    );
    assert_eq!(temp.left().len(), 2);
}

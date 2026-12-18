use super::*;
use std::fs;
use std::path::PathBuf;

/// Every name the app's log ever had, as each version wrote it.
const OLD_LOGS: [&str; 5] = [
    "danywhere.log",
    "handy.log",
    "danywhere_2026-12-15_10-00-00.log",
    "danywhere_2026-12-15_10-00-00_2.log",
    "danywhere_2026-12-17_23-59-59_10.log",
];

/// Files and folders beside the log that aren't the app's log.
const OTHERS: [&str; 13] = [
    "danywhere.log.mine",
    "mydanywhere.log",
    "danywhere.log.bak",
    "danywhere.txt",
    "handy.log.old",
    "danywhere-llm-host.log",
    "restart-after-update.txt",
    "danywhere_2026-12-15_10-00-00.log.bak",
    "danywhere_2026-12-15_10-00-00_1.log",
    "danywhere_2026-12-15_10-00-00_02.log",
    "danywhere_2026-12-15_10-00.log",
    "danywhere_yesterday.log",
    "settings_store.json",
];

struct Places {
    _root: tempfile::TempDir,
    logs: PathBuf,
    note: PathBuf,
}

fn places() -> Places {
    let root = tempfile::tempdir().unwrap();
    let logs = root.path().join("Logs").join("com.danywhere.app");
    let note = root.path().join("Data").join(NOTE_FILE);
    fs::create_dir_all(&logs).unwrap();
    Places {
        _root: root,
        logs,
        note,
    }
}

fn write(dir: &Path, name: &str) {
    fs::write(dir.join(name), format!("lines of {name}\n")).unwrap();
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn sorted(names: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    names.sort();
    names
}

/// By name alone: macOS and Windows keep one file for names that differ in
/// case only, so this one can't lie beside `danywhere.log` there.
#[test]
fn a_name_in_other_case_is_no_old_log() {
    assert!(is_old_log("danywhere.log"));
    assert!(!is_old_log("Danywhere.log"));
}

#[test]
fn the_first_start_removes_exactly_the_listed_files() {
    let places = places();
    for name in OLD_LOGS.iter().chain(OTHERS.iter()) {
        write(&places.logs, name);
    }

    let removal = remove_once(&places.logs, &places.note, true);

    assert_eq!(removal, Removal::Removed(OLD_LOGS.len()));
    assert_eq!(names_in(&places.logs), sorted(&OTHERS));
    for name in OTHERS {
        assert_eq!(
            fs::read_to_string(places.logs.join(name)).unwrap(),
            format!("lines of {name}\n")
        );
    }
    assert!(places.note.is_file());
}

#[test]
fn the_second_start_removes_nothing_not_even_the_new_log() {
    let places = places();
    for name in OLD_LOGS {
        write(&places.logs, name);
    }
    assert_eq!(
        remove_once(&places.logs, &places.note, true),
        Removal::Removed(OLD_LOGS.len())
    );
    for name in OLD_LOGS {
        write(&places.logs, name);
    }

    assert_eq!(
        remove_once(&places.logs, &places.note, true),
        Removal::DoneBefore
    );
    assert_eq!(names_in(&places.logs), sorted(&OLD_LOGS));
}

#[test]
fn folders_and_links_of_a_log_s_name_stay_and_their_targets_too() {
    let places = places();
    fs::create_dir(places.logs.join("danywhere.log")).unwrap();
    write(
        &places.logs.join("danywhere.log"),
        "danywhere_2026-12-15_10-00-00.log",
    );
    let outside = places._root.path().join("outside.log");
    fs::write(&outside, "not the app's\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, places.logs.join("handy.log")).unwrap();

    assert_eq!(
        remove_once(&places.logs, &places.note, true),
        Removal::Removed(0)
    );

    assert!(places
        .logs
        .join("danywhere.log")
        .join("danywhere_2026-12-15_10-00-00.log")
        .is_file());
    #[cfg(unix)]
    assert!(places.logs.join("handy.log").symlink_metadata().is_ok());
    assert_eq!(fs::read_to_string(&outside).unwrap(), "not the app's\n");
}

#[test]
fn a_new_installation_without_a_log_folder_starts_and_is_noted() {
    let places = places();
    fs::remove_dir(&places.logs).unwrap();

    assert_eq!(
        remove_once(&places.logs, &places.note, true),
        Removal::Removed(0)
    );
    assert!(places.note.is_file());
    assert!(!places.logs.exists());
}

#[test]
fn a_file_that_cannot_be_removed_leaves_no_note_and_the_next_start_tries_again() {
    let places = places();
    for name in OLD_LOGS {
        write(&places.logs, name);
    }
    let stuck = places.logs.join("danywhere_2026-12-15_10-00-00.log");

    let removal = remove_once_with(&places.logs, &places.note, true, |path| {
        if path == stuck {
            Err(std::io::Error::from(ErrorKind::PermissionDenied))
        } else {
            fs::remove_file(path)
        }
    });

    assert_eq!(
        removal,
        Removal::Failed {
            removed: OLD_LOGS.len() - 1,
            failed: 1,
            error: ErrorKind::PermissionDenied,
        }
    );
    assert!(!places.note.exists());
    assert_eq!(
        names_in(&places.logs),
        vec!["danywhere_2026-12-15_10-00-00.log".to_string()]
    );

    assert_eq!(
        remove_once(&places.logs, &places.note, true),
        Removal::Removed(1)
    );
    assert!(names_in(&places.logs).is_empty());
    assert!(places.note.is_file());
}

#[test]
fn a_note_that_cannot_be_written_has_the_next_start_try_again() {
    let places = places();
    write(&places.logs, "danywhere.log");
    // The note's folder is a file: the note can't be written.
    fs::write(places.note.parent().unwrap(), "in the way\n").unwrap();

    let removal = remove_once(&places.logs, &places.note, true);

    assert!(matches!(removal, Removal::Failed { removed: 1, .. }));
    assert!(!places.note.exists());
}

#[test]
fn windows_and_linux_remove_nothing_and_note_nothing() {
    let places = places();
    for name in OLD_LOGS {
        write(&places.logs, name);
    }

    assert_eq!(
        remove_once(&places.logs, &places.note, false),
        Removal::NotHere
    );
    assert_eq!(names_in(&places.logs), sorted(&OLD_LOGS));
    assert!(!places.note.exists());
}

#[test]
fn only_macos_had_the_lines() {
    assert_eq!(ON_THIS_SYSTEM, cfg!(target_os = "macos"));
}

#[test]
fn the_log_line_says_counts_only() {
    assert_eq!(log_line(&Removal::NotHere), None);
    assert_eq!(log_line(&Removal::DoneBefore), None);
    let (level, line) = log_line(&Removal::Removed(7)).unwrap();
    assert_eq!(level, log::Level::Info);
    assert_eq!(
        line,
        "Log file: removed 7 log files of earlier versions, once"
    );
    let (level, line) = log_line(&Removal::Failed {
        removed: 2,
        failed: 1,
        error: ErrorKind::PermissionDenied,
    })
    .unwrap();
    assert_eq!(level, log::Level::Warn);
    assert!(line.contains("removed 2 "), "{line}");
    assert!(line.contains("next start"), "{line}");
}

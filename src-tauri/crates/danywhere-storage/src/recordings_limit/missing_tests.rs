//! A settings file that reads but doesn't name a limit of History, beside
//! what an earlier run left: no recording and no entry goes until the
//! person chooses a limit. Without anything of an earlier run the file
//! gets a new installation's storage limit.

use std::path::Path;

use danywhere_core::profile_transfer::{self, KeyConflictChoice};
use danywhere_core::profiles::DEFAULT_PROFILE_ID;
use danywhere_core::settings::{self, reset, RecordingStorageLimit};
use serde_json::{json, Map, Value};

use super::order_tests::{changed, folder_with, released_files};
use super::unreadable_tests::{losses, nothing_lost, start, there, FILE_NAME};
use crate::reset_backup::ResetBackupFile;
use crate::settings_disk::SettingsDisk;

fn without_limits(settings: &mut Map<String, Value>) {
    assert!(settings.remove("recording_storage_limit").is_some());
    settings.remove("history_keep_for");
}

/// The storage limit a start with the folder `dir` reads.
fn limit_in(dir: &Path) -> RecordingStorageLimit {
    settings::load(&SettingsDisk::open(dir.join(FILE_NAME))).recording_storage_limit
}

/// The files of 0.8.0 to today, the limits' entries taken out; a limit
/// chosen afterwards deletes again.
#[test]
fn a_released_file_without_the_limits_deletes_nothing_until_one_is_chosen() {
    let mut lost = Vec::new();
    for (version, file) in released_files() {
        let dir = folder_with(&changed(&file, without_limits));
        lost.extend(losses(&version, dir.path()));
        let (disk, history) = start(dir.path());
        if settings::load(&*disk).recording_storage_limit != RecordingStorageLimit::Unlimited {
            lost.push(format!("{version}: not Unlimited afterwards"));
            continue;
        }
        settings::update(&*disk, |settings| {
            settings.recording_storage_limit = RecordingStorageLimit::Mb500;
            Ok(())
        })
        .unwrap();
        history.apply_storage_limit().unwrap();
        assert_eq!(there(dir.path(), &history), (5, 1), "{version}: chosen");
    }
    nothing_lost(lost);
}

/// A file from before 0.8, which knew how long recordings stay or how many
/// entries, and no storage limit.
#[test]
fn a_file_from_before_the_storage_limit_deletes_nothing() {
    let (_, file) = released_files().remove(0);
    let mut lost = Vec::new();
    for period in [
        Some("never"),
        Some("preserve_limit"),
        Some("days3"),
        Some("weeks2"),
        Some("months3"),
        None,
    ] {
        let dir = folder_with(&changed(&file, |settings| {
            without_limits(settings);
            settings.remove("settings_schema_version");
            settings.insert("history_limit".into(), json!(5));
            settings.remove("recording_retention_period");
            if let Some(period) = period {
                settings.insert("recording_retention_period".into(), json!(period));
            }
        }));
        lost.extend(losses(&format!("kept {period:?}"), dir.path()));
    }
    nothing_lost(lost);
}

/// Each thing an earlier run leaves is enough by itself; without any, a
/// file brought to a new computer gets the default, and the next start,
/// beside the backup this one made, keeps it.
#[test]
fn anything_of_an_earlier_run_beside_the_file_is_enough() {
    let (_, file) = released_files().pop().unwrap();
    let contents = changed(&file, without_limits);
    let mut wrong = Vec::new();
    for left in [
        "history.db",
        "recordings/handy-1.opus",
        "settings-backups/settings_store.20261201-120000.json",
        "collected_context.json",
        "history.unreadable-1.db",
        "settings_store.unreadable-1.json",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(left);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
        std::fs::write(dir.path().join(FILE_NAME), &contents).unwrap();
        for turn in ["first", "second"] {
            let limit = limit_in(dir.path());
            if limit != RecordingStorageLimit::Unlimited {
                wrong.push(format!("{left}, {turn} start: {limit:?}"));
            }
        }
    }
    nothing_lost(wrong);

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE_NAME), &contents).unwrap();
    for turn in ["first", "second"] {
        let limit = limit_in(dir.path());
        assert_eq!(limit, RecordingStorageLimit::Mb500, "{turn} start");
    }
}

/// Whatever reads the file first: a change, the import of a profile, a
/// reset of every setting, and the reset taken back.
#[test]
fn a_change_an_import_a_reset_and_its_way_back_delete_nothing() {
    type Step = fn(&SettingsDisk, &ResetBackupFile);
    let change: Step = |disk, _| {
        settings::update(disk, |settings| {
            settings.debug_mode = !settings.debug_mode;
            Ok(())
        })
        .unwrap();
    };
    let import: Step = |disk, _| {
        let elsewhere = settings::get_default_settings();
        let text = profile_transfer::export_text(&elsewhere, DEFAULT_PROFILE_ID, None).unwrap();
        assert!(!text.contains("recording_storage_limit"));
        let (profile, key) = profile_transfer::read_import(&text, None).unwrap();
        settings::update(disk, |settings| {
            let count = settings.profiles.len();
            let ask = KeyConflictChoice::Ask;
            profile_transfer::apply_import(settings, profile, key, ask, "Standard", 7);
            assert_eq!(settings.profiles.len(), count + 1);
            Ok(())
        })
        .unwrap();
    };
    let reset: Step = |disk, backup| {
        reset::reset_all(disk, backup, 1_797_900_000_000, &|_| false).unwrap();
    };
    let reset_and_back: Step = |disk, backup| {
        reset::reset_all(disk, backup, 1_797_900_000_000, &|_| false).unwrap();
        reset::restore(disk, backup, &|_| false).unwrap();
    };
    let steps = [
        ("a change", change),
        ("an import", import),
        ("a reset", reset),
        ("a reset and its way back", reset_and_back),
    ];
    let (_, file) = released_files().pop().unwrap();
    let mut lost = Vec::new();
    for (name, step) in steps {
        let dir = folder_with(&changed(&file, without_limits));
        let path = dir.path().join(FILE_NAME);
        let disk = SettingsDisk::open(&path);
        step(&disk, &ResetBackupFile::beside(&path));
        disk.finish().unwrap();
        drop(disk);
        lost.extend(losses(name, dir.path()));
    }
    nothing_lost(lost);
}

/// A backup without the limits, put in the file's place by hand and by the
/// start that finds the file unreadable.
#[test]
fn a_backup_without_the_limits_deletes_nothing() {
    let (_, file) = released_files().pop().unwrap();
    let contents = changed(&file, without_limits);
    let mut lost = Vec::new();
    for (name, in_place) in [("by hand", &contents[..]), ("by the start", &b"{"[..])] {
        let dir = folder_with(in_place);
        let backups = dir.path().join("settings-backups");
        std::fs::create_dir(&backups).unwrap();
        let backup = backups.join("settings_store.20261201-120000.json");
        std::fs::write(backup, &contents).unwrap();
        lost.extend(losses(name, dir.path()));
    }
    nothing_lost(lost);
}

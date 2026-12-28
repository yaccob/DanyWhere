//! More ways a limit nobody chose could delete something: old versions'
//! files with damage in them, a settings file that went missing, and the
//! order in which a start, its conversion and a dictation come.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Utc;
use danywhere_core::history_clear::{ClearRequest, ClearScope};
use danywhere_core::history_keep::HistoryKeepFor;
use danywhere_core::settings::{self, RecordingStorageLimit};
use serde_json::{json, Map, Value};

use super::unreadable_tests::{
    dictation, earlier_run, edit, losses, nothing_lost, start, there, unreadable_values, ENTRIES,
    FILE_NAME, MB,
};
use crate::settings_disk::{Opened, SettingsDisk};

/// Each released version's settings file (`settings-files/`), by its name.
/// All of them hold "1 GB".
pub(super) fn released_files() -> Vec<(String, Value)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("settings-files");
    let mut files: Vec<(String, Value)> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| {
            let entry = entry.unwrap();
            let bytes = std::fs::read(entry.path().join(FILE_NAME)).ok()?;
            let name = entry.file_name().into_string().unwrap();
            Some((name, serde_json::from_slice(&bytes).unwrap()))
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(files.len() > 10, "the released files are there");
    files
}

/// An [`earlier_run`]'s folder over 1 GB, with `contents` as the settings
/// file and no backup.
pub(super) fn folder_with(contents: &[u8]) -> tempfile::TempDir {
    let dir = earlier_run();
    for recording in std::fs::read_dir(dir.path().join("recordings")).unwrap() {
        let file = std::fs::File::options()
            .write(true)
            .open(recording.unwrap().path())
            .unwrap();
        file.set_len(600 * MB).unwrap();
    }
    std::fs::remove_dir_all(dir.path().join("settings-backups")).unwrap();
    std::fs::write(dir.path().join(FILE_NAME), contents).unwrap();
    dir
}

/// `file` with `change` made to its settings.
pub(super) fn changed(file: &Value, change: impl FnOnce(&mut Map<String, Value>)) -> Vec<u8> {
    let mut file = file.clone();
    change(file["settings"].as_object_mut().unwrap());
    file.to_string().into_bytes()
}

#[test]
fn every_released_file_deletes_by_its_own_limit_while_it_is_whole() {
    for (version, file) in released_files() {
        let dir = folder_with(&changed(&file, |settings| {
            settings.insert("history_keep_for".into(), json!("forever"));
        }));
        let (_disk, history) = start(dir.path());
        assert_eq!(there(dir.path(), &history), (4, 1), "{version}: 1 GB");
    }
}

/// The limit damaged alone, and beside another entry of another kind.
#[test]
fn a_released_file_with_damaged_entries_deletes_nothing() {
    let mut lost = Vec::new();
    for (turn, (version, file)) in released_files().into_iter().enumerate() {
        for (index, value) in unreadable_values().into_iter().enumerate() {
            // Each value with several files, each file with several values.
            if (index + turn) % 4 != 0 {
                continue;
            }
            let other = ["paste_method", "bindings", "profiles", "history_limit"][turn % 4];
            let contents = changed(&file, |settings| {
                settings.insert("recording_storage_limit".into(), value.clone());
                if settings.contains_key("history_keep_for") {
                    settings.insert("history_keep_for".into(), value.clone());
                }
                if turn % 2 == 0 {
                    settings.insert(other.into(), json!("25 of a newer version"));
                }
            });
            let dir = folder_with(&contents);
            lost.extend(losses(&format!("{version} {value} {other}"), dir.path()));
        }
    }
    nothing_lost(lost);
}

/// The limit's entry is gone and another one can't be read: the file is
/// damaged, so nobody knows whether it held one.
#[test]
fn a_missing_limit_in_a_damaged_file_deletes_nothing() {
    let mut lost = Vec::new();
    for (version, file) in released_files() {
        let contents = changed(&file, |settings| {
            let limit = settings.remove("recording_storage_limit").unwrap();
            settings.insert("recording_storage_limjt".into(), limit);
            settings.remove("history_keep_for");
            settings.insert("sound_theme".into(), json!(5));
        });
        let dir = folder_with(&contents);
        lost.extend(losses(&version, dir.path()));
    }
    nothing_lost(lost);
}

#[test]
fn a_released_file_cut_off_anywhere_deletes_nothing() {
    let mut lost = Vec::new();
    for (turn, (version, file)) in released_files().into_iter().enumerate() {
        let whole = serde_json::to_vec_pretty(&file).unwrap();
        for part in [1 + 4 * turn, 50 + 4 * turn] {
            let cut = whole.len() * part / 100;
            let dir = folder_with(&whole[..cut]);
            lost.extend(losses(&format!("{version} cut at {part} %"), dir.path()));
        }
        // Only the last bracket is missing.
        let dir = folder_with(&whole[..whole.len() - 1]);
        lost.extend(losses(&format!("{version} without its end"), dir.path()));
    }
    nothing_lost(lost);
}

/// The file reads, but holds no single setting: no version writes that.
#[test]
fn a_file_whose_settings_are_empty_deletes_nothing() {
    let dir = folder_with(br#"{"settings": {}}"#);
    nothing_lost(losses("settings {}", dir.path()));
}

/// The settings file is gone and History is still there: taken to another
/// computer without it, deleted by hand, or a link whose disk isn't there.
#[test]
fn a_missing_settings_file_beside_a_history_deletes_nothing() {
    let mut lost = Vec::new();
    let backups = |dir: &Path| dir.join("settings-backups");

    let dir = earlier_run();
    std::fs::remove_file(dir.path().join(FILE_NAME)).unwrap();
    lost.extend(losses("deleted", dir.path()));

    let dir = earlier_run();
    std::fs::remove_file(dir.path().join(FILE_NAME)).unwrap();
    std::fs::remove_dir_all(backups(dir.path())).unwrap();
    lost.extend(losses("only History taken along", dir.path()));

    #[cfg(unix)]
    {
        let dir = earlier_run();
        std::fs::remove_file(dir.path().join(FILE_NAME)).unwrap();
        std::fs::remove_dir_all(backups(dir.path())).unwrap();
        std::os::unix::fs::symlink("/nowhere/at/all.json", dir.path().join(FILE_NAME)).unwrap();
        lost.extend(losses("a link to nothing", dir.path()));
    }
    nothing_lost(lost);
}

/// Where nothing of an earlier run is there, the defaults hold as before.
#[test]
fn a_new_installation_keeps_its_limits() {
    let dir = tempfile::tempdir().unwrap();
    let (disk, history) = start(dir.path());
    assert_eq!(disk.opened(), &Opened::Fresh);
    let settings = settings::load(&*disk);
    assert_eq!(
        settings.recording_storage_limit,
        RecordingStorageLimit::Mb500
    );
    let mut stored = None;
    crate::history_clear::at_start(&history, disk.new_installation(), |keep| {
        stored = Some(keep);
        Ok(())
    });
    assert_eq!(stored, Some(HistoryKeepFor::Days90));
}

/// A start set the unreadable file aside and ended; the next finds no
/// file, and must not take the computer for a new one either, whose
/// entries go after 90 days.
#[test]
fn a_file_set_aside_is_no_new_installation() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE_NAME), "{").unwrap();
    drop(SettingsDisk::open(dir.path().join(FILE_NAME)));
    let (disk, history) = start(dir.path());
    assert_eq!(disk.opened(), &Opened::Fresh);
    crate::history_clear::at_start(&history, disk.new_installation(), |keep| {
        panic!("a new installation's {keep:?} for a file set aside")
    });
}

/// The first dictation of a start ends before the start converted the WAV
/// recordings of an earlier version: as Opus they fit the limit, so none
/// may go for the size it has only until then.
#[test]
fn a_dictation_before_the_conversion_ends_deletes_no_wav_recording() {
    let dir = earlier_run();
    let recordings = dir.path().join("recordings");
    edit(dir.path(), |settings| {
        settings.insert("recording_storage_limit".into(), json!("mb_500"));
    });
    // The first start of the version that converts them: not converted yet.
    let (disk, history) = super::unreadable_tests::start_without_background(dir.path());
    history
        .connection_for_a_test()
        .unwrap()
        .execute(
            "UPDATE transcription_history SET file_name = replace(file_name, '.opus', '.wav')",
            [],
        )
        .unwrap();
    for n in 0..ENTRIES {
        let opus = recordings.join(format!("handy-{n}.opus"));
        std::fs::remove_file(opus).unwrap();
        let samples = vec![0.0; 16_000];
        let wav = recordings.join(format!("handy-{n}.wav"));
        crate::recording::save_wav_file(&wav, &samples).unwrap();
        // The size of a long one; what follows the samples isn't read.
        std::fs::File::options()
            .write(true)
            .open(&wav)
            .and_then(|file| file.set_len(200 * MB))
            .unwrap();
    }
    dictation(&history, "handy-new.opus", Utc::now().timestamp(), MB);
    history.apply_limits();
    assert_eq!(there(dir.path(), &history), (5, 5), "before the conversion");
    history.convert_wav_recordings().unwrap();
    assert_eq!(there(dir.path(), &history), (5, 5), "after the conversion");
    let left: Vec<PathBuf> = std::fs::read_dir(&recordings)
        .unwrap()
        .map(|file| file.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "wav"))
        .collect();
    assert!(left.is_empty(), "converted: {left:?}");
    // From then on every dictation applies the limit again.
    dictation(
        &history,
        "handy-new-2.opus",
        Utc::now().timestamp(),
        600 * MB,
    );
    history.apply_limits();
    assert_eq!(there(dir.path(), &history), (6, 1));
    drop(disk);
}

/// The question before a shorter time counts the entries hidden until
/// their "Undo" is over: the next dictation deletes what came back.
#[test]
fn the_question_for_a_shorter_time_counts_a_hidden_entry() {
    let dir = earlier_run();
    let (disk, history) = start(dir.path());
    let hidden = history
        .hide_for_clearing(&ClearRequest {
            scope: ClearScope::Entries { ids: vec![1] },
            include_saved: true,
            recordings_only: false,
            counted_up_to: None,
        })
        .unwrap()
        .expect("hidden");
    let counted = history.count_beyond(HistoryKeepFor::Days90).unwrap();
    settings::update(&*disk, |settings| {
        settings.history_keep_for = HistoryKeepFor::Days90;
        Ok(())
    })
    .unwrap();
    history.apply_age_limit().unwrap();
    history.undo_clearing(hidden.batch).unwrap();
    let before = there(dir.path(), &history).0;
    history.apply_limits();
    let gone = before - there(dir.path(), &history).0;
    assert_eq!(gone, 1, "120 days old and back");
    assert_eq!(i64::from(counted.entries), gone, "counted before");
}

/// 0.11.1 writes the file anew without what it doesn't know
/// (`history_keep_for`) and keeps the storage limit, which it reads.
#[test]
fn a_way_back_to_the_version_before_and_forth_deletes_nothing() {
    let dir = earlier_run();
    std::fs::write(dir.path().join(FILE_NAME), "{").unwrap();
    std::fs::remove_dir_all(dir.path().join("settings-backups")).unwrap();
    let (disk, history) = start(dir.path());
    disk.finish().unwrap();
    drop((disk, history));
    edit(dir.path(), |settings| {
        assert_eq!(settings["recording_storage_limit"], json!("unlimited"));
        assert!(settings.remove("history_keep_for").is_some());
    });
    nothing_lost(losses("back and forth", dir.path()));
}

/// A run that ends between reading and writing back leaves the file as it
/// was; the next reads the same again.
#[test]
fn a_run_that_never_wrote_back_changes_nothing() {
    let dir = earlier_run();
    edit(dir.path(), |settings| {
        settings.insert("recording_storage_limit".into(), json!("gb_50"));
    });
    let damaged = std::fs::read(dir.path().join(FILE_NAME)).unwrap();
    for _ in 0..3 {
        let (disk, history) = start(dir.path());
        assert_eq!(there(dir.path(), &history), (ENTRIES, ENTRIES));
        drop((disk, history));
        std::fs::write(dir.path().join(FILE_NAME), &damaged).unwrap();
    }
    nothing_lost(losses("never written back", dir.path()));
}

/// Many threads read and change the settings of an unreadable file at once.
#[test]
fn reads_and_changes_at_once_leave_the_limits_unlimited() {
    let dir = earlier_run();
    std::fs::remove_dir_all(dir.path().join("settings-backups")).unwrap();
    std::fs::write(dir.path().join(FILE_NAME), "{").unwrap();
    let disk = Arc::new(SettingsDisk::open(dir.path().join(FILE_NAME)));
    let threads: Vec<_> = (0..8)
        .map(|n| {
            let disk = Arc::clone(&disk);
            std::thread::spawn(move || {
                for turn in 0..5 {
                    if (n + turn) % 2 == 0 {
                        settings::update(&*disk, |settings| {
                            settings.autostart_enabled = !settings.autostart_enabled;
                            Ok(())
                        })
                        .unwrap();
                    }
                    assert_eq!(
                        settings::load(&*disk).recording_storage_limit,
                        RecordingStorageLimit::Unlimited
                    );
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    disk.finish().unwrap();
    drop(disk);
    nothing_lost(losses("at once", dir.path()));
}

/// A file only another user may read, in a folder that is ours and in one
/// that isn't: there it stays, and nothing is written.
#[cfg(unix)]
#[test]
fn a_file_or_folder_of_another_user_deletes_nothing() {
    use danywhere_core::settings::SettingsFile;
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path, mode: u32| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let dir = earlier_run();
    mode(&dir.path().join(FILE_NAME), 0o000);
    if std::fs::read(dir.path().join(FILE_NAME)).is_ok() {
        return; // The system's administrator reads everything.
    }
    // In a folder that isn't ours the file can't be set aside either.
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join(FILE_NAME)).unwrap();
    mode(folder.path(), 0o500);
    let blocked = SettingsDisk::open(folder.path().join(FILE_NAME));
    assert!(matches!(blocked.opened(), Opened::Blocked { .. }));
    assert!(blocked.earlier_run());
    assert_eq!(
        settings::load(&blocked).recording_storage_limit,
        RecordingStorageLimit::Unlimited
    );
    mode(folder.path(), 0o700);
    nothing_lost(losses("no rights", dir.path()));
}

/// A recording that can't be deleted (on Windows one another program has
/// open) stays named by its entry, and no newer one goes in its place.
#[cfg(unix)]
#[test]
fn a_recording_that_cant_be_deleted_takes_no_newer_one_with_it() {
    use std::os::unix::fs::PermissionsExt;
    let dir = earlier_run();
    let (disk, history) = start(dir.path());
    settings::update(&*disk, |settings| {
        settings.recording_storage_limit = RecordingStorageLimit::Gb1;
        Ok(())
    })
    .unwrap();
    dictation(&history, "handy-4.opus", Utc::now().timestamp(), 300 * MB);
    let recordings = dir.path().join("recordings");
    let mode = |mode: u32| {
        std::fs::set_permissions(&recordings, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    mode(0o500);
    if std::fs::File::create(recordings.join("probe")).is_ok() {
        mode(0o700);
        return; // The system's administrator writes everywhere.
    }
    for _ in 0..3 {
        history.apply_limits();
    }
    mode(0o700);
    assert_eq!(there(dir.path(), &history), (5, 5));
    let removed = |history: &crate::history::HistoryManager| -> i64 {
        history
            .connection_for_a_test()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM transcription_history WHERE recording_removed IS NOT NULL",
                [],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(removed(&history), 0);
    history.apply_limits();
    assert_eq!(
        (there(dir.path(), &history), removed(&history)),
        ((5, 4), 1)
    );
    assert!(!recordings.join("handy-0.opus").exists(), "the oldest");
}

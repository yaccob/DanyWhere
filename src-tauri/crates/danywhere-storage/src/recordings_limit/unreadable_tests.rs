//! What DanyWhere can't read never deletes a recording or an entry: the
//! app's start with the settings file on disk and a real History over
//! 500 MB, whose person chose "Unlimited", after a limit in the file or the
//! whole file became unreadable; then a change of another setting, a second
//! start and a dictation.

use std::path::Path;
use std::sync::Arc;

use chrono::Utc;
use danywhere_core::app_paths::{AppPaths, SystemDirs};
use danywhere_core::events::testing::RecordingSink;
use danywhere_core::history_keep::{HistoryKeepFor, NoUptime};
use danywhere_core::notice_board::testing::RecordingNotices;
use danywhere_core::settings::{self, RecordingStorageLimit};
use rusqlite::params;
use serde_json::{json, Value};

use crate::history::HistoryManager;
use crate::history_clear::AgeLimit;
use crate::settings_disk::{Opened, SettingsDisk};

pub(super) const FILE_NAME: &str = "settings_store.json";
pub(super) const MB: u64 = 1_000_000;
pub(super) const DAY: i64 = 24 * 60 * 60;
/// Four dictations of 200 MB, a month apart: 500 MB would keep two.
pub(super) const ENTRIES: i64 = 4;

/// The start as the app makes it: the settings file, History with the
/// limits of that file, and the background's conversion of WAV recordings,
/// which applies them.
pub(super) fn start(dir: &Path) -> (Arc<SettingsDisk>, HistoryManager) {
    let (disk, history) = start_without_background(dir);
    history
        .convert_wav_recordings()
        .expect("the start's limits");
    (disk, history)
}

/// [`start`] up to where its thread for the recordings begins.
pub(super) fn start_without_background(dir: &Path) -> (Arc<SettingsDisk>, HistoryManager) {
    let disk = Arc::new(SettingsDisk::open(dir.join(FILE_NAME)));
    settings::load(&*disk);
    let paths = AppPaths::new(
        SystemDirs {
            app_data: Some(dir.to_path_buf()),
            ..SystemDirs::default()
        },
        None,
        None,
    );
    let (history, _) = HistoryManager::new(
        &paths,
        Arc::new(RecordingSink::default()),
        disk.clone(),
        Arc::new(RecordingNotices::default()),
    )
    .expect("open history");
    let read = disk.clone();
    history.set_age_limit(AgeLimit {
        keep: Arc::new(move || settings::load(&*read).history_keep_for),
        uptime: Arc::new(NoUptime),
        clock: AgeLimit::computer_clock(),
    });
    (disk, history)
}

/// A dictation made at `timestamp`, by both clocks (`history_keep::aged_beyond`).
pub(super) fn dictation(history: &HistoryManager, name: &str, timestamp: i64, bytes: u64) {
    std::fs::File::create(history.recordings_dir().join(name))
        .and_then(|file| file.set_len(bytes))
        .expect("write recording");
    history
        .connection_for_a_test()
        .unwrap()
        .execute(
            "INSERT INTO transcription_history
                (file_name, timestamp, saved, title, transcription_text, clock_noted)
             VALUES (?1, ?2, 0, 't', 'the text', ?2)",
            params![name, timestamp],
        )
        .unwrap();
}

/// A folder in which a run ended whose person chose "Unlimited" and to keep
/// entries for ever, with [`ENTRIES`] dictations.
pub(super) fn earlier_run() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let (disk, history) = start(dir.path());
    settings::update(&*disk, |settings| {
        settings.recording_storage_limit = RecordingStorageLimit::Unlimited;
        settings.history_keep_for = HistoryKeepFor::Forever;
        Ok(())
    })
    .unwrap();
    let now = Utc::now().timestamp();
    for n in 0..ENTRIES {
        let name = format!("handy-{n}.opus");
        dictation(&history, &name, now - (ENTRIES - n) * 30 * DAY, 200 * MB);
    }
    disk.finish().unwrap();
    dir
}

/// The entries and the recordings in `dir`.
pub(super) fn there(dir: &Path, history: &HistoryManager) -> (i64, i64) {
    let entries = history
        .connection_for_a_test()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM transcription_history", [], |row| {
            row.get(0)
        })
        .unwrap();
    let recordings = std::fs::read_dir(dir.join("recordings")).unwrap().count();
    (entries, i64::try_from(recordings).unwrap())
}

/// The settings file in `dir` with `change` made to its settings.
pub(super) fn edit(dir: &Path, change: impl FnOnce(&mut serde_json::Map<String, Value>)) {
    let path = dir.join(FILE_NAME);
    let mut file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    change(file["settings"].as_object_mut().unwrap());
    std::fs::write(&path, file.to_string()).unwrap();
}

/// What goes in `dir` at a start, after a change of another setting at the
/// second start, and at a dictation then; empty where nothing goes.
pub(super) fn losses(case: &str, dir: &Path) -> Vec<String> {
    let mut lost = Vec::new();
    let mut look = |when: &str, history: &HistoryManager, expected: i64| {
        let now = there(dir, history);
        if now != (expected, expected) {
            lost.push(format!(
                "{case}, {when}: {} of {expected} entries and {} of {expected} recordings left",
                now.0, now.1
            ));
        }
    };
    let (disk, history) = start(dir);
    look("the first start", &history, ENTRIES);
    settings::update(&*disk, |settings| {
        settings.autostart_enabled = !settings.autostart_enabled;
        Ok(())
    })
    .unwrap();
    disk.finish().unwrap();
    drop((disk, history));
    let (_disk, history) = start(dir);
    look("the second start", &history, ENTRIES);
    dictation(&history, "handy-new.opus", Utc::now().timestamp(), 200 * MB);
    history.apply_limits();
    look("a dictation", &history, ENTRIES + 1);
    lost
}

/// Values no version wrote, or one after this did.
pub(super) fn unreadable_values() -> Vec<Value> {
    vec![
        json!("gb_50"),
        json!("days_14"),
        json!(""),
        json!("Unlimited"),
        json!(500),
        json!(-1.5),
        json!(true),
        json!(null),
        json!({}),
        json!({ "gb": 50 }),
        json!([]),
        json!(["unlimited"]),
    ]
}

/// `make` a file unreadable in an [`earlier_run`]'s folder, for each value.
fn losses_of(name: &str, make: impl Fn(&Path, &Value)) -> Vec<String> {
    unreadable_values()
        .into_iter()
        .flat_map(|value| {
            let dir = earlier_run();
            make(dir.path(), &value);
            losses(&format!("{name} {value}"), dir.path())
        })
        .collect()
}

pub(super) fn nothing_lost(lost: Vec<String>) {
    assert!(lost.is_empty(), "{}", lost.join("\n"));
}

#[test]
fn an_unreadable_storage_limit_deletes_no_recording() {
    nothing_lost(losses_of("recording_storage_limit", |dir, value| {
        edit(dir, |settings| {
            settings.insert("recording_storage_limit".into(), value.clone());
        });
    }));
}

/// How long recordings stayed before the storage limit, which is taken from
/// it where a file names none yet.
#[test]
fn an_unreadable_retention_period_of_an_older_file_deletes_no_recording() {
    nothing_lost(losses_of("recording_retention_period", |dir, value| {
        edit(dir, |settings| {
            settings.remove("recording_storage_limit");
            settings.insert("recording_retention_period".into(), value.clone());
        });
    }));
}

#[test]
fn an_unreadable_time_to_keep_entries_deletes_no_entry() {
    nothing_lost(losses_of("history_keep_for", |dir, value| {
        edit(dir, |settings| {
            settings.insert("history_keep_for".into(), value.clone());
        });
    }));
}

/// Contents no settings can be read from.
fn unreadable_files() -> [(&'static str, &'static [u8]); 6] {
    [
        ("empty", b""),
        ("no JSON", b"{ not json at all"),
        (
            "cut off",
            br#"{"settings": {"recording_storage_limit": "unl"#,
        ),
        ("no UTF-8", &[0xff, 0xfe, 0x00, 0x7b]),
        ("no settings", b"{}"),
        ("settings null", br#"{"settings": null}"#),
    ]
}

#[test]
fn an_unreadable_settings_file_deletes_nothing() {
    let mut lost = Vec::new();
    for (name, contents) in unreadable_files() {
        let dir = earlier_run();
        std::fs::remove_dir_all(dir.path().join("settings-backups")).unwrap();
        std::fs::write(dir.path().join(FILE_NAME), contents).unwrap();
        lost.extend(losses(name, dir.path()));
    }
    nothing_lost(lost);
}

/// The backup is from before the person chose "Unlimited" and for ever: a
/// run that didn't get to its end made none after that.
#[test]
fn a_backup_with_an_earlier_choice_deletes_nothing() {
    let dir = earlier_run();
    let limits = |storage: &str, keep: &str| {
        edit(dir.path(), |settings| {
            settings.insert("recording_storage_limit".into(), json!(storage));
            settings.insert("history_keep_for".into(), json!(keep));
        });
    };
    limits("mb_500", "days_7");
    let backups = dir.path().join("settings-backups");
    for backup in std::fs::read_dir(&backups).unwrap() {
        std::fs::copy(dir.path().join(FILE_NAME), backup.unwrap().path()).unwrap();
    }
    std::fs::write(dir.path().join(FILE_NAME), "{").unwrap();
    nothing_lost(losses("restored", dir.path()));
}

/// The start that set the unreadable file aside ended before it wrote a new
/// one: the next finds no file, and nobody is new here all the same.
#[test]
fn a_file_set_aside_and_not_written_anew_deletes_nothing() {
    let dir = earlier_run();
    std::fs::remove_dir_all(dir.path().join("settings-backups")).unwrap();
    std::fs::write(dir.path().join(FILE_NAME), "{").unwrap();
    let cut_short = SettingsDisk::open(dir.path().join(FILE_NAME));
    assert!(matches!(cut_short.opened(), Opened::Reset { .. }));
    drop(cut_short);
    assert!(!dir.path().join(FILE_NAME).exists());
    nothing_lost(losses("set aside", dir.path()));
}

/// The limits still delete where the file says so, or says nothing: a
/// missing entry stays the default, 500 MB.
#[test]
fn a_readable_and_a_missing_limit_delete_as_before() {
    for (storage, keep, left) in [
        (Some("unlimited"), "forever", (4, 4)),
        (Some("mb_500"), "forever", (4, 2)),
        (None, "forever", (4, 2)),
        (Some("unlimited"), "days_90", (3, 3)),
    ] {
        let dir = earlier_run();
        edit(dir.path(), |settings| {
            settings.remove("recording_storage_limit");
            if let Some(storage) = storage {
                settings.insert("recording_storage_limit".into(), json!(storage));
            }
            settings.insert("history_keep_for".into(), json!(keep));
        });
        let (_disk, history) = start(dir.path());
        assert_eq!(there(dir.path(), &history), left, "{storage:?} {keep}");
    }
}

/// A choice made after an unreadable file holds, and the next start keeps it.
#[test]
fn a_limit_chosen_after_an_unreadable_file_deletes_again() {
    let dir = earlier_run();
    std::fs::write(dir.path().join(FILE_NAME), "{").unwrap();
    let (disk, history) = start(dir.path());
    assert_eq!(there(dir.path(), &history), (4, 4));
    settings::update(&*disk, |settings| {
        settings.recording_storage_limit = RecordingStorageLimit::Mb500;
        Ok(())
    })
    .unwrap();
    disk.finish().unwrap();
    drop((disk, history));
    let (_disk, history) = start(dir.path());
    assert_eq!(there(dir.path(), &history), (4, 2));
}

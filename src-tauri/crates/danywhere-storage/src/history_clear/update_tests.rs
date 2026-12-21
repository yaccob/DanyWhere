//! Nobody loses an entry through an update: every settings file of a
//! version since 0.8.0 (`settings-files/`), and a missing, an unreadable and
//! an empty one, beside a History of 400 entries, some two years old, keep
//! all of them after the update's start, a second start and a dictation.
//! Only a new installation gets the limit of 90 days.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use rusqlite::params;

use super::{at_start, AgeLimit};
use crate::history::HistoryManager;
use crate::settings_disk::SettingsDisk;
use danywhere_core::events::testing::RecordingSink;
use danywhere_core::history_entry::TranscribedWith;
use danywhere_core::history_keep::{HistoryKeepFor, Uptime};
use danywhere_core::settings;

const DAY: i64 = 24 * 60 * 60;
const ENTRIES: i64 = 400;
const FILE_NAME: &str = "settings_store.json";

/// The system's uptime as a test moves it: a day further at each reading,
/// so History's own clock runs as fast as it may.
struct RunningUptime(Mutex<u64>);

impl Uptime for RunningUptime {
    fn since_boot(&self) -> Option<Duration> {
        let mut seconds = self.0.lock().unwrap();
        *seconds += DAY as u64;
        Some(Duration::from_secs(*seconds))
    }
}

/// A History of [`ENTRIES`] entries in `dir`, as an earlier version left it:
/// one every two days back from now, so the oldest are two years old, every
/// tenth with ★, each with a recording.
fn earlier_history(dir: &Path) {
    let history = HistoryManager::open(
        dir,
        Arc::new(RecordingSink::default()),
        Arc::new(|| settings::RecordingStorageLimit::Unlimited),
    )
    .unwrap();
    let mut conn = history.get_connection().unwrap();
    let tx = conn.transaction().unwrap();
    let now = Utc::now().timestamp();
    for n in 0..ENTRIES {
        let file = format!("handy-{n}.opus");
        tx.execute(
            "INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text)
             VALUES (?1, ?2, ?3, 't', ?4)",
            params![file, now - n * 2 * DAY, n % 10 == 0, format!("dictation {n}")],
        )
        .unwrap();
        std::fs::write(history.recordings_dir().join(file), "audio").unwrap();
    }
    tx.commit().unwrap();
}

/// What the app's start does with History's limit: the settings file
/// opened, History opened, the limit of a new installation stored, the
/// clearings a crash left finished and the limits applied.
fn start(dir: &Path) -> (Arc<SettingsDisk>, HistoryManager) {
    let disk = Arc::new(SettingsDisk::open(dir.join(FILE_NAME)));
    let settings_file_new = matches!(disk.opened(), crate::settings_disk::Opened::Fresh);
    let _ = settings::load(&*disk);
    let history = HistoryManager::open(
        dir,
        Arc::new(RecordingSink::default()),
        Arc::new(|| settings::RecordingStorageLimit::Unlimited),
    )
    .unwrap();
    at_start(&history, settings_file_new, |keep| {
        settings::update(&*disk, |settings| {
            settings.history_keep_for = keep;
            Ok(())
        })
        .map(|_| ())
    });
    let read = disk.clone();
    history.set_age_limit(AgeLimit {
        keep: Arc::new(move || settings::load(&*read).history_keep_for),
        uptime: Arc::new(RunningUptime(Mutex::new(1_000))),
        clock: AgeLimit::computer_clock(),
    });
    history.finish_every_clearing().unwrap();
    history.cleanup_old_entries().unwrap();
    (disk, history)
}

fn end(disk: Arc<SettingsDisk>, history: HistoryManager) {
    disk.finish().unwrap();
    drop(history);
}

fn entries(history: &HistoryManager) -> i64 {
    history
        .get_connection()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM transcription_history", [], |r| {
            r.get(0)
        })
        .unwrap()
}

fn dictate(history: &HistoryManager) {
    std::fs::write(history.recordings_dir().join("handy-new.opus"), "audio").unwrap();
    history
        .save_entry(
            "handy-new.opus".into(),
            "a dictation after the update".into(),
            false,
            None,
            TranscribedWith {
                language: None,
                model: None,
                server: None,
            },
        )
        .unwrap();
}

/// Runs the update with the settings file `place` puts into the folder and
/// checks that all 400 entries stay: after the update, a second start and a
/// dictation; what the setting is afterwards.
fn every_entry_stays(case: &str, place: impl FnOnce(&Path)) -> HistoryKeepFor {
    let dir = tempfile::tempdir().unwrap();
    earlier_history(dir.path());
    place(dir.path());
    let (disk, history) = start(dir.path());
    assert_eq!(entries(&history), ENTRIES, "{case}: after the update");
    end(disk, history);
    let (disk, history) = start(dir.path());
    assert_eq!(entries(&history), ENTRIES, "{case}: after a second start");
    dictate(&history);
    assert_eq!(entries(&history), ENTRIES + 1, "{case}: after a dictation");
    let keep = settings::load(&*disk).history_keep_for;
    end(disk, history);
    keep
}

#[test]
fn every_settings_file_since_0_8_0_keeps_all_400_entries() {
    let files = Path::new(env!("CARGO_MANIFEST_DIR")).join("settings-files");
    let mut versions: Vec<_> = std::fs::read_dir(&files)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|dir| dir.join(FILE_NAME).is_file())
        .collect();
    versions.sort();
    assert!(versions.len() >= 10, "{versions:?}");
    for version in versions {
        let name = version.file_name().unwrap().to_string_lossy().to_string();
        let keep = every_entry_stays(&name, |dir| {
            // As the version wrote it: none before this one knows the
            // limit by age (the newest folder, made from main, names one
            // chosen, which `settings_disk::old_files` keeps).
            let mut file: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(version.join(FILE_NAME)).unwrap())
                    .unwrap();
            file["settings"]
                .as_object_mut()
                .unwrap()
                .remove("history_keep_for");
            std::fs::write(dir.join(FILE_NAME), file.to_string()).unwrap();
        });
        assert_eq!(keep, HistoryKeepFor::Forever, "{name}");
    }
}

#[test]
fn a_missing_settings_file_beside_a_history_keeps_all_400_entries() {
    let keep = every_entry_stays("missing", |_| {});
    assert_eq!(keep, HistoryKeepFor::Forever);
}

#[test]
fn an_unreadable_settings_file_beside_a_history_keeps_all_400_entries() {
    let keep = every_entry_stays("unreadable", |dir| {
        std::fs::write(dir.join(FILE_NAME), "{ not json at all").unwrap();
    });
    assert_eq!(keep, HistoryKeepFor::Forever);
}

#[test]
fn an_empty_settings_file_beside_a_history_keeps_all_400_entries() {
    let keep = every_entry_stays("empty", |dir| {
        std::fs::write(dir.join(FILE_NAME), "").unwrap();
    });
    assert_eq!(keep, HistoryKeepFor::Forever);
}

#[test]
fn the_old_history_limit_of_5_deletes_nothing() {
    let keep = every_entry_stays("history_limit", |dir| {
        std::fs::write(
            dir.join(FILE_NAME),
            r#"{"settings":{"history_limit":5,"recording_retention_period":"preserve_limit"}}"#,
        )
        .unwrap();
    });
    assert_eq!(keep, HistoryKeepFor::Forever);
}

#[test]
fn a_recording_alone_is_a_sign_of_an_earlier_installation() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("recordings")).unwrap();
    std::fs::write(dir.path().join("recordings/handy-1.opus"), "audio").unwrap();
    let (disk, history) = start(dir.path());
    assert_eq!(
        settings::load(&*disk).history_keep_for,
        HistoryKeepFor::Forever
    );
    end(disk, history);
}

#[test]
fn a_new_installation_keeps_entries_for_90_days_also_after_its_second_start() {
    let dir = tempfile::tempdir().unwrap();
    let (disk, history) = start(dir.path());
    assert_eq!(
        settings::load(&*disk).history_keep_for,
        HistoryKeepFor::Days90
    );
    dictate(&history);
    end(disk, history);
    let (disk, history) = start(dir.path());
    assert_eq!(
        settings::load(&*disk).history_keep_for,
        HistoryKeepFor::Days90
    );
    assert_eq!(entries(&history), 1);
    end(disk, history);
}

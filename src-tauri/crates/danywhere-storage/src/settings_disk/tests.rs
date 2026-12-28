use super::*;

use std::time::Duration;

use chrono::NaiveDate;
use serde_json::json;
use tempfile::TempDir;

const FILE_NAME: &str = "settings_store.json";
const BACKUP_FOLDER: &str = "settings-backups";

/// A folder for a settings file and a clock the test sets.
struct Folder {
    dir: TempDir,
    now: Arc<Mutex<NaiveDateTime>>,
}

impl Folder {
    fn new() -> Self {
        let start = NaiveDate::from_ymd_opt(2026, 12, 5)
            .unwrap()
            .and_hms_opt(4, 15, 0)
            .unwrap();
        Self {
            dir: TempDir::new().unwrap(),
            now: Arc::new(Mutex::new(start)),
        }
    }

    fn file(&self) -> PathBuf {
        self.dir.path().join(FILE_NAME)
    }

    fn options(&self, passive: bool) -> Options {
        let now = self.now.clone();
        Options {
            passive,
            clock: Arc::new(move || *now.lock().unwrap()),
            ..Options::default()
        }
    }

    fn open(&self) -> SettingsDisk {
        SettingsDisk::open_with(self.file(), self.options(false))
    }

    fn open_passive(&self) -> SettingsDisk {
        SettingsDisk::open_with(self.file(), self.options(true))
    }

    fn advance(&self, hours: i64) {
        *self.now.lock().unwrap() += chrono::Duration::hours(hours);
    }

    /// One run of the app: opens the file, stores `settings` and ends.
    fn run_storing(&self, settings: Value) {
        let disk = self.open();
        disk.write(settings);
        disk.finish().unwrap();
    }

    /// The names in the folder, sorted.
    fn names(&self) -> Vec<String> {
        names_in(self.dir.path())
    }

    /// The files set aside as unreadable, sorted.
    fn set_aside(&self) -> Vec<PathBuf> {
        self.names()
            .into_iter()
            .filter(|name| name.starts_with("settings_store.unreadable-"))
            .map(|name| self.dir.path().join(name))
            .collect()
    }

    /// The settings the file on disk holds.
    fn stored(&self) -> Value {
        let file: Value = serde_json::from_slice(&std::fs::read(self.file()).unwrap())
            .expect("the settings file is JSON");
        file["settings"].clone()
    }
}

fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn settings(marker: &str) -> Value {
    json!({ "selected_model": marker, "post_process_api_keys": { "invented": "sk-invented" } })
}

/// [`settings`] as they come back from a backup: with limits of History
/// that delete nothing.
fn restored(marker: &str) -> Value {
    let mut settings = settings(marker);
    settings["recording_storage_limit"] = json!("unlimited");
    settings["recording_retention_period"] = json!("never");
    settings["history_keep_for"] = json!("forever");
    settings
}

/// Contents no settings can be read from, with a name each.
fn unreadable_contents() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("empty", Vec::new()),
        ("other text", b"not JSON at all".to_vec()),
        (
            "cut off",
            br#"{"settings": {"selected_model": "model-a", "prof"#.to_vec(),
        ),
        ("no UTF-8", vec![0xff, 0xfe, 0x00, 0x7b]),
        ("a list", b"[1, 2, 3]".to_vec()),
        ("no settings", b"{}".to_vec()),
        ("settings null", br#"{"settings": null}"#.to_vec()),
        ("settings a text", br#"{"settings": "model-a"}"#.to_vec()),
    ]
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
fn mode_of(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// The finding: a file nothing can be read from was taken for a new
/// installation and overwritten with the factory settings.
#[test]
fn an_unreadable_file_is_set_aside_and_never_overwritten() {
    for (name, contents) in unreadable_contents() {
        let folder = Folder::new();
        std::fs::write(folder.file(), &contents).unwrap();

        let disk = folder.open();
        // What the app does at its start: read, complete, write back.
        let loaded = danywhere_core::settings::load(&disk);
        disk.finish().unwrap();

        let set_aside = folder.set_aside();
        assert_eq!(set_aside.len(), 1, "{name}: one file set aside");
        assert_eq!(
            std::fs::read(&set_aside[0]).unwrap(),
            contents,
            "{name}: the file set aside holds what the settings file held"
        );
        assert_eq!(
            disk.opened(),
            &Opened::Reset {
                set_aside: set_aside[0].clone()
            },
            "{name}"
        );
        assert_eq!(
            folder.stored()["selected_model"],
            json!(loaded.selected_model),
            "{name}: the factory settings are in a new file"
        );
    }
}

#[test]
fn a_file_set_aside_keeps_the_time_in_its_name_and_never_replaces_another() {
    let folder = Folder::new();
    std::fs::write(folder.file(), b"first").unwrap();
    drop(folder.open());
    std::fs::write(folder.file(), b"second").unwrap();
    drop(folder.open());

    let set_aside = folder.set_aside();
    assert_eq!(set_aside.len(), 2);
    let names: Vec<String> = set_aside
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert!(
        names.contains(&"settings_store.unreadable-20261205-041500.json".to_string()),
        "{names:?}"
    );
    let mut held: Vec<Vec<u8>> = set_aside
        .iter()
        .map(|path| std::fs::read(path).unwrap())
        .collect();
    held.sort();
    assert_eq!(held, vec![b"first".to_vec(), b"second".to_vec()]);
}

#[test]
fn the_settings_come_back_from_the_backup_of_the_last_run() {
    let folder = Folder::new();
    folder.run_storing(settings("model-a"));
    folder.advance(1);
    folder.run_storing(settings("model-b"));
    folder.advance(1);
    std::fs::write(folder.file(), b"").unwrap();

    let disk = folder.open();

    let set_aside = folder.set_aside();
    assert_eq!(set_aside.len(), 1);
    let backups = disk.backups();
    assert!(!backups.is_empty(), "there is a backup");
    assert_eq!(
        disk.opened(),
        &Opened::Restored {
            set_aside: set_aside[0].clone(),
            backup: backups[0].clone()
        }
    );
    assert_eq!(disk.read(), Some(restored("model-b")));
    assert_eq!(
        folder.stored(),
        restored("model-b"),
        "the restored settings are the file again"
    );

    // The next start finds a readable file and restores nothing.
    drop(disk);
    let disk = folder.open();
    assert_eq!(disk.opened(), &Opened::Read);
    assert_eq!(folder.set_aside().len(), 1);
}

/// A run that never got to its end (a crash) leaves the backup made when it
/// started.
#[test]
fn a_run_that_did_not_end_leaves_the_backup_of_its_start() {
    let folder = Folder::new();
    folder.run_storing(settings("model-a"));
    // As after an update from a version that kept no backups.
    std::fs::remove_dir_all(folder.dir.path().join(BACKUP_FOLDER)).unwrap();
    folder.advance(1);

    let crashed = folder.open();
    assert_eq!(crashed.opened(), &Opened::Read);
    assert_eq!(crashed.backups().len(), 1, "a backup of what the run found");
    crashed.write(settings("model-b"));
    crashed.flush().unwrap();
    drop(crashed);
    std::fs::write(folder.file(), b"{").unwrap();

    let disk = folder.open();
    assert!(matches!(disk.opened(), Opened::Restored { .. }));
    assert_eq!(disk.read(), Some(restored("model-a")));
}

#[test]
fn an_unreadable_backup_is_passed_over() {
    let folder = Folder::new();
    folder.run_storing(settings("model-a"));
    folder.advance(1);
    folder.run_storing(settings("model-b"));
    let backups = folder.open().backups();
    assert_eq!(backups.len(), 2, "one backup for each run's state");
    std::fs::write(&backups[0], b"").unwrap();
    std::fs::write(folder.file(), b"").unwrap();

    let disk = folder.open();

    assert_eq!(disk.read(), Some(restored("model-a")));
    assert!(
        matches!(disk.opened(), Opened::Restored { backup, .. } if backup == &backups[1]),
        "{:?}",
        disk.opened()
    );
}

#[test]
fn a_readable_file_stays_and_the_same_state_is_backed_up_once() {
    let folder = Folder::new();
    folder.run_storing(settings("model-a"));
    let written = std::fs::read(folder.file()).unwrap();

    for _ in 0..3 {
        folder.advance(1);
        let disk = folder.open();
        assert_eq!(disk.opened(), &Opened::Read);
        assert_eq!(disk.read(), Some(settings("model-a")));
        disk.finish().unwrap();
        let backups = disk.backups();
        assert_eq!(backups.len(), 1, "one backup of one state");
        assert_eq!(std::fs::read(&backups[0]).unwrap(), written);
    }
    assert_eq!(std::fs::read(folder.file()).unwrap(), written);
    assert_eq!(folder.names(), vec![BACKUP_FOLDER, FILE_NAME]);
}

/// A write puts a new file in the old one's place (temporary file, then
/// rename) and never writes into the old one: a second name of the old file
/// still holds the old settings.
#[test]
fn a_write_replaces_the_file_instead_of_writing_into_it() {
    let folder = Folder::new();
    let disk = folder.open();
    disk.write(settings("model-a"));
    disk.flush().unwrap();
    let other_name = folder.dir.path().join("the-old-file");
    std::fs::hard_link(folder.file(), &other_name).unwrap();

    disk.write(settings("model-b"));
    disk.flush().unwrap();

    assert_eq!(folder.stored(), settings("model-b"));
    let old: Value = serde_json::from_slice(&std::fs::read(&other_name).unwrap()).unwrap();
    assert_eq!(old["settings"], settings("model-a"));
    std::fs::remove_file(other_name).unwrap();
    assert_eq!(
        folder.names(),
        vec![FILE_NAME],
        "no temporary file stays behind"
    );
}

#[test]
fn a_change_reaches_the_disk_by_itself() {
    let folder = Folder::new();
    let disk = folder.open();
    disk.write(settings("model-a"));

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !folder.file().exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(folder.file().exists(), "written without a flush");
    assert_eq!(folder.stored(), settings("model-a"));
}

#[cfg(unix)]
#[test]
fn a_failed_write_is_reported_and_keeps_the_file() {
    let folder = Folder::new();
    let disk = folder.open();
    disk.write(settings("model-a"));
    disk.flush().unwrap();
    let reports = Arc::new(Mutex::new(Vec::new()));
    let seen = reports.clone();
    disk.on_save(move |outcome| seen.lock().unwrap().push(outcome.is_ok()));

    // Nothing new can be created in the folder.
    set_mode(folder.dir.path(), 0o500);
    disk.write(settings("model-b"));
    let failed = disk.flush();
    set_mode(folder.dir.path(), 0o700);

    assert!(failed.is_err(), "the failed write is the flush's error");
    assert_eq!(
        folder.stored(),
        settings("model-a"),
        "the old file is whole"
    );
    assert_eq!(reports.lock().unwrap().last(), Some(&false));
    assert_eq!(disk.read(), Some(settings("model-b")), "the run goes on");

    disk.flush().unwrap();
    assert_eq!(
        folder.stored(),
        settings("model-b"),
        "written once it can be"
    );
    assert_eq!(reports.lock().unwrap().last(), Some(&true));
}

#[cfg(unix)]
#[test]
fn an_unreadable_file_that_cannot_be_set_aside_is_left_alone() {
    let folder = Folder::new();
    std::fs::write(folder.file(), b"not JSON at all").unwrap();
    set_mode(folder.dir.path(), 0o500);

    let disk = folder.open();
    let blocked = matches!(disk.opened(), Opened::Blocked { .. });
    disk.write(settings("model-a"));
    let flushed = disk.flush();
    set_mode(folder.dir.path(), 0o700);

    assert!(blocked, "{:?}", disk.opened());
    assert!(flushed.is_err(), "nothing is written");
    assert_eq!(std::fs::read(folder.file()).unwrap(), b"not JSON at all");
    assert_eq!(disk.read(), Some(settings("model-a")), "the run goes on");
    assert!(disk.flush().is_err(), "nor later in this run");
    assert_eq!(std::fs::read(folder.file()).unwrap(), b"not JSON at all");
}

#[test]
fn a_passive_run_changes_nothing_on_disk() {
    let folder = Folder::new();
    folder.run_storing(settings("model-a"));
    std::fs::remove_dir_all(folder.dir.path().join(BACKUP_FOLDER)).unwrap();

    let disk = folder.open_passive();
    assert_eq!(disk.opened(), &Opened::Read);
    assert_eq!(disk.read(), Some(settings("model-a")));
    disk.write(settings("model-b"));
    assert_eq!(disk.read(), Some(settings("model-b")), "kept for this run");
    disk.finish().unwrap();
    assert_eq!(folder.stored(), settings("model-a"));
    assert_eq!(folder.names(), vec![FILE_NAME], "no backup either");

    // An unreadable file is the running app's to deal with.
    std::fs::write(folder.file(), b"not JSON at all").unwrap();
    let disk = folder.open_passive();
    assert!(
        matches!(disk.opened(), Opened::Blocked { .. }),
        "{:?}",
        disk.opened()
    );
    assert_eq!(disk.read(), None);
    disk.write(settings("model-b"));
    disk.finish().unwrap();
    assert_eq!(std::fs::read(folder.file()).unwrap(), b"not JSON at all");
    assert_eq!(folder.names(), vec![FILE_NAME]);
}

#[cfg(unix)]
#[test]
fn the_file_and_its_backups_are_for_the_user_only() {
    let folder = Folder::new();
    folder.run_storing(settings("model-a"));

    assert_eq!(mode_of(&folder.file()), 0o600);
    let backups = folder.open().backups();
    assert_eq!(backups.len(), 1);
    assert_eq!(mode_of(&backups[0]), 0o600);
    assert_eq!(mode_of(&folder.dir.path().join(BACKUP_FOLDER)), 0o700);
}

/// A file system that knows no rights (a USB stick, a network drive):
/// every change of rights fails.
struct NoRights;

impl FileRights for NoRights {
    fn restrict(&self, _path: &Path, _kind: Kind) -> std::io::Result<bool> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "this file system knows no rights",
        ))
    }
}

/// What an earlier version left: the file, a backup and a file set aside
/// readable by everybody, and the backups' folder open to everybody.
#[cfg(unix)]
fn leave_open_files(folder: &Folder) -> (PathBuf, PathBuf) {
    folder.run_storing(settings("model-a"));
    let backup = folder.open().backups().remove(0);
    let set_aside = folder
        .dir
        .path()
        .join("settings_store.unreadable-20261201-101010.json");
    std::fs::write(&set_aside, b"not JSON at all").unwrap();
    for file in [folder.file(), backup.clone(), set_aside.clone()] {
        set_mode(&file, 0o644);
    }
    set_mode(&folder.dir.path().join(BACKUP_FOLDER), 0o755);
    (backup, set_aside)
}

#[cfg(unix)]
#[test]
fn a_file_set_aside_is_for_the_user_only() {
    let folder = Folder::new();
    std::fs::write(folder.file(), b"not JSON at all").unwrap();
    set_mode(&folder.file(), 0o644);

    let disk = folder.open();

    let set_aside = folder.set_aside();
    assert_eq!(set_aside.len(), 1);
    assert_eq!(mode_of(&set_aside[0]), 0o600);
    drop(disk);
}

#[cfg(unix)]
#[test]
fn the_files_an_earlier_version_left_open_are_closed_at_the_start() {
    let folder = Folder::new();
    let (backup, set_aside) = leave_open_files(&folder);

    let disk = folder.open();

    assert_eq!(mode_of(&folder.file()), 0o600, "the file, before any write");
    assert_eq!(mode_of(&backup), 0o600, "the backup");
    assert_eq!(mode_of(&set_aside), 0o600, "the file set aside");
    assert_eq!(mode_of(&folder.dir.path().join(BACKUP_FOLDER)), 0o700);
    assert_eq!(disk.read(), Some(settings("model-a")));
}

#[cfg(unix)]
#[test]
fn a_passive_run_leaves_the_rights_alone() {
    let folder = Folder::new();
    let (backup, _) = leave_open_files(&folder);

    let _disk = folder.open_passive();

    assert_eq!(mode_of(&folder.file()), 0o644);
    assert_eq!(mode_of(&backup), 0o644);
}

#[cfg(unix)]
#[test]
fn every_write_and_backup_is_for_the_user_only_after_an_open_file() {
    let folder = Folder::new();
    leave_open_files(&folder);
    let disk = folder.open();
    folder.advance(BACKUP_EVERY_HOURS + 1);
    disk.write(settings("model-b"));
    disk.finish().unwrap();

    assert_eq!(mode_of(&folder.file()), 0o600);
    for backup in disk.backups() {
        assert_eq!(mode_of(&backup), 0o600, "{}", backup.display());
    }
}

#[test]
fn a_file_system_without_rights_still_saves() {
    let folder = Folder::new();
    folder.run_storing(settings("model-a"));
    #[cfg(unix)]
    set_mode(&folder.file(), 0o644);
    std::fs::write(
        folder
            .dir
            .path()
            .join("settings_store.unreadable-20261201-101010.json"),
        b"x",
    )
    .unwrap();

    let disk = SettingsDisk::open_with(
        folder.file(),
        Options {
            rights: Arc::new(NoRights),
            ..folder.options(false)
        },
    );
    assert_eq!(disk.opened(), &Opened::Read);
    disk.write(settings("model-b"));

    assert_eq!(disk.flush(), Ok(()));
    assert_eq!(folder.stored(), settings("model-b"));
    assert_eq!(disk.finish(), Ok(()));
}

#[test]
fn a_file_system_without_rights_still_sets_an_unreadable_file_aside() {
    let folder = Folder::new();
    std::fs::write(folder.file(), b"not JSON at all").unwrap();

    let disk = SettingsDisk::open_with(
        folder.file(),
        Options {
            rights: Arc::new(NoRights),
            ..folder.options(false)
        },
    );

    assert!(matches!(disk.opened(), Opened::Reset { .. }));
    disk.write(settings("model-b"));
    assert_eq!(disk.flush(), Ok(()));
    assert_eq!(folder.stored(), settings("model-b"));
}

#[test]
fn other_keys_of_the_file_are_kept() {
    let folder = Folder::new();
    std::fs::write(
        folder.file(),
        br#"{"settings": {"selected_model": "model-a"}, "other": [1, 2]}"#,
    )
    .unwrap();

    let disk = folder.open();
    assert_eq!(disk.opened(), &Opened::Read);
    disk.write(settings("model-b"));
    disk.finish().unwrap();

    let file: Value = serde_json::from_slice(&std::fs::read(folder.file()).unwrap()).unwrap();
    assert_eq!(
        file,
        json!({ "settings": settings("model-b"), "other": [1, 2] })
    );
}

/// The app runs for weeks; a backup made only at its start would be as old.
#[test]
fn a_long_run_backs_up_what_is_on_disk_once_a_day() {
    let folder = Folder::new();
    let disk = folder.open();
    disk.write(settings("day 1"));
    disk.flush().unwrap();
    assert_eq!(disk.backups().len(), 0, "nothing was there to back up");

    folder.advance(25);
    disk.write(settings("day 2"));
    disk.flush().unwrap();
    let backups = disk.backups();
    assert_eq!(backups.len(), 1);
    let backup: Value = serde_json::from_slice(&std::fs::read(&backups[0]).unwrap()).unwrap();
    assert_eq!(backup["settings"], settings("day 1"));

    folder.advance(1);
    disk.write(settings("day 2, later"));
    disk.flush().unwrap();
    assert_eq!(disk.backups().len(), 1, "not again within a day");

    folder.advance(24);
    disk.write(settings("day 3"));
    disk.flush().unwrap();
    let backups = disk.backups();
    assert_eq!(backups.len(), 2);
    let backup: Value = serde_json::from_slice(&std::fs::read(&backups[0]).unwrap()).unwrap();
    assert_eq!(backup["settings"], settings("day 2, later"), "newest first");
}

/// The three newest backups stay, and of the older ones the last of each
/// day, ten at most.
#[test]
fn old_backups_thin_out_to_the_last_of_each_day() {
    let folder = Folder::new();
    // Day 1 from 04:15: five runs, an hour apart.
    for run in 0..5 {
        folder.run_storing(settings(&format!("day 1, run {run}")));
        folder.advance(1);
    }
    let names = |disk: &SettingsDisk| -> Vec<String> {
        disk.backups()
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(
        names(&folder.open()),
        vec![
            "settings_store.20261205-081500.json",
            "settings_store.20261205-071500.json",
            "settings_store.20261205-061500.json",
        ],
        "the three newest of one day"
    );

    // Day 2 at 09:15: one run.
    folder.advance(24);
    folder.run_storing(settings("day 2"));
    assert_eq!(
        names(&folder.open()),
        vec![
            "settings_store.20261206-091500.json",
            "settings_store.20261205-081500.json",
            "settings_store.20261205-071500.json",
        ],
        "the three newest; day 1 has no older one to keep"
    );

    // Days 3 to 16: one run a day.
    for day in 3..=16 {
        folder.advance(24);
        folder.run_storing(settings(&format!("day {day}")));
    }
    let kept = names(&folder.open());
    assert_eq!(kept.len(), 10, "{kept:?}");
    assert_eq!(kept[0], "settings_store.20261220-091500.json");
    assert_eq!(kept[9], "settings_store.20261211-091500.json");
}

/// The user hears of a file set aside, with where it lies, and of a file
/// that can't be written; not of a file read as it should be.
#[test]
fn what_the_start_found_becomes_a_notice() {
    use danywhere_core::notices::{NoticeCode, NoticeSource};
    let set_aside = PathBuf::from("/data/settings_store.unreadable-20261205-041500.json");

    assert_eq!(opened_notice(&Opened::Fresh), None);
    assert_eq!(opened_notice(&Opened::Read), None);
    assert_eq!(
        opened_notice(&Opened::Restored {
            set_aside: set_aside.clone(),
            backup: PathBuf::from("/data/settings-backups/settings_store.20261204-221000.json"),
        }),
        Some(
            Notice::new(NoticeCode::SettingsRestored, NoticeSource::SettingsFile)
                .with_detail(set_aside.display().to_string())
        )
    );
    assert_eq!(
        opened_notice(&Opened::Reset {
            set_aside: set_aside.clone()
        }),
        Some(
            Notice::new(NoticeCode::SettingsReset, NoticeSource::SettingsFile)
                .with_detail(set_aside.display().to_string())
        )
    );
    assert_eq!(
        opened_notice(&Opened::Blocked {
            reason: "it can't be moved".to_string()
        }),
        Some(
            Notice::new(NoticeCode::SettingsNotSaved, NoticeSource::SettingsFile)
                .with_detail("it can't be moved".to_string())
        )
    );
}

#[test]
fn a_failed_write_is_a_notice_until_a_write_works() {
    use danywhere_core::notices::{NoticeCode, NoticeLevel, NoticeSource};
    let failed = save_notice(&Err("Cannot write the settings file: disk full".to_string()))
        .expect("a notice");
    assert_eq!(failed.code, NoticeCode::SettingsNotSaved);
    assert_eq!(failed.source, NoticeSource::SettingsSave);
    assert_eq!(failed.level, NoticeLevel::Error);
    assert_eq!(
        failed.detail.as_deref(),
        Some("Cannot write the settings file: disk full")
    );
    assert_eq!(save_notice(&Ok(())), None);
}

/// A restored file is a warning (the settings are there, perhaps not the
/// newest); factory settings and a failed write are errors.
#[test]
fn the_notices_have_their_levels() {
    use danywhere_core::notices::{NoticeCode, NoticeLevel, NoticeSource};
    let level = |code| Notice::new(code, NoticeSource::SettingsFile).level;
    assert_eq!(level(NoticeCode::SettingsRestored), NoticeLevel::Warning);
    assert_eq!(level(NoticeCode::SettingsReset), NoticeLevel::Error);
    assert_eq!(level(NoticeCode::SettingsNotSaved), NoticeLevel::Error);
}

/// DanyWhere: a write's outcome is told once the writer let go of the
/// file: the notice goes to the tray, which may wait for the main thread,
/// and the main thread at the app's end writes what is left
/// ([`SettingsDisk::finish`]).
#[cfg(unix)]
#[test]
fn the_outcome_is_told_after_the_writer_let_go_of_the_file() {
    use std::sync::mpsc;
    type Task = Box<dyn FnOnce() + Send>;

    let folder = Folder::new();
    let disk = Arc::new(folder.open());
    disk.write(settings("model-a"));
    disk.flush().unwrap();
    let (main, tasks) = mpsc::channel::<Task>();
    let main = Mutex::new(main);
    disk.on_save(move |_outcome| {
        // Told on the main thread, and waited for.
        let (done, wait) = mpsc::channel();
        let sent = main.lock().unwrap().send(Box::new(move || {
            let _ = done.send(());
        }));
        if sent.is_ok() {
            let _ = wait.recv();
        }
    });

    set_mode(folder.dir.path(), 0o500);
    disk.write(settings("model-b"));
    let writer = {
        let disk = disk.clone();
        // Late, as under load: after the writer of the change itself
        // (`SAVE_DELAY`) failed and told.
        std::thread::spawn(move || {
            std::thread::sleep(SAVE_DELAY * 3);
            disk.flush()
        })
    };
    let (ended, end_seen) = mpsc::channel();
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let main_thread = {
        let disk = disk.clone();
        let done = done.clone();
        std::thread::spawn(move || {
            let told = tasks
                .recv_timeout(Duration::from_secs(3))
                .expect("the failure is told");
            // The app ends: what is left is written.
            let _ = disk.finish();
            let _ = ended.send(());
            told();
            // Serves until the test is done, however long the writer
            // takes under load.
            loop {
                match tasks.recv_timeout(Duration::from_millis(20)) {
                    Ok(task) => task(),
                    Err(mpsc::RecvTimeoutError::Timeout)
                        if !done.load(std::sync::atomic::Ordering::SeqCst) => {}
                    Err(_) => return,
                }
            }
        })
    };
    let finished = end_seen.recv_timeout(Duration::from_secs(3)).is_ok();
    assert!(
        finished,
        "the app's end waited for a writer that waited for it"
    );
    // The rights open again only once the writer is done, however late it
    // started.
    let written = writer.join().unwrap();
    set_mode(folder.dir.path(), 0o700);
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(written.is_err());
    main_thread.join().unwrap();
}

/// Only where nothing of an earlier run is there, a missing file tells of a
/// new installation; the backup an open makes itself is no trace of one.
#[test]
fn an_earlier_run_is_told_from_a_new_installation() {
    let brought = Folder::new();
    let contents = json!({ "settings": settings("model-a") });
    std::fs::write(brought.file(), contents.to_string()).unwrap();
    let disk = brought.open();
    assert_eq!(disk.backups().len(), 1);
    assert!(!disk.earlier_run(), "a file and nothing beside it");
    assert!(!disk.new_installation());

    let folder = Folder::new();
    let new = folder.open();
    assert!(!new.earlier_run() && new.new_installation());
    new.write(settings("model-a"));
    new.finish().unwrap();
    assert!(
        folder.open().earlier_run(),
        "a readable file and its backup"
    );

    std::fs::write(folder.file(), b"{").unwrap();
    assert!(folder.open_passive().earlier_run(), "a passive run");
    assert!(folder.open().earlier_run(), "from the backup");

    std::fs::remove_dir_all(folder.dir.path().join(BACKUP_FOLDER)).unwrap();
    std::fs::write(folder.file(), b"{").unwrap();
    assert!(folder.open().earlier_run(), "without a backup");
    assert!(!folder.file().exists());
    let next = folder.open();
    assert_eq!(next.opened(), &Opened::Fresh);
    assert!(next.earlier_run(), "set aside and not written anew");
}

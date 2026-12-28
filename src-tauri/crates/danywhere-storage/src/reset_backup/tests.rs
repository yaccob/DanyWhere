use super::*;
use crate::settings_disk::SettingsDisk;
use danywhere_core::settings::reset::{self, ResetFailure};

fn settings_file(dir: &Path) -> PathBuf {
    dir.join("settings_store.json")
}

#[test]
fn the_backup_lies_apart_from_the_daily_ones_and_is_never_thinned_out() {
    let dir = tempfile::tempdir().unwrap();
    let path = settings_file(dir.path());
    let backup = ResetBackupFile::beside(&path);
    assert_eq!(
        backup.path(),
        dir.path().join("settings-backups/before-reset.json")
    );
    backup.write(&serde_json::json!({"made": 1})).unwrap();
    // Many runs that each leave a daily backup.
    for _ in 0..12 {
        let disk = SettingsDisk::open(&path);
        danywhere_core::settings::update(&disk, |settings| {
            settings.debug_mode = !settings.debug_mode;
            Ok(())
        })
        .unwrap();
        disk.finish().unwrap();
        assert!(!disk.backups().contains(&backup.path().to_path_buf()));
    }
    assert_eq!(backup.read().unwrap(), Some(serde_json::json!({"made": 1})));
}

#[cfg(unix)]
#[test]
fn the_backup_is_for_the_user_only_as_the_settings_file_is() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = settings_file(dir.path());
    let disk = SettingsDisk::open(&path);
    danywhere_core::settings::update(&disk, |_| Ok(())).unwrap();
    disk.flush().unwrap();
    let backup = ResetBackupFile::beside(&path);
    reset::reset_all(&disk, &backup, 1, &|_| false).unwrap();
    disk.flush().unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(backup.path()), 0o600);
    assert_eq!(mode(&path), 0o600);
    assert_eq!(mode(backup.path().parent().unwrap()), 0o700);
}

#[test]
fn a_backup_that_cant_be_written_leaves_the_settings_file_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let path = settings_file(dir.path());
    let disk = SettingsDisk::open(&path);
    danywhere_core::settings::update(&disk, |settings| {
        settings.debug_mode = true;
        Ok(())
    })
    .unwrap();
    disk.flush().unwrap();
    let before = std::fs::read(&path).unwrap();
    // A file where the backups' folder would be: nothing can be written there.
    std::fs::write(dir.path().join("settings-backups"), "in the way").unwrap();
    let backup = ResetBackupFile::beside(&path);
    let refused = reset::reset_all(&disk, &backup, 1, &|_| false);
    assert!(
        matches!(refused, Err(ResetFailure::BackupNotWritten(_))),
        "{refused:?}"
    );
    disk.flush().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(danywhere_core::settings::load(&disk).debug_mode);
}

#[test]
fn a_backup_that_doesnt_read_as_json_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let backup = ResetBackupFile::beside(&settings_file(dir.path()));
    std::fs::create_dir_all(backup.path().parent().unwrap()).unwrap();
    std::fs::write(backup.path(), "{ cut off").unwrap();
    assert!(backup.read().is_err());
    assert_eq!(reset::backup_made_at(&backup), None);
    backup.remove().unwrap();
    assert_eq!(backup.read().unwrap(), None);
    // Removing what isn't there is no failure.
    backup.remove().unwrap();
}

#[test]
fn an_earlier_backup_that_doesnt_read_is_set_aside_for_the_user_only_and_a_new_one_written() {
    let dir = tempfile::tempdir().unwrap();
    let path = settings_file(dir.path());
    let disk = SettingsDisk::open(&path);
    danywhere_core::settings::update(&disk, |_| Ok(())).unwrap();
    disk.flush().unwrap();
    let backup = ResetBackupFile::beside(&path);
    crate::private_file::create_private_folder(backup.path().parent().unwrap()).unwrap();
    backup.write(&serde_json::json!({"made": 1})).unwrap();
    std::fs::write(backup.path(), "{ cut off").unwrap();
    reset::reset_all(&disk, &backup, 9, &|_| false).unwrap();
    assert_eq!(reset::backup_made_at(&backup), Some(9));
    let aside: Vec<PathBuf> = std::fs::read_dir(backup.path().parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|file| {
            file.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("before-reset.unreadable-")
        })
        .collect();
    assert_eq!(aside.len(), 1, "{aside:?}");
    assert_eq!(std::fs::read(&aside[0]).unwrap(), b"{ cut off");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&aside[0]).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    // The reset's write is on disk, and its writer gone, before the runs
    // below open the file: one writer of it at a time, as in the app.
    drop(disk);
    // The daily backups' thinning leaves it where it is.
    for _ in 0..12 {
        let disk = SettingsDisk::open(&path);
        danywhere_core::settings::update(&disk, |settings| {
            settings.debug_mode = !settings.debug_mode;
            Ok(())
        })
        .unwrap();
        disk.finish().unwrap();
    }
    assert!(aside[0].is_file());
}

//! What an earlier run of DanyWhere leaves in the app's data folder, by
//! which a start without a settings file tells a new installation from one
//! whose file went missing. Both limits of History go by it: a missing file
//! says nothing about what the person chose, so it deletes nothing
//! (`SettingsDisk::was_unreadable`), and only a new installation gets a time
//! after which entries go (`HistoryManager::install_signs`).

use std::io::ErrorKind;
use std::path::Path;

/// Whether `dir` holds what only an earlier run leaves: a recording or a
/// note beside one, a backup of the settings, the collected context, a
/// settings file or a History set aside. Not `history.db`, which a start
/// makes itself. A folder that can't be looked into counts as one that does.
pub(crate) fn left_something(dir: &Path) -> bool {
    let holds = |path: &Path, name: fn(&str) -> bool| match std::fs::read_dir(path) {
        Ok(mut files) => {
            files.any(|file| file.map_or(true, |file| name(&file.file_name().to_string_lossy())))
        }
        Err(error) => error.kind() != ErrorKind::NotFound,
    };
    let any = |_: &str| true;
    holds(&dir.join("recordings"), any)
        || holds(&dir.join("settings-backups"), any)
        || dir.join("collected_context.json").exists()
        || holds(dir, |name| {
            name.starts_with("history.unreadable-")
                || name.starts_with("settings_store.unreadable-")
        })
}

//! DanyWhere: the log's files, `danywhere.log` and the older ones beside it
//! (`rotation`), in the log folder `AppPaths::log_dir` names.
//!
//! Up to 0.6.2 the file was `handy.log`, the name DanyWhere inherited from
//! Handy. The first start after the update renames an old `handy.log` to
//! `danywhere.log` before the logger opens it ([`adopt_legacy_log`]), so the
//! lines from before the update stay in the one file a bug report sends, and
//! no second file is left behind.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use tauri::plugin::TauriPlugin;
use tauri::Manager;

use danywhere_core::app_paths::AppPaths;

mod rotation;

use rotation::LogFiles;
pub use rotation::LIMITS;

/// The log plugin's level for the settings' `level`.
pub fn plugin_level(level: danywhere_core::settings::LogLevel) -> tauri_plugin_log::LogLevel {
    use danywhere_core::settings::LogLevel;
    match level {
        LogLevel::Trace => tauri_plugin_log::LogLevel::Trace,
        LogLevel::Debug => tauri_plugin_log::LogLevel::Debug,
        LogLevel::Info => tauri_plugin_log::LogLevel::Info,
        LogLevel::Warn => tauri_plugin_log::LogLevel::Warn,
        LogLevel::Error => tauri_plugin_log::LogLevel::Error,
    }
}

/// The log file's name; tauri-plugin-log adds `.log`.
pub const LOG_FILE_NAME: &str = "danywhere";

/// The log file's name up to 0.6.2.
const LEGACY_LOG_FILE_NAME: &str = "handy";

/// What [`adopt_legacy_log`] found and did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyLog {
    /// No `handy.log`: nothing to do.
    None,
    /// `handy.log` is now `danywhere.log`.
    Renamed,
    /// Both files exist, e.g. after an older DanyWhere ran again; neither is
    /// touched, so no line is lost and none ends up out of order.
    KeptBoth,
}

/// Renames `handy.log` in `dir` to `danywhere.log` unless `danywhere.log`
/// exists already. A missing `dir` is no error (a new installation).
pub fn adopt_legacy_log(dir: &Path) -> std::io::Result<LegacyLog> {
    let legacy = dir.join(format!("{LEGACY_LOG_FILE_NAME}.log"));
    if !legacy.is_file() {
        return Ok(LegacyLog::None);
    }
    let current = dir.join(format!("{LOG_FILE_NAME}.log"));
    if current.exists() {
        return Ok(LegacyLog::KeptBoth);
    }
    std::fs::rename(&legacy, &current)?;
    Ok(LegacyLog::Renamed)
}

/// What the plugin's run of [`adopt_legacy_log`] did, or its error, for the
/// log once the logger runs.
static ADOPTED: OnceLock<Result<LegacyLog, String>> = OnceLock::new();

/// The log folder, known once the app's folders are resolved
/// ([`log_folder_plugin`]); until then, and where it isn't known, the file
/// target drops its lines.
#[derive(Clone, Default)]
pub struct LogFolder(Arc<OnceLock<PathBuf>>);

/// A plugin that finds the log folder for the file target ([`file_target`])
/// and runs [`adopt_legacy_log`] in it. Register it after the app's folders
/// and before tauri-plugin-log: plugins set up in the order they are
/// registered, and the log plugin's setup starts the logger.
pub fn log_folder_plugin(folder: LogFolder) -> TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("danywhere-log-file")
        .setup(move |app, _api| {
            let dir = app.state::<AppPaths>().log_dir().map_err(|e| e.to_string());
            let result = dir
                .clone()
                .and_then(|dir| adopt_legacy_log(&dir).map_err(|e| e.to_string()));
            let _ = ADOPTED.set(result);
            if let Ok(dir) = dir {
                let _ = folder.0.set(dir);
            }
            Ok(())
        })
        .build()
}

/// The log plugin's target for the log's files ([`rotation`]), in the
/// folder [`log_folder_plugin`] finds.
pub fn file_target() -> (LogFolder, tauri_plugin_log::TargetKind) {
    let folder = LogFolder::default();
    let writer = FolderLog {
        folder: folder.clone(),
        files: None,
        pending: Vec::new(),
    };
    let dispatch = tauri_plugin_log::fern::Dispatch::new().chain(
        tauri_plugin_log::fern::Output::writer(Box::new(writer), "\n"),
    );
    (folder, tauri_plugin_log::TargetKind::Dispatch(dispatch))
}

/// The log's files, opened at the first record once the folder is known.
struct FolderLog {
    folder: LogFolder,
    files: Option<LogFiles>,
    pending: Vec<u8>,
}

impl Write for FolderLog {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.pending.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if self.files.is_none() {
            if let Some(dir) = self.folder.0.get() {
                self.files = Some(LogFiles::open(dir, LIMITS, Box::new(chrono::Utc::now)));
            }
        }
        let record = std::mem::take(&mut self.pending);
        match self.files.as_mut() {
            Some(files) => {
                files.write_all(&record)?;
                files.flush()
            }
            None => Ok(()),
        }
    }
}

/// Logs what [`log_folder_plugin`] did; call it once the logger runs.
pub fn log_adoption() {
    match ADOPTED.get() {
        Some(Ok(LegacyLog::Renamed)) => {
            log::info!("Log file: renamed {LEGACY_LOG_FILE_NAME}.log to {LOG_FILE_NAME}.log")
        }
        Some(Ok(LegacyLog::KeptBoth)) => log::info!(
            "Log file: {LEGACY_LOG_FILE_NAME}.log and {LOG_FILE_NAME}.log both exist; left {LEGACY_LOG_FILE_NAME}.log as it is"
        ),
        Some(Err(e)) => log::warn!("Log file: could not carry {LEGACY_LOG_FILE_NAME}.log over: {e}"),
        Some(Ok(LegacyLog::None)) | None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(dir: &Path, name: &str, text: &str) {
        fs::write(dir.join(name), text).unwrap();
    }

    fn read(dir: &Path, name: &str) -> Option<String> {
        fs::read_to_string(dir.join(name)).ok()
    }

    #[test]
    fn the_log_file_is_named_after_danywhere() {
        assert_eq!(LOG_FILE_NAME, "danywhere");
    }

    #[test]
    fn an_old_handy_log_becomes_danywhere_log() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "handy.log", "a line from 0.6.2\n");

        assert_eq!(adopt_legacy_log(dir.path()).unwrap(), LegacyLog::Renamed);
        assert_eq!(
            read(dir.path(), "danywhere.log").as_deref(),
            Some("a line from 0.6.2\n")
        );
        assert_eq!(read(dir.path(), "handy.log"), None);
    }

    #[test]
    fn both_logs_stay_as_they_are() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "handy.log", "older DanyWhere\n");
        write(dir.path(), "danywhere.log", "newer DanyWhere\n");

        assert_eq!(adopt_legacy_log(dir.path()).unwrap(), LegacyLog::KeptBoth);
        assert_eq!(
            read(dir.path(), "handy.log").as_deref(),
            Some("older DanyWhere\n")
        );
        assert_eq!(
            read(dir.path(), "danywhere.log").as_deref(),
            Some("newer DanyWhere\n")
        );
    }

    #[test]
    fn nothing_to_do_without_an_old_log() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(adopt_legacy_log(dir.path()).unwrap(), LegacyLog::None);

        write(dir.path(), "danywhere.log", "already new\n");
        assert_eq!(adopt_legacy_log(dir.path()).unwrap(), LegacyLog::None);
        assert_eq!(
            read(dir.path(), "danywhere.log").as_deref(),
            Some("already new\n")
        );
    }

    #[test]
    fn the_log_waits_for_its_folder_and_then_writes_there() {
        let dir = tempfile::tempdir().unwrap();
        let folder = LogFolder::default();
        let mut log = FolderLog {
            folder: folder.clone(),
            files: None,
            pending: Vec::new(),
        };
        writeln!(log, "before the folder is known").unwrap();
        log.flush().unwrap();
        folder.0.set(dir.path().join("logs")).unwrap();
        writeln!(log, "after").unwrap();
        log.flush().unwrap();

        assert_eq!(
            read(&dir.path().join("logs"), "danywhere.log").as_deref(),
            Some("after\n")
        );
    }

    #[test]
    fn a_missing_log_folder_is_no_error() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("logs");
        assert_eq!(adopt_legacy_log(&missing).unwrap(), LegacyLog::None);
        assert!(!missing.exists());
    }
}

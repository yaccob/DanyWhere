//! Portable mode support for Handy.
//!
//! When a file named `portable` exists next to the executable, all user data
//! (settings, models, recordings, database, logs) is stored in a `Data/`
//! directory alongside the executable instead of `%APPDATA%`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tauri::plugin::TauriPlugin;
use tauri::Manager;

use crate::app_paths::{AppPaths, SystemDirs};

static PORTABLE_DATA_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
static PREVIOUS_HF_HOME: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Detect portable mode by looking for a `portable` marker file next to the exe.
/// Must be called once at startup before Tauri initializes.
pub fn init() {
    let previous_hf_home = std::env::var_os("HF_HOME").map(PathBuf::from);
    let _ = PREVIOUS_HF_HOME.set(previous_hf_home);

    PORTABLE_DATA_DIR.get_or_init(|| {
        let exe_path = std::env::current_exe().ok()?;
        let exe_dir = exe_path.parent()?;

        let marker_path = exe_dir.join("portable");
        let data_dir = exe_dir.join("Data");

        let is_portable = if is_valid_portable_marker(&marker_path) {
            true
        } else if marker_path.exists() && data_dir.exists() {
            // Migration: v0.8.0 created an empty marker file. If we find an
            // empty/invalid marker alongside an existing Data/ dir, this is a
            // real portable install — upgrade the marker in place.
            eprintln!("[portable] upgrading legacy empty marker to magic string");
            let _ = std::fs::write(&marker_path, "Handy Portable Mode");
            true
        } else {
            false
        };

        if is_portable {
            if !data_dir.exists() {
                std::fs::create_dir_all(&data_dir).ok()?;
            }
            let hf_home = hugging_face_home(&data_dir);
            std::env::set_var("HF_HOME", &hf_home);
            eprintln!("[portable] data dir: {}", data_dir.display());
            eprintln!("[portable] Hugging Face home: {}", hf_home.display());
            Some(data_dir)
        } else {
            None
        }
    });
}

/// Return the Hugging Face home configured before portable mode redirected it.
///
/// Portable releases before v0.9.6 downloaded models to this location (or to
/// hf-hub's default cache when it is `None`). Keeping it lets the model manager
/// recognize those downloads after an upgrade without copying multi-gigabyte
/// files. New downloads never go here, but deleting a model removes its copies
/// here too, even though the cache may be shared with other applications.
pub fn previous_hf_home() -> Option<&'static PathBuf> {
    PREVIOUS_HF_HOME.get().and_then(|path| path.as_ref())
}

/// Keep hf-hub downloads inside the portable data directory. hf-hub appends
/// its own `hub` component to `HF_HOME` for model snapshots and blobs.
fn hugging_face_home(data_dir: &Path) -> PathBuf {
    data_dir.join("huggingface")
}

/// Returns `true` if running in portable mode.
pub fn is_portable() -> bool {
    PORTABLE_DATA_DIR.get().and_then(|v| v.as_ref()).is_some()
}

/// Get the portable data dir (if active). Does not require an AppHandle.
/// Returns `None` when not in portable mode.
pub fn data_dir() -> Option<&'static PathBuf> {
    PORTABLE_DATA_DIR.get().and_then(|v| v.as_ref())
}

/// Portable-aware replacement for `app.path().app_data_dir()`.
pub fn app_data_dir(app: &tauri::AppHandle) -> Result<PathBuf, tauri::Error> {
    app_data_dir_from(data_dir(), || app.path().app_data_dir())
}

/// [`app_data_dir`] with the portable data dir and the system's folder given.
fn app_data_dir_from(
    portable: Option<&PathBuf>,
    system: impl FnOnce() -> Result<PathBuf, tauri::Error>,
) -> Result<PathBuf, tauri::Error> {
    if let Some(dir) = portable {
        Ok(dir.clone())
    } else {
        system()
    }
}

/// Portable-aware replacement for `app.path().app_log_dir()`.
pub fn app_log_dir(app: &tauri::AppHandle) -> Result<PathBuf, tauri::Error> {
    app_log_dir_from(data_dir(), || app.path().app_log_dir())
}

/// [`app_log_dir`] with the portable data dir and the system's folder given.
fn app_log_dir_from(
    portable: Option<&PathBuf>,
    system: impl FnOnce() -> Result<PathBuf, tauri::Error>,
) -> Result<PathBuf, tauri::Error> {
    if let Some(dir) = portable {
        Ok(dir.join("logs"))
    } else {
        system()
    }
}

/// Resolve a relative path against the app data directory (portable-aware).
/// Replaces `app.path().resolve(path, BaseDirectory::AppData)`.
pub fn resolve_app_data(app: &tauri::AppHandle, relative: &str) -> Result<PathBuf, tauri::Error> {
    Ok(app_data_dir(app)?.join(relative))
}

/// Get the path to use with `tauri-plugin-store`.
/// Returns an absolute path in portable mode (so the store plugin writes to
/// the portable Data dir) or the original relative path otherwise.
pub fn store_path(relative: &str) -> PathBuf {
    if let Some(dir) = data_dir() {
        dir.join(relative)
    } else {
        PathBuf::from(relative)
    }
}

/// The app's folders ([`AppPaths`]), as Tauri's path resolver names them
/// and portable mode moves them. Called once, by [`app_paths_plugin`]; the
/// rest of the app reads them from the app's state.
pub fn app_paths(app: &tauri::AppHandle) -> AppPaths {
    let resolver = app.path();
    AppPaths::new(
        SystemDirs {
            app_data: resolver.app_data_dir().ok(),
            app_log: resolver.app_log_dir().ok(),
            app_cache: resolver.app_cache_dir().ok(),
            resource: resolver.resource_dir().ok(),
            home: resolver.home_dir().ok(),
        },
        data_dir().cloned(),
        previous_hf_home().cloned(),
    )
}

/// A plugin that resolves the app's folders ([`app_paths`]) once and keeps
/// them as the app's state. Register it before every other plugin: plugins
/// set up in the order they are registered, during `build`, before the
/// app's own `setup` and before anything reads the state.
pub fn app_paths_plugin() -> TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("danywhere-app-paths")
        .setup(|app, _api| {
            app.manage(app_paths(app));
            Ok(())
        })
        .build()
}

/// Check if a marker file path contains the portable magic string.
/// Extracted for testability.
fn is_valid_portable_marker(path: &std::path::Path) -> bool {
    std::fs::read_to_string(path)
        .map(|s| s.trim().starts_with("Handy Portable Mode"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_valid_magic_string_enables_portable() {
        let dir = std::env::temp_dir().join("handy_test_valid");
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("portable");
        let mut f = std::fs::File::create(&marker).unwrap();
        write!(f, "Handy Portable Mode").unwrap();
        assert!(is_valid_portable_marker(&marker));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn test_empty_file_does_not_enable_portable() {
        let dir = std::env::temp_dir().join("handy_test_empty");
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("portable");
        std::fs::File::create(&marker).unwrap();
        assert!(!is_valid_portable_marker(&marker));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn test_wrong_content_does_not_enable_portable() {
        let dir = std::env::temp_dir().join("handy_test_wrong");
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("portable");
        let mut f = std::fs::File::create(&marker).unwrap();
        write!(f, "some other content").unwrap();
        assert!(!is_valid_portable_marker(&marker));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn test_missing_file_does_not_enable_portable() {
        let path = std::path::Path::new("/nonexistent/portable");
        assert!(!is_valid_portable_marker(path));
    }

    #[test]
    fn test_legacy_empty_marker_without_data_dir_does_not_enable_portable() {
        // Empty marker alone (scoop scenario) — no Data/ dir → not portable
        let dir = std::env::temp_dir().join("handy_test_legacy_no_data");
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("portable");
        std::fs::File::create(&marker).unwrap();
        assert!(!is_valid_portable_marker(&marker));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn test_magic_string_with_whitespace_enables_portable() {
        let dir = std::env::temp_dir().join("handy_test_ws");
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("portable");
        let mut f = std::fs::File::create(&marker).unwrap();
        write!(f, "  Handy Portable Mode\n").unwrap();
        assert!(is_valid_portable_marker(&marker));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn test_hugging_face_home_is_inside_portable_data() {
        let data_dir = Path::new("portable-root").join("Data");

        assert_eq!(hugging_face_home(&data_dir), data_dir.join("huggingface"));
    }

    /// `AppPaths` gives what the old functions gave, installed and portable,
    /// with the system's folders known and unknown, errors included.
    #[test]
    fn app_paths_give_what_the_old_functions_gave() {
        let root = tempfile::tempdir().unwrap();
        let known = SystemDirs {
            app_data: Some(root.path().join("Application Support/com.yaccob.danywhere")),
            app_log: Some(root.path().join("Logs/com.yaccob.danywhere")),
            app_cache: Some(root.path().join("Caches/com.yaccob.danywhere")),
            resource: Some(root.path().join("DanyWhere.app/Contents/Resources")),
            home: Some(root.path().join("home")),
        };
        let unknown = SystemDirs::default();
        let portable = root.path().join("DanyWhere").join("Data");

        for system in [&known, &unknown] {
            for portable_dir in [None, Some(&portable)] {
                let paths = AppPaths::new(system.clone(), portable_dir.cloned(), None);
                let system_data = || system.app_data.clone().ok_or(tauri::Error::UnknownPath);
                let system_log = || system.app_log.clone().ok_or(tauri::Error::UnknownPath);
                let case = format!("portable {portable_dir:?}, system {system:?}");

                assert_eq!(
                    paths.data_dir().map_err(|e| e.to_string()),
                    app_data_dir_from(portable_dir, system_data).map_err(|e| e.to_string()),
                    "data dir, {case}"
                );
                assert_eq!(
                    paths.log_dir().map_err(|e| e.to_string()),
                    app_log_dir_from(portable_dir, system_log).map_err(|e| e.to_string()),
                    "log dir, {case}"
                );
                for name in ["theme.css", "sounds.toml", "post_process_signin.json"] {
                    assert_eq!(
                        paths.data_file(name).map_err(|e| e.to_string()),
                        app_data_dir_from(portable_dir, system_data)
                            .map(|dir| dir.join(name))
                            .map_err(|e| e.to_string()),
                        "{name}, {case}"
                    );
                }
                for (dir, name) in [
                    (paths.models_dir(), "models"),
                    (paths.recordings_dir(), "recordings"),
                ] {
                    assert_eq!(
                        dir.map_err(|e| e.to_string()),
                        app_data_dir_from(portable_dir, system_data)
                            .map(|dir| dir.join(name))
                            .map_err(|e| e.to_string()),
                        "{name}, {case}"
                    );
                }
                assert_eq!(paths.is_portable(), portable_dir.is_some(), "{case}");
            }
        }
    }

    /// A folder `AppPaths` can't name reads as Tauri's error for it.
    #[test]
    fn an_unknown_path_reads_as_tauris_error() {
        use crate::app_paths::UnknownPath;

        assert_eq!(
            UnknownPath.to_string(),
            tauri::Error::UnknownPath.to_string()
        );
        assert_eq!(
            format!("{UnknownPath:?}"),
            format!("{:?}", tauri::Error::UnknownPath)
        );
    }
}

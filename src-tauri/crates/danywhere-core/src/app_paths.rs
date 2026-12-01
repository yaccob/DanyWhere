//! The app's folders as one value (layer rework, step 1f).
//!
//! The app resolves them once at start (`portable::app_paths`, honoring
//! portable mode) and keeps them as state; core and adapter code takes
//! `&AppPaths` instead of asking the app's path resolver or `portable`.
//! Each folder is what Tauri's resolver gives, or, in portable mode, the
//! `Data/` folder next to the executable for the app's data and logs.
//!
//! A folder the system couldn't name stays unknown: asking for it gives
//! [`UnknownPath`], which reads like Tauri's own error, so callers keep the
//! messages they had.

use std::fmt;
use std::path::{Component, Path, PathBuf};

/// A folder the system couldn't name. Reads "unknown path", as the error
/// Tauri's path resolver gives for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownPath;

impl fmt::Display for UnknownPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unknown path")
    }
}

impl std::error::Error for UnknownPath {}

/// The folders the system names for the app, as Tauri's path resolver gives
/// them; `None` where it gives an error.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemDirs {
    /// The app's data folder (`app_data_dir`).
    pub app_data: Option<PathBuf>,
    /// The app's log folder (`app_log_dir`).
    pub app_log: Option<PathBuf>,
    /// The app's cache folder (`app_cache_dir`).
    pub app_cache: Option<PathBuf>,
    /// The app's bundled resources (`resource_dir`).
    pub resource: Option<PathBuf>,
    /// The user's home folder (`home_dir`).
    pub home: Option<PathBuf>,
}

/// The app's folders, resolved once at start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    system: SystemDirs,
    portable_data_dir: Option<PathBuf>,
    previous_hf_home: Option<PathBuf>,
}

impl AppPaths {
    /// The folders of an app whose system folders are `system`. In portable
    /// mode (`portable_data_dir`, the `Data/` folder next to the executable)
    /// its data and logs live there instead. `previous_hf_home` is the
    /// Hugging Face home from before portable mode redirected it.
    pub fn new(
        system: SystemDirs,
        portable_data_dir: Option<PathBuf>,
        previous_hf_home: Option<PathBuf>,
    ) -> Self {
        Self {
            system,
            portable_data_dir,
            previous_hf_home,
        }
    }

    /// Whether the app runs in portable mode.
    pub fn is_portable(&self) -> bool {
        self.portable_data_dir.is_some()
    }

    /// The app's data folder: the portable `Data/` folder, or the system's.
    pub fn data_dir(&self) -> Result<PathBuf, UnknownPath> {
        match &self.portable_data_dir {
            Some(dir) => Ok(dir.clone()),
            None => known(&self.system.app_data),
        }
    }

    /// `name` in the app's data folder (theme and sound file, sign-in, …).
    pub fn data_file(&self, name: impl AsRef<Path>) -> Result<PathBuf, UnknownPath> {
        Ok(self.data_dir()?.join(name))
    }

    /// The folder of the app's own model files.
    pub fn models_dir(&self) -> Result<PathBuf, UnknownPath> {
        self.data_file("models")
    }

    /// The folder of the History's recordings.
    pub fn recordings_dir(&self) -> Result<PathBuf, UnknownPath> {
        self.data_file("recordings")
    }

    /// The app's log folder: `logs` in the portable `Data/` folder, or the
    /// system's.
    pub fn log_dir(&self) -> Result<PathBuf, UnknownPath> {
        match &self.portable_data_dir {
            Some(dir) => Ok(dir.join("logs")),
            None => known(&self.system.app_log),
        }
    }

    /// The system's cache folder for the app, also in portable mode.
    pub fn app_cache_dir(&self) -> Result<PathBuf, UnknownPath> {
        known(&self.system.app_cache)
    }

    /// The user's home folder.
    pub fn home_dir(&self) -> Result<PathBuf, UnknownPath> {
        known(&self.system.home)
    }

    /// The bundled resource at `path`, as Tauri's resolver finds it: `..`
    /// becomes `_up_` and a root `_root_`, as the bundler stores them
    /// (`resolve_path` in tauri 2.11's `path/mod.rs`).
    pub fn resource(&self, path: impl AsRef<Path>) -> Result<PathBuf, UnknownPath> {
        let mut resolved = known(&self.system.resource)?;
        let mut relative = PathBuf::new();
        for component in path.as_ref().components() {
            match component {
                Component::Prefix(_) | Component::CurDir => {}
                Component::RootDir => relative.push("_root_"),
                Component::ParentDir => relative.push("_up_"),
                Component::Normal(part) => relative.push(part),
            }
        }
        resolved.push(relative);
        Ok(resolved)
    }

    /// The Hugging Face home from before portable mode redirected it, where
    /// portable releases before v0.9.6 downloaded models.
    pub fn previous_hf_home(&self) -> Option<&Path> {
        self.previous_hf_home.as_deref()
    }
}

/// `dir`, or [`UnknownPath`] when the system couldn't name it.
fn known(dir: &Option<PathBuf>) -> Result<PathBuf, UnknownPath> {
    dir.clone().ok_or(UnknownPath)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// System folders under `root`, as a test's stand-in for the OS's.
    fn system_in(root: &Path) -> SystemDirs {
        SystemDirs {
            app_data: Some(root.join("Application Support/com.example.app")),
            app_log: Some(root.join("Logs/com.example.app")),
            app_cache: Some(root.join("Caches/com.example.app")),
            resource: Some(root.join("App.app/Contents/Resources")),
            home: Some(root.join("home")),
        }
    }

    #[test]
    fn an_installed_app_keeps_its_data_and_logs_in_the_system_folders() {
        let root = tempfile::tempdir().unwrap();
        let system = system_in(root.path());
        let paths = AppPaths::new(system.clone(), None, None);

        let data = system.app_data.clone().unwrap();
        assert!(!paths.is_portable());
        assert_eq!(paths.data_dir(), Ok(data.clone()));
        assert_eq!(paths.data_file("theme.css"), Ok(data.join("theme.css")));
        assert_eq!(paths.models_dir(), Ok(data.join("models")));
        assert_eq!(paths.recordings_dir(), Ok(data.join("recordings")));
        assert_eq!(paths.log_dir(), Ok(system.app_log.clone().unwrap()));
        assert_eq!(paths.app_cache_dir(), Ok(system.app_cache.clone().unwrap()));
        assert_eq!(paths.home_dir(), Ok(system.home.clone().unwrap()));
    }

    #[test]
    fn a_portable_app_keeps_its_data_and_logs_next_to_the_executable() {
        let root = tempfile::tempdir().unwrap();
        let system = system_in(root.path());
        let portable = root.path().join("DanyWhere/Data");
        let paths = AppPaths::new(system.clone(), Some(portable.clone()), None);

        assert!(paths.is_portable());
        assert_eq!(paths.data_dir(), Ok(portable.clone()));
        assert_eq!(
            paths.data_file("post_process_signin.json"),
            Ok(portable.join("post_process_signin.json"))
        );
        assert_eq!(paths.models_dir(), Ok(portable.join("models")));
        assert_eq!(paths.recordings_dir(), Ok(portable.join("recordings")));
        assert_eq!(paths.log_dir(), Ok(portable.join("logs")));
        // What isn't the app's data stays where the system has it.
        assert_eq!(paths.app_cache_dir(), Ok(system.app_cache.clone().unwrap()));
        assert_eq!(paths.home_dir(), Ok(system.home.clone().unwrap()));
        assert_eq!(
            paths.resource("resources/a.png"),
            Ok(system.resource.clone().unwrap().join("resources/a.png"))
        );
    }

    #[test]
    fn a_portable_app_needs_no_system_folder_for_its_data_and_logs() {
        let paths = AppPaths::new(
            SystemDirs::default(),
            Some(PathBuf::from("/portable/Data")),
            None,
        );

        assert_eq!(paths.data_dir(), Ok(PathBuf::from("/portable/Data")));
        assert_eq!(paths.log_dir(), Ok(PathBuf::from("/portable/Data/logs")));
    }

    #[test]
    fn a_folder_the_system_cant_name_is_unknown() {
        let paths = AppPaths::new(SystemDirs::default(), None, None);

        assert_eq!(paths.data_dir(), Err(UnknownPath));
        assert_eq!(paths.data_file("theme.css"), Err(UnknownPath));
        assert_eq!(paths.models_dir(), Err(UnknownPath));
        assert_eq!(paths.recordings_dir(), Err(UnknownPath));
        assert_eq!(paths.log_dir(), Err(UnknownPath));
        assert_eq!(paths.app_cache_dir(), Err(UnknownPath));
        assert_eq!(paths.home_dir(), Err(UnknownPath));
        assert_eq!(paths.resource("resources/a.png"), Err(UnknownPath));
    }

    #[test]
    fn an_unknown_path_reads_as_tauris_error_does() {
        assert_eq!(UnknownPath.to_string(), "unknown path");
        assert_eq!(format!("{UnknownPath:?}"), "UnknownPath");
    }

    #[test]
    fn a_resource_path_is_stored_as_the_bundler_stores_it() {
        let paths = AppPaths::new(
            SystemDirs {
                resource: Some(PathBuf::from("/App.app/Contents/Resources")),
                ..SystemDirs::default()
            },
            None,
            None,
        );
        let resources = Path::new("/App.app/Contents/Resources");

        assert_eq!(
            paths.resource("resources/models/silero-vad-v6.2-F32.gguf"),
            Ok(resources.join("resources/models/silero-vad-v6.2-F32.gguf"))
        );
        assert_eq!(
            paths.resource("./resources/./tray.png"),
            Ok(resources.join("resources/tray.png"))
        );
        assert_eq!(
            paths.resource("../shared/a.wav"),
            Ok(resources.join("_up_/shared/a.wav"))
        );
        assert_eq!(
            paths.resource("/etc/a.wav"),
            Ok(resources.join("_root_/etc/a.wav"))
        );
    }

    #[test]
    fn the_previous_hugging_face_home_is_kept() {
        let none = AppPaths::new(SystemDirs::default(), None, None);
        let some = AppPaths::new(
            SystemDirs::default(),
            Some(PathBuf::from("/portable/Data")),
            Some(PathBuf::from("/home/me/.cache/huggingface")),
        );

        assert_eq!(none.previous_hf_home(), None);
        assert_eq!(
            some.previous_hf_home(),
            Some(Path::new("/home/me/.cache/huggingface"))
        );
    }
}

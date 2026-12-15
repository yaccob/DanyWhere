//! DanyWhere: the app's side of `danywhere_core::package_fit`: the system's
//! answer about the processor (`danywhere_platform::processor`), the note of
//! the version the notice was told in, and the notice at the start.

use std::path::PathBuf;

use danywhere_core::app_paths::AppPaths;
use danywhere_core::notices;
use danywhere_core::package_fit::{self, RightPackage, ToldVersion};
use danywhere_core::recognition::Computer;
use danywhere_platform::processor::{ProcessorReading, SystemProcessor};
use tauri::{AppHandle, Manager};

use super::AppSide;

/// The file in the app's data folder that holds the version the notice
/// about the package was told in last. It lies in the folder both packages
/// share, so the right package finds it too (and says nothing all the same).
pub const TOLD_FILE: &str = "wrong_package_told.txt";

/// The package this computer should run, where it runs another one.
pub fn right_package() -> Option<RightPackage> {
    package_fit::of(Computer::this(), &SystemProcessor.answer())
}

/// The note as a file.
struct ToldFile(PathBuf);

impl ToldVersion for ToldFile {
    fn told(&self) -> Option<String> {
        let text = std::fs::read_to_string(&self.0).ok()?;
        let version = text.trim();
        (!version.is_empty()).then(|| version.to_string())
    }

    fn mark_told(&self, version: &str) -> Result<(), String> {
        std::fs::write(&self.0, version).map_err(|e| format!("{}: {e}", self.0.display()))
    }
}

/// At the start: in the wrong package, the notice once per version.
pub fn report_at_start(app: &AppHandle) {
    let right = right_package();
    if let Some(right) = right {
        log::info!(
            "DanyWhere runs in the package for another processor; the right one is {}",
            right.id()
        );
    }
    let Ok(path) = app.state::<AppPaths>().data_file(TOLD_FILE) else {
        return;
    };
    let version = app.package_info().version.to_string();
    if let Some(right) = package_fit::tell_at_start(right, &ToldFile(path), &version) {
        notices::raise_without_overlay(&AppSide::of(app), package_fit::notice(right));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_reads_what_it_wrote_and_nothing_where_there_is_none() {
        let folder = tempfile::tempdir().unwrap();
        let file = ToldFile(folder.path().join(TOLD_FILE));
        assert_eq!(file.told(), None);
        file.mark_told("0.10.2").unwrap();
        assert_eq!(file.told().as_deref(), Some("0.10.2"));
        std::fs::write(folder.path().join(TOLD_FILE), " \n").unwrap();
        assert_eq!(file.told(), None);
    }

    #[test]
    fn this_build_on_this_machine_fits() {
        assert_eq!(right_package(), None);
    }
}

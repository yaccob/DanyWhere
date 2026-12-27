//! DanyWhere: the tray where the package or the system lets it down: its
//! icons without their files, and what holds where the system gives no tray.

use super::{get_icon_path, load_tray_icon, AppTheme};
use danywhere_core::app_paths::AppPaths;
use danywhere_core::tray_state::TrayIconState;
use log::error;
use std::panic::{catch_unwind, AssertUnwindSafe};
use tauri::image::Image;

/// Kept in Tauri's state where the system gave no tray at the start: the app
/// runs on with its window open (`app_ports::window_close::tray_icon_on`).
/// Before the tray is built neither this nor the tray is there.
pub struct NoTray;

/// The icon the tray is built with: idle, in `theme`.
pub fn first_icon(paths: &AppPaths, theme: AppTheme) -> Image<'static> {
    icon(
        paths,
        get_icon_path(theme, TrayIconState::Idle, false, false),
    )
}

/// The icon `name` (`get_icon_path`): the package's file, or where that can't
/// be read (a package being replaced, a damaged one) the same picture from
/// the program itself. Each state has its own there, so the tray never stays
/// on the icon of a recording that is over.
pub(super) fn icon(paths: &AppPaths, name: &str) -> Image<'static> {
    let file = paths.resource(name);
    let shown = file
        .as_ref()
        .map_or_else(|_| name.to_string(), |path| path.display().to_string());
    load_tray_icon(file.map_err(|_| tauri::Error::UnknownPath)).unwrap_or_else(|err| {
        error!("Failed to load the tray icon '{shown}': {err}; using the one built in");
        built_in(name)
    })
}

/// [`built_in`] of the files listed, compiled in as pixels, so nothing is
/// left to fail; the first one stands in for a name that isn't listed.
macro_rules! built_in_icons {
    ($first:tt $($file:tt)*) => {
        fn built_in(name: &str) -> Image<'static> {
            match name {
                $($file => tauri::include_image!($file),)*
                _ => tauri::include_image!($first),
            }
        }
    };
}

// Every icon `get_icon_path` names; a test holds them together.
built_in_icons! {
    "resources/danywhere.png"
    "resources/danywhere_manual.png"
    "resources/danywhere_manual_warning.png"
    "resources/danywhere_warning.png"
    "resources/recording.png"
    "resources/transcribing.png"
    "resources/tray_idle.png"
    "resources/tray_idle_dark.png"
    "resources/tray_idle_manual.png"
    "resources/tray_idle_manual_dark.png"
    "resources/tray_idle_manual_warning.png"
    "resources/tray_idle_manual_warning_dark.png"
    "resources/tray_idle_warning.png"
    "resources/tray_idle_warning_dark.png"
    "resources/tray_recording.png"
    "resources/tray_recording_dark.png"
    "resources/tray_transcribing.png"
    "resources/tray_transcribing_dark.png"
}

/// The tray `build` gives, or `None`, with the reason in the log, where the
/// system refuses it: on Linux a folder for the icon that can't be written,
/// or no appindicator library, for which libappindicator-sys panics; on
/// Windows no window for the icon's messages. An Explorer that isn't up yet
/// is no failure there: the icon comes once it is.
pub fn built<T>(build: impl FnOnce() -> tauri::Result<T>) -> Option<T> {
    match catch_unwind(AssertUnwindSafe(build)) {
        Ok(Ok(tray)) => Some(tray),
        Ok(Err(err)) => {
            error!("No tray icon, DanyWhere runs with its window open: {err}");
            None
        }
        // The panic's own words are in the log already (`panic_log`).
        Err(_) => {
            error!("No tray icon, DanyWhere runs with its window open: building it panicked");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{built, first_icon, icon};
    use crate::tray::{get_icon_path, AppTheme};
    use danywhere_core::app_paths::{AppPaths, SystemDirs};
    use danywhere_core::tray_state::TrayIconState;
    use std::path::{Path, PathBuf};
    use tauri::image::Image;

    const THEMES: [AppTheme; 3] = [AppTheme::Dark, AppTheme::Light, AppTheme::Colored];

    fn paths(resource: Option<PathBuf>) -> AppPaths {
        AppPaths::new(
            SystemDirs {
                resource,
                ..SystemDirs::default()
            },
            None,
            None,
        )
    }

    fn name(theme: &AppTheme) -> &'static str {
        get_icon_path(theme.clone(), TrayIconState::Idle, false, false)
    }

    /// The icon of `theme` as the package has it.
    fn shipped(theme: &AppTheme) -> Image<'static> {
        Image::from_path(Path::new(env!("CARGO_MANIFEST_DIR")).join(name(theme))).unwrap()
    }

    fn is_the_shipped_one(icon: &Image<'_>, theme: &AppTheme) -> bool {
        let shipped = shipped(theme);
        icon.rgba() == shipped.rgba()
            && (icon.width(), icon.height()) == (shipped.width(), shipped.height())
    }

    /// The first icon of each theme from a package whose icon files hold
    /// `bytes`; `None`: they are missing.
    fn expect_shipped_despite(bytes: Option<&[u8]>) {
        let package = tempfile::tempdir().unwrap();
        for theme in THEMES {
            if let Some(bytes) = bytes {
                let file = package.path().join(name(&theme));
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, bytes).unwrap();
            }
            let icon = first_icon(&paths(Some(package.path().into())), theme.clone());
            assert!(is_the_shipped_one(&icon, &theme), "{theme:?}");
        }
    }

    #[test]
    fn a_missing_file_still_gives_the_themes_icon() {
        expect_shipped_despite(None);
    }

    #[test]
    fn a_file_that_is_no_png_still_gives_the_themes_icon() {
        expect_shipped_despite(Some(b"not a picture"));
    }

    #[test]
    fn a_file_cut_off_while_it_is_copied_still_gives_the_themes_icon() {
        let whole =
            std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(name(&AppTheme::Dark)))
                .unwrap();
        expect_shipped_despite(Some(&whole[..whole.len() / 2]));
        expect_shipped_despite(Some(b""));
    }

    #[test]
    fn an_unknown_resource_folder_still_gives_the_themes_icon() {
        for theme in THEMES {
            let icon = first_icon(&paths(None), theme.clone());
            assert!(is_the_shipped_one(&icon, &theme), "{theme:?}");
        }
    }

    /// Every icon the tray can show, with its file missing, damaged or in a
    /// folder nobody can name: otherwise the icon before it stays, and a
    /// recording that is over still shows as one.
    #[test]
    fn every_state_has_its_own_icon_without_the_files() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let empty = tempfile::tempdir().unwrap();
        let damaged = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(damaged.path().join("resources")).unwrap();
        let mut wrong = Vec::new();
        for theme in THEMES {
            for state in [
                TrayIconState::Idle,
                TrayIconState::Recording,
                TrayIconState::Transcribing,
            ] {
                for (badge, manual) in [(false, false), (false, true), (true, false), (true, true)]
                {
                    let name = get_icon_path(theme.clone(), state, badge, manual);
                    std::fs::write(damaged.path().join(name), b"not a picture").unwrap();
                    let shipped = Image::from_path(manifest.join(name)).unwrap();
                    for folder in [None, Some(empty.path()), Some(damaged.path())] {
                        let shown = icon(&paths(folder.map(PathBuf::from)), name);
                        if shown.rgba() != shipped.rgba() {
                            wrong.push(name);
                        }
                    }
                }
            }
        }
        wrong.sort_unstable();
        wrong.dedup();
        assert_eq!(wrong, Vec::<&str>::new());
    }

    #[test]
    fn a_readable_file_is_taken_as_it_is() {
        // Another picture than the one built in, so it shows which it was.
        let package = tempfile::tempdir().unwrap();
        let other = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/recording.png");
        for theme in THEMES {
            let file = package.path().join(name(&theme));
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::copy(&other, file).unwrap();
            let icon = first_icon(&paths(Some(package.path().into())), theme.clone());
            assert!(
                icon.rgba() == Image::from_path(&other).unwrap().rgba(),
                "{theme:?}"
            );
        }
    }

    #[test]
    fn a_tray_the_system_gives_is_kept() {
        assert_eq!(built(|| Ok(7)), Some(7));
    }

    #[test]
    fn a_tray_the_system_refuses_ends_nothing() {
        let refused = || Err::<(), _>(tauri::Error::FailedToReceiveMessage);
        assert_eq!(built(refused), None);
    }

    #[test]
    fn a_tray_whose_library_is_missing_ends_nothing() {
        // libappindicator-sys panics where Linux has no such library.
        let missing = || -> tauri::Result<()> { panic!("Failed to load the library") };
        assert_eq!(built(missing), None);
    }
}

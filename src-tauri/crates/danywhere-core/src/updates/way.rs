//! DanyWhere: what a copy does once it found an update. Looking for one and
//! installing it are two things: every copy may look (the setting
//! `update_checks` decides), but not every copy can install what it finds.
//! The last step differs; the notice and the notes are the same everywhere.

use serde::{Deserialize, Serialize};
use specta::Type;

/// How this copy was installed, as far as updates are concerned. The app
/// reads it (`update_checks` in the app: the bundle type, the tools it
/// needs, `DANYWHERE_DISABLE_UPDATER`, the portable marker).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Packaging {
    /// Updates are switched off from outside (`DANYWHERE_DISABLE_UPDATER`,
    /// the Nix package): whoever built the package keeps it up to date.
    pub switched_off_from_outside: bool,
    /// The updater can install an update over this copy (on Linux an
    /// AppImage, or a deb or rpm whose tool is there).
    pub installs_itself: bool,
    /// The system asks for the password while it installs (deb and rpm on
    /// Linux, which install for every user of the computer).
    pub asks_for_password: bool,
    /// The portable copy on Windows.
    pub portable: bool,
}

/// The way an update found reaches this copy.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum UpdateWay {
    /// DanyWhere downloads and installs it and starts again.
    InstallsItself,
    /// The same, and the system asks for the password on the way.
    InstallsWithPassword,
    /// The button downloads the new version's installer from DanyWhere's
    /// own releases; installed into the same folder, everything stays.
    DownloadsInstaller,
    /// The system's package manager brings it, once it offers it: a
    /// distribution's package, one built by somebody else, or updates
    /// switched off from outside. Nothing to press but "Got It".
    ByPackageManager,
}

impl UpdateWay {
    /// The way of a copy packaged as `packaging`. Updates switched off from
    /// outside win over everything: somebody decided the copy is kept
    /// up to date from there.
    pub fn of(packaging: Packaging) -> Self {
        if packaging.switched_off_from_outside {
            Self::ByPackageManager
        } else if packaging.portable {
            Self::DownloadsInstaller
        } else if !packaging.installs_itself {
            Self::ByPackageManager
        } else if packaging.asks_for_password {
            Self::InstallsWithPassword
        } else {
            Self::InstallsItself
        }
    }

    /// Whether DanyWhere installs the update itself, with its button.
    pub fn installs(self) -> bool {
        matches!(self, Self::InstallsItself | Self::InstallsWithPassword)
    }
}

/// Whether this copy looks for updates by itself: the setting alone, on
/// every way, since a copy that can't install still tells what comes.
pub fn may_look(checks: super::UpdateChecks, _way: UpdateWay) -> bool {
    checks.looks()
}

#[cfg(test)]
mod tests {
    use super::super::UpdateChecks;
    use super::*;

    fn packaging() -> Packaging {
        Packaging {
            installs_itself: true,
            ..Packaging::default()
        }
    }

    #[test]
    fn an_ordinary_copy_installs_itself() {
        assert_eq!(UpdateWay::of(packaging()), UpdateWay::InstallsItself);
        assert!(UpdateWay::InstallsItself.installs());
    }

    #[test]
    fn deb_and_rpm_install_with_the_password() {
        let way = UpdateWay::of(Packaging {
            asks_for_password: true,
            ..packaging()
        });
        assert_eq!(way, UpdateWay::InstallsWithPassword);
        assert!(way.installs());
    }

    #[test]
    fn the_portable_copy_downloads_the_installer() {
        let way = UpdateWay::of(Packaging {
            portable: true,
            ..packaging()
        });
        assert_eq!(way, UpdateWay::DownloadsInstaller);
        assert!(!way.installs());
    }

    #[test]
    fn a_copy_that_cant_install_leaves_it_to_the_package_manager() {
        let way = UpdateWay::of(Packaging {
            installs_itself: false,
            ..packaging()
        });
        assert_eq!(way, UpdateWay::ByPackageManager);
        assert!(!way.installs());
    }

    #[test]
    fn updates_switched_off_from_outside_win() {
        for portable in [false, true] {
            let way = UpdateWay::of(Packaging {
                switched_off_from_outside: true,
                portable,
                ..packaging()
            });
            assert_eq!(way, UpdateWay::ByPackageManager, "portable: {portable}");
        }
    }

    #[test]
    fn looking_is_the_settings_and_installing_the_ways() {
        for way in [
            UpdateWay::InstallsItself,
            UpdateWay::InstallsWithPassword,
            UpdateWay::DownloadsInstaller,
            UpdateWay::ByPackageManager,
        ] {
            assert!(may_look(UpdateChecks::Daily, way), "{way:?}");
            assert!(may_look(UpdateChecks::Start, way), "{way:?}");
            assert!(!may_look(UpdateChecks::Never, way), "{way:?}");
        }
    }
}

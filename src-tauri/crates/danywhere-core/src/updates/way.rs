//! DanyWhere: what a copy does once it found an update. Looking for one and
//! installing it are two things: every copy may look (the setting
//! `update_checks` decides), but not every copy can install what it finds.
//! The last step differs; the notice and the notes are the same everywhere.

use serde::{Deserialize, Serialize};
use specta::Type;

/// What whoever packaged this copy switched off from outside, with the
/// variable `DANYWHERE_DISABLE_UPDATER` (the Nix package sets it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SwitchedOff {
    /// Nothing: not set, or set to a value that says no (`0`, `false`, …).
    #[default]
    Nothing,
    /// The installing (`1`, `true`, `yes`, `on`, any other value): the
    /// package's own way keeps the copy up to date. It still looks, as the
    /// setting `update_checks` says, and the person may choose "Never".
    Installing,
    /// The installing and the looking (`all`): no request for an update
    /// at all, and the setting stays at "Never" (since 2026-12-17).
    Everything,
}

impl SwitchedOff {
    /// The value of `DANYWHERE_DISABLE_UPDATER` as it is read.
    pub fn of(value: Option<&str>) -> Self {
        let Some(value) = value.map(|value| value.trim().to_ascii_lowercase()) else {
            return Self::Nothing;
        };
        match value.as_str() {
            "" | "0" | "false" | "no" | "off" => Self::Nothing,
            "all" => Self::Everything,
            _ => Self::Installing,
        }
    }

    /// The setting `update_checks` is locked at "Never": nothing looks,
    /// neither by itself nor by hand.
    pub fn locks_looking(self) -> bool {
        self == Self::Everything
    }
}

/// How this copy was installed, as far as updates are concerned. The app
/// reads it (`update_checks` in the app: the bundle type, the tools it
/// needs, `DANYWHERE_DISABLE_UPDATER`, the portable marker, Homebrew's
/// record of the cask).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Packaging {
    /// Updates are switched off from outside (`DANYWHERE_DISABLE_UPDATER`,
    /// the Nix package): whoever built the package keeps it up to date.
    pub switched_off_from_outside: bool,
    /// Installed with Homebrew's cask `yaccob/tap/danywhere` on macOS.
    pub homebrew: bool,
    /// The updater can install an update over this copy (on Linux an
    /// AppImage, or a deb or rpm whose tool is there).
    pub installs_itself: bool,
    /// The system asks for the password while it installs (deb and rpm on
    /// Linux, which install for every user of the computer).
    pub asks_for_password: bool,
    /// The portable copy on Windows.
    pub portable: bool,
}

/// The command that updates a copy from Homebrew's cask. The cask lies in
/// DanyWhere's own tap, so it is named with it.
pub const HOMEBREW_COMMAND: &str = "brew upgrade --cask yaccob/tap/danywhere";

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
    /// DanyWhere installs it itself, as the cask's `auto_updates true` says
    /// the app does, and the view also names the command for whoever
    /// updates with Homebrew ([`HOMEBREW_COMMAND`]). Neither way harms the
    /// other: what `brew upgrade` does with a copy that updated itself
    /// depends on Homebrew's version (7.0.21 compares the app's own version
    /// with the cask's, installs only an older one and notes the version of
    /// a current one; older versions passed over a cask with `auto_updates`
    /// unless asked with `--greedy`), and without `--greedy` none of them
    /// installs the cask's version over a newer copy.
    Homebrew,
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
        } else if packaging.homebrew {
            Self::Homebrew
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
        matches!(
            self,
            Self::InstallsItself | Self::InstallsWithPassword | Self::Homebrew
        )
    }
}

/// Whether this copy looks for updates by itself: the setting alone, on
/// every way, since a copy that can't install still tells what comes;
/// only a packager who switched off everything (`all`) stops it.
pub fn may_look(checks: super::UpdateChecks, switched_off: SwitchedOff) -> bool {
    !switched_off.locks_looking() && checks.looks()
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

    /// Each kind of copy with the last step it gets.
    #[test]
    fn each_kind_of_copy_gets_its_last_step() {
        let ours = packaging();
        let cases: [(&str, Packaging, UpdateWay); 9] = [
            ("from our page", ours, UpdateWay::InstallsItself),
            (
                "deb or rpm",
                Packaging {
                    asks_for_password: true,
                    ..ours
                },
                UpdateWay::InstallsWithPassword,
            ),
            (
                "Homebrew",
                Packaging {
                    homebrew: true,
                    ..ours
                },
                UpdateWay::Homebrew,
            ),
            (
                "portable on Windows",
                Packaging {
                    portable: true,
                    ..ours
                },
                UpdateWay::DownloadsInstaller,
            ),
            (
                "AUR or a distribution's own build",
                Packaging {
                    installs_itself: false,
                    ..ours
                },
                UpdateWay::ByPackageManager,
            ),
            (
                "Nix",
                Packaging {
                    switched_off_from_outside: true,
                    ..ours
                },
                UpdateWay::ByPackageManager,
            ),
            (
                "Homebrew with updates switched off from outside",
                Packaging {
                    switched_off_from_outside: true,
                    homebrew: true,
                    ..ours
                },
                UpdateWay::ByPackageManager,
            ),
            (
                "Homebrew in a portable folder (never both, the cask wins)",
                Packaging {
                    homebrew: true,
                    portable: true,
                    ..ours
                },
                UpdateWay::Homebrew,
            ),
            (
                "nothing installs it, nothing switched off",
                Packaging::default(),
                UpdateWay::ByPackageManager,
            ),
        ];
        for (kind, packaging, way) in cases {
            assert_eq!(UpdateWay::of(packaging), way, "{kind}");
        }
    }

    #[test]
    fn homebrews_copy_installs_itself_and_names_the_taps_command() {
        assert!(UpdateWay::Homebrew.installs());
        assert_eq!(HOMEBREW_COMMAND, "brew upgrade --cask yaccob/tap/danywhere");
    }

    #[test]
    fn the_variable_switches_off_the_installing_or_everything() {
        for value in [
            None,
            Some(""),
            Some("0"),
            Some("false"),
            Some(" No "),
            Some("off"),
        ] {
            assert_eq!(SwitchedOff::of(value), SwitchedOff::Nothing, "{value:?}");
        }
        for value in [
            Some("1"),
            Some("true"),
            Some("YES"),
            Some("on"),
            Some("nix"),
        ] {
            assert_eq!(SwitchedOff::of(value), SwitchedOff::Installing, "{value:?}");
        }
        for value in [Some("all"), Some(" ALL ")] {
            assert_eq!(SwitchedOff::of(value), SwitchedOff::Everything, "{value:?}");
        }
        assert!(!SwitchedOff::Nothing.locks_looking());
        assert!(!SwitchedOff::Installing.locks_looking());
        assert!(SwitchedOff::Everything.locks_looking());
    }

    #[test]
    fn looking_is_the_settings_unless_everything_is_switched_off() {
        for switched_off in [SwitchedOff::Nothing, SwitchedOff::Installing] {
            assert!(
                may_look(UpdateChecks::Daily, switched_off),
                "{switched_off:?}"
            );
            assert!(
                may_look(UpdateChecks::Start, switched_off),
                "{switched_off:?}"
            );
            assert!(
                !may_look(UpdateChecks::Never, switched_off),
                "{switched_off:?}"
            );
        }
        for checks in [
            UpdateChecks::Daily,
            UpdateChecks::Start,
            UpdateChecks::Never,
        ] {
            assert!(!may_look(checks, SwitchedOff::Everything), "{checks:?}");
        }
    }
}

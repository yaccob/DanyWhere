//! How this copy was installed, as far as updates are concerned, and
//! whether a packager switched looking for them off from outside. Every
//! copy looks as the user's setting says, also one that can't install its
//! own update (it shows the way its package takes instead); only
//! `DANYWHERE_DISABLE_UPDATER=all` locks the setting at "Never".

/// How this build was packaged, as far as the updater is concerned. Mirrors
/// the Linux cases of `tauri::utils::platform::BundleType`; `Other` covers
/// every other stamped type and `None` (at the call site) a binary the bundler
/// did not stamp, such as a source, AUR or other distro build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
enum BundleKind {
    AppImage,
    Deb,
    Rpm,
    Other,
}

/// Whether the updater plugin can install an update on Linux. It runs
/// `dpkg -i` for a deb build, `rpm -U` for an rpm build, and otherwise swaps
/// the running AppImage. A build with no bundle type, or one whose tool is
/// missing (the deb repacked for Arch), would only fail after a password
/// prompt. Pure so it can be tested on any OS.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn linux_self_update_possible(kind: Option<BundleKind>, has_tool: impl Fn(&str) -> bool) -> bool {
    match kind {
        Some(BundleKind::AppImage) => true,
        Some(BundleKind::Deb) => has_tool("dpkg"),
        Some(BundleKind::Rpm) => has_tool("rpm"),
        Some(BundleKind::Other) | None => false,
    }
}

/// The bundle type the bundler stamped into this binary, `None` for one it
/// didn't stamp (a source, AUR or other distro build).
#[cfg(target_os = "linux")]
fn linux_bundle_kind() -> Option<BundleKind> {
    use tauri::utils::config::BundleType;
    use tauri::utils::platform::bundle_type;

    bundle_type().map(|b| match b {
        BundleType::AppImage => BundleKind::AppImage,
        BundleType::Deb => BundleKind::Deb,
        BundleType::Rpm => BundleKind::Rpm,
        _ => BundleKind::Other,
    })
}

#[cfg(target_os = "linux")]
fn linux_has_tool(name: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;

    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(std::path::PathBuf::from))
        .any(|dir| {
            std::fs::metadata(dir.join(name))
                .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
        })
}

#[cfg(target_os = "linux")]
fn self_update_possible() -> bool {
    linux_self_update_possible(linux_bundle_kind(), linux_has_tool)
}

#[cfg(not(target_os = "linux"))]
fn self_update_possible() -> bool {
    true
}

/// DanyWhere: whether the system asks for the password while the update
/// installs: a deb or rpm on Linux, installed for every user of the
/// computer. Pure so it can be tested on any OS.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn linux_asks_for_password(kind: Option<BundleKind>) -> bool {
    matches!(kind, Some(BundleKind::Deb | BundleKind::Rpm))
}

#[cfg(target_os = "linux")]
fn asks_for_password() -> bool {
    linux_asks_for_password(linux_bundle_kind())
}

#[cfg(not(target_os = "linux"))]
fn asks_for_password() -> bool {
    false
}

/// DanyWhere: what `DANYWHERE_DISABLE_UPDATER` (or its old name) switches
/// off: `1` the installing (the Nix package, whose store is immutable),
/// `all` the looking too. Read once, since it can't change during a run.
pub fn switched_off() -> danywhere_core::updates::way::SwitchedOff {
    use std::sync::OnceLock;
    static SWITCHED_OFF: OnceLock<danywhere_core::updates::way::SwitchedOff> = OnceLock::new();
    *SWITCHED_OFF.get_or_init(|| {
        danywhere_core::updates::way::SwitchedOff::of(
            danywhere_core::env_vars::env_var("DANYWHERE_DISABLE_UPDATER").as_deref(),
        )
    })
}

/// DanyWhere: how this copy was installed, as far as updates are concerned,
/// for the core's rule of the last step (`danywhere_core::updates::way`).
pub fn packaging() -> danywhere_core::updates::way::Packaging {
    danywhere_core::updates::way::Packaging {
        switched_off_from_outside: switched_off()
            != danywhere_core::updates::way::SwitchedOff::Nothing,
        homebrew: from_homebrew(),
        installs_itself: self_update_possible(),
        asks_for_password: asks_for_password(),
        portable: crate::portable::is_portable(),
    }
}

/// Looking for updates is locked: the packager switched off everything
/// (`DANYWHERE_DISABLE_UPDATER=all`), so the setting stays at "Never" and
/// nothing looks, neither by itself nor by hand. Without that every copy
/// looks as the setting says.
pub fn looking_locked() -> bool {
    switched_off().locks_looking()
}

/// Where Homebrew keeps its record of the cask `danywhere`: under the
/// prefix of Apple silicon and of Intel Macs.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const CASKROOMS: [&str; 2] = [
    "/opt/homebrew/Caskroom/danywhere",
    "/usr/local/Caskroom/danywhere",
];

/// Whether the program `exe` is the copy Homebrew's cask put there: the
/// bundle `DanyWhere.app` in `/Applications` or `~/Applications` (the
/// cask's `app` and its `--appdir` for one user), and Homebrew keeps the
/// cask installed. A copy dragged there from our page while the cask is
/// installed too counts as Homebrew's: it is the same place, and the cask
/// would put its own there. Pure so it can be tested on any OS.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn homebrew_copy(
    exe: &std::path::Path,
    home: Option<&std::path::Path>,
    exists: impl Fn(&std::path::Path) -> bool,
) -> bool {
    let Some(bundle) = exe
        .parent()
        .and_then(std::path::Path::parent)
        .and_then(std::path::Path::parent)
    else {
        return false;
    };
    if bundle.file_name() != Some(std::ffi::OsStr::new("DanyWhere.app")) {
        return false;
    }
    let folder = bundle.parent();
    let in_applications = folder == Some(std::path::Path::new("/Applications"))
        || home.is_some_and(|home| folder == Some(home.join("Applications").as_path()));
    in_applications
        && CASKROOMS
            .iter()
            .any(|caskroom| exists(std::path::Path::new(caskroom)))
}

#[cfg(target_os = "macos")]
fn from_homebrew() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    homebrew_copy(&exe, home.as_deref(), |path| path.is_dir())
}

/// Homebrew's casks are macOS's alone.
#[cfg(not(target_os = "macos"))]
fn from_homebrew() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_self_update_possible_depends_on_bundle_and_tool() {
        let all = |_: &str| true;
        let none = |_: &str| false;
        let only = |want: &'static str| move |name: &str| name == want;

        assert!(linux_self_update_possible(Some(BundleKind::AppImage), none));
        assert!(linux_self_update_possible(Some(BundleKind::Deb), all));
        assert!(linux_self_update_possible(
            Some(BundleKind::Deb),
            only("dpkg")
        ));
        assert!(!linux_self_update_possible(Some(BundleKind::Deb), none));
        assert!(!linux_self_update_possible(
            Some(BundleKind::Deb),
            only("rpm")
        ));
        assert!(linux_self_update_possible(
            Some(BundleKind::Rpm),
            only("rpm")
        ));
        assert!(!linux_self_update_possible(Some(BundleKind::Rpm), none));
        assert!(!linux_self_update_possible(
            Some(BundleKind::Rpm),
            only("dpkg")
        ));
        assert!(!linux_self_update_possible(Some(BundleKind::Other), all));
        assert!(!linux_self_update_possible(None, all));
    }

    #[test]
    fn a_copy_from_homebrews_cask_is_told_by_its_place_and_the_caskroom() {
        use std::path::Path;
        let exe = Path::new("/Applications/DanyWhere.app/Contents/MacOS/danywhere");
        let home = Path::new("/Users/someone");
        let caskroom = |want: &'static str| move |path: &Path| path == Path::new(want);
        let nothing = |_: &Path| false;

        assert!(homebrew_copy(
            exe,
            Some(home),
            caskroom("/opt/homebrew/Caskroom/danywhere")
        ));
        assert!(homebrew_copy(
            exe,
            None,
            caskroom("/usr/local/Caskroom/danywhere")
        ));
        // No record of the cask: from our page.
        assert!(!homebrew_copy(exe, Some(home), nothing));
        // Another cask's record says nothing.
        assert!(!homebrew_copy(
            exe,
            Some(home),
            caskroom("/opt/homebrew/Caskroom/handy")
        ));
        // `--appdir=~/Applications`.
        let own = Path::new("/Users/someone/Applications/DanyWhere.app/Contents/MacOS/danywhere");
        assert!(homebrew_copy(
            own,
            Some(home),
            caskroom("/opt/homebrew/Caskroom/danywhere")
        ));
        assert!(!homebrew_copy(
            own,
            None,
            caskroom("/opt/homebrew/Caskroom/danywhere")
        ));
        // A copy elsewhere (Downloads, a dev build) isn't the cask's.
        for other in [
            "/Users/someone/Downloads/DanyWhere.app/Contents/MacOS/danywhere",
            "/Applications/DanyWhere Dev.app/Contents/MacOS/danywhere",
            "/Users/someone/src/DanyWhere/src-tauri/target/debug/danywhere",
            "danywhere",
        ] {
            assert!(
                !homebrew_copy(
                    Path::new(other),
                    Some(home),
                    caskroom("/opt/homebrew/Caskroom/danywhere")
                ),
                "{other}"
            );
        }
    }

    #[test]
    fn only_deb_and_rpm_ask_for_the_password() {
        assert!(linux_asks_for_password(Some(BundleKind::Deb)));
        assert!(linux_asks_for_password(Some(BundleKind::Rpm)));
        assert!(!linux_asks_for_password(Some(BundleKind::AppImage)));
        assert!(!linux_asks_for_password(Some(BundleKind::Other)));
        assert!(!linux_asks_for_password(None));
    }
}

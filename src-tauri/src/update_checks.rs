//! Whether DanyWhere checks for updates: the user's setting, unless this
//! build can't install its own update or the environment forbids it. Moved
//! out of the settings model, as it asks the packaging and the environment
//! (layer rework, step 1a).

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

/// DanyWhere: how this copy was installed, as far as updates are concerned,
/// for the core's rule of the last step (`danywhere_core::updates::way`).
pub fn packaging() -> danywhere_core::updates::way::Packaging {
    danywhere_core::updates::way::Packaging {
        switched_off_from_outside: danywhere_core::env_vars::env_flag_enabled(
            "DANYWHERE_DISABLE_UPDATER",
        ),
        installs_itself: self_update_possible(),
        asks_for_password: asks_for_password(),
        portable: crate::portable::is_portable(),
    }
}

/// Update checks are forced off (without touching the persisted setting) when
/// `DANYWHERE_DISABLE_UPDATER` (or its old name) is set — e.g. by the Nix package, since self-update
/// can't work against an immutable /nix/store install — or when this build
/// cannot install its own update (see `linux_self_update_possible`).
pub fn forced_disabled() -> bool {
    use std::sync::OnceLock;
    static IS_UPDATER_DISABLED: OnceLock<bool> = OnceLock::new();
    *IS_UPDATER_DISABLED.get_or_init(|| {
        danywhere_core::env_vars::env_flag_enabled("DANYWHERE_DISABLE_UPDATER")
            || !self_update_possible()
    })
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
    fn only_deb_and_rpm_ask_for_the_password() {
        assert!(linux_asks_for_password(Some(BundleKind::Deb)));
        assert!(linux_asks_for_password(Some(BundleKind::Rpm)));
        assert!(!linux_asks_for_password(Some(BundleKind::AppImage)));
        assert!(!linux_asks_for_password(Some(BundleKind::Other)));
        assert!(!linux_asks_for_password(None));
    }
}

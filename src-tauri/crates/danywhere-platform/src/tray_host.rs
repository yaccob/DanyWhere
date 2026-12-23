//! DanyWhere: whether the desktop shows tray icons at all, for what the
//! app says as its window is closed (`danywhere_core::window_close`).
//!
//! macOS and Windows always do. On Linux an icon shows where something hosts
//! it: a StatusNotifier host (KDE Plasma, GNOME with its AppIndicator
//! extension, most panels), which the watcher on the session bus knows of,
//! or on X11 the older system tray, whose place an X selection holds. GNOME
//! without the extension has neither, and nobody tells the app.

/// Whether a tray icon is there to see. On Linux it asks the session bus and
/// the X server, half a second at most for the bus: not on the main thread. What
/// can't be told counts as no.
pub fn shows_tray_icons() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::status_notifier_host() || linux::x11_system_tray()
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::time::Duration;

    use log::debug;
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::ConnectionExt as _;

    const ASK_WITHIN: Duration = Duration::from_millis(500);

    const WATCHER: &str = "org.kde.StatusNotifierWatcher";

    /// Whether the watcher says that a host shows the icons.
    pub(super) fn status_notifier_host() -> bool {
        host_registered().unwrap_or_else(|e| {
            debug!("Tray icons: no StatusNotifier watcher answered ({e})");
            false
        })
    }

    fn host_registered() -> zbus::Result<bool> {
        let bus = zbus::blocking::connection::Builder::session()?
            .method_timeout(ASK_WITHIN)
            .build()?;
        let answer = bus.call_method(
            Some(WATCHER),
            "/StatusNotifierWatcher",
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(WATCHER, "IsStatusNotifierHostRegistered"),
        )?;
        let value: zbus::zvariant::OwnedValue = answer.body().deserialize()?;
        Ok(bool::try_from(value)?)
    }

    /// Whether X11's system tray is there. Not under Wayland, where the
    /// icon can't go into one.
    pub(super) fn x11_system_tray() -> bool {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            return false;
        }
        system_tray_owned().unwrap_or_else(|e| {
            debug!("Tray icons: the X server didn't say ({e})");
            false
        })
    }

    fn system_tray_owned() -> Result<bool, Box<dyn std::error::Error>> {
        let (x, screen) = x11rb::connect(None)?;
        let name = format!("_NET_SYSTEM_TRAY_S{screen}");
        let selection = x.intern_atom(true, name.as_bytes())?.reply()?.atom;
        if selection == x11rb::NONE {
            return Ok(false);
        }
        let owner = x.get_selection_owner(selection)?.reply()?.owner;
        let _ = x.flush();
        Ok(owner != x11rb::NONE)
    }
}

#[cfg(test)]
mod tests {
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn macos_and_windows_always_show_them() {
        assert!(super::shows_tray_icons());
    }
}

//! DanyWhere: the keys DanyWhere sends itself after a dictation's text, as
//! they leave through Enigo: the core's [`KeySender`]
//! (`danywhere_core::own_keys`, which decides how each key goes out).
//!
//! - The mark: handy-keys lets an event pass unjudged that carries the
//!   value [`HANDY_KEYS_PASS_MARK`], in `EventSourceUserData` on macOS and
//!   in `dwExtraInfo` on Windows. A marked key goes out through an Enigo of
//!   its own that sets it, so the paste chord and typed text keep Enigo's
//!   usual mark.
//! - The window in front ([`front_window`]), by which a key a shortcut took
//!   goes out after the recording only where it was meant to.

use std::time::Duration;

use danywhere_core::append_text::{AppendKey, KeyPlatform};
use danywhere_core::own_keys::{KeySender, OwnKeys, Reach};
use enigo::{Direction, Enigo, Key, Keyboard, Settings};

use crate::platform_host::PlatformHost;

/// The value handy-keys' event tap (macOS) and keyboard hook (Windows) let
/// pass without judging the event: the mark it puts on the events it sends
/// on for a tapped tap-through key ("HKTT", `REPLAY_MARKER` and
/// `REPLAY_EXTRA_INFO` in `src/platform/macos/listener.rs` and
/// `src/platform/windows/listener.rs` of the pinned fork). The library
/// doesn't export it; a new pin has to keep it, or export it.
pub const HANDY_KEYS_PASS_MARK: u32 = 0x484B_5454;

/// Pause between two key presses, so the app in front handles each one.
pub const KEY_GAP: Duration = Duration::from_millis(30);

/// How the keys DanyWhere sends reach the application with the shortcut
/// backend `host`'s settings choose, on this system, now (macOS's Secure
/// Input counts).
pub fn reach_for(host: &dyn PlatformHost) -> Reach {
    Reach::of(
        danywhere_core::settings_access::read(host).keyboard_implementation,
        KeyPlatform::current(),
    )
    .with_secure_input(crate::secure_input::is_enabled_now())
}

/// The window in front, named so that two names are equal only for the
/// same window: macOS the application's id with its frontmost window's
/// frame (the window list gives no id without Screen Recording), Windows
/// the foreground window's handle, Linux on X11 `_NET_ACTIVE_WINDOW`. `None`
/// where the system doesn't say: Wayland, DanyWhere itself in front.
pub fn front_window() -> Option<String> {
    platform::front_window()
}

/// Sends `keys` through `enigo` (marked ones through an Enigo of their
/// own), as `own` decides for `reach`, [`KEY_GAP`] apart.
pub fn send(
    enigo: &mut Enigo,
    keys: &[AppendKey],
    own: Option<&OwnKeys>,
    reach: Reach,
) -> Result<(), String> {
    let mut sender = EnigoKeys {
        plain: enigo,
        marked: None,
    };
    match own {
        Some(own) => own.send(keys, reach, &mut sender, KEY_GAP),
        // Nobody listens for them: no shortcut handler to tell.
        None => OwnKeys::new().send(keys, reach, &mut sender, KEY_GAP),
    }
}

struct EnigoKeys<'a> {
    plain: &'a mut Enigo,
    /// Made at the first marked key.
    marked: Option<Enigo>,
}

impl EnigoKeys<'_> {
    fn enigo(&mut self, marked: bool) -> &mut Enigo {
        if marked && self.marked.is_none() {
            match Enigo::new(&marked_settings()) {
                Ok(enigo) => self.marked = Some(enigo),
                Err(error) => {
                    log::warn!("No Enigo with the mark ({error}); the key goes out unmarked")
                }
            }
        }
        match (&mut self.marked, marked) {
            (Some(enigo), true) => enigo,
            _ => self.plain,
        }
    }
}

/// Enigo's settings for keys that carry [`HANDY_KEYS_PASS_MARK`]. Never a
/// prompt for permission: a key is sent only where DanyWhere may already.
fn marked_settings() -> Settings {
    Settings {
        windows_dw_extra_info: Some(HANDY_KEYS_PASS_MARK as usize),
        event_source_user_data: Some(i64::from(HANDY_KEYS_PASS_MARK)),
        open_prompt_to_get_permissions: false,
        ..Settings::default()
    }
}

impl KeySender for EnigoKeys<'_> {
    fn press(&mut self, key: AppendKey, marked: bool) -> Result<(), String> {
        press(self.enigo(marked), key)
    }

    fn front_window(&mut self) -> Option<String> {
        front_window()
    }
}

/// Presses and releases `key` with its modifier around it.
fn press(enigo: &mut Enigo, key: AppendKey) -> Result<(), String> {
    let (modifier, key) = match key {
        AppendKey::Enter => (None, Key::Return),
        AppendKey::Tab => (None, Key::Tab),
        AppendKey::ShiftEnter => (Some(Key::Shift), Key::Return),
        AppendKey::CtrlEnter => (Some(Key::Control), Key::Return),
        AppendKey::CmdEnter => (Some(Key::Meta), Key::Return),
    };
    if let Some(modifier) = modifier {
        enigo
            .key(modifier, Direction::Press)
            .map_err(|e| format!("Failed to press {modifier:?}: {e}"))?;
    }
    let tapped = enigo
        .key(key, Direction::Press)
        .map_err(|e| format!("Failed to press {key:?}: {e}"))
        .and_then(|()| {
            enigo
                .key(key, Direction::Release)
                .map_err(|e| format!("Failed to release {key:?}: {e}"))
        });
    if let Some(modifier) = modifier {
        enigo
            .key(modifier, Direction::Release)
            .map_err(|e| format!("Failed to release {modifier:?}: {e}"))?;
    }
    tapped
}

#[cfg(target_os = "macos")]
mod platform {
    pub fn front_window() -> Option<String> {
        let (id, _) = crate::window_capture::frontmost_app()?;
        let frame = crate::window_capture::frontmost_window_frame()?;
        Some(format!(
            "{id} {},{} {}x{}",
            frame.x, frame.y, frame.width, frame.height
        ))
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    pub fn front_window() -> Option<String> {
        // SAFETY: no arguments; a null handle when no window is in front.
        let window = unsafe { GetForegroundWindow() };
        (!window.is_invalid()).then(|| format!("{:#x}", window.0 as usize))
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
    use x11rb::rust_connection::RustConnection;

    pub fn front_window() -> Option<String> {
        if crate::utils::is_wayland() {
            // XWayland's active window says nothing of a Wayland window.
            return None;
        }
        let (conn, screen) = RustConnection::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let atom = conn
            .intern_atom(true, b"_NET_ACTIVE_WINDOW")
            .ok()?
            .reply()
            .ok()?
            .atom;
        let reply = conn
            .get_property(false, root, atom, AtomEnum::WINDOW, 0, 1)
            .ok()?
            .reply()
            .ok()?;
        let window = reply.value32()?.next()?;
        (window != 0).then(|| format!("{window:#x}"))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod platform {
    pub fn front_window() -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_is_handy_keys_replay_marker() {
        // "HKTT" in ASCII, as the pinned fork's listeners compare it.
        assert_eq!(HANDY_KEYS_PASS_MARK.to_be_bytes(), *b"HKTT");
        let settings = marked_settings();
        assert_eq!(settings.windows_dw_extra_info, Some(0x484B_5454));
        assert_eq!(settings.event_source_user_data, Some(0x484B_5454));
        assert!(!settings.open_prompt_to_get_permissions);
    }

    #[test]
    fn the_reach_follows_the_stored_keyboard_implementation() {
        use crate::platform_host::testing::FakeHost;
        use danywhere_core::settings::{get_default_settings, KeyboardImplementation};
        for implementation in [
            KeyboardImplementation::HandyKeys,
            KeyboardImplementation::Tauri,
            KeyboardImplementation::None,
        ] {
            let mut settings = get_default_settings();
            settings.keyboard_implementation = implementation;
            let host = FakeHost::with_settings(&settings);
            assert_eq!(
                reach_for(&host),
                Reach::of(implementation, KeyPlatform::current())
                    .with_secure_input(crate::secure_input::is_enabled_now()),
                "{implementation:?}"
            );
        }
    }
}

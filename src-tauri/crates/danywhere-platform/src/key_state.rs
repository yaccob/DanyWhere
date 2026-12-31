//! DanyWhere: whether a key is down now, as the system holds it, for the
//! core's `main_key::KeyState`: a key of one of Tauri's shortcuts is one press
//! until it goes up (`danywhere_core::main_key`).
//!
//! Each key is read by the code Tauri's plugin registers it by
//! (`KeysHere::taken`):
//!
//! - macOS: `CGEventSourceKeyState` of the HID system state, which reads the
//!   keys themselves; no event tap stands between, so a key read as down is
//!   down.
//! - Windows: `GetAsyncKeyState`, which global-hotkey asks for the release,
//!   too.
//! - Linux: the X server's `QueryKeymap`, XWayland's on Wayland, which has the
//!   keys while a window of its own has the keyboard; only then do the
//!   plugin's shortcuts hear any. No answer without an X server.

use std::sync::Arc;

use danywhere_core::main_key::{KeyState, Reported};

/// The keys' state on this system.
pub fn key_state() -> Option<Arc<dyn KeyState>> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        Some(Arc::new(platform::SystemKeys))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        None
    }
}

/// When Tauri's shortcuts report a release on this system: Carbon as soon as
/// one of the combination's keys goes up; on Windows global-hotkey asks for
/// the main key's state itself, and X11's grabs last until that key is up.
pub fn reported() -> Reported {
    if cfg!(target_os = "macos") {
        Reported::WithItsFirstKey
    } else {
        Reported::WithItsMainKey
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use danywhere_core::key_combo::{key_codes::codes_of, Key};

    /// `kCGEventSourceStateHIDSystemState`.
    const SOURCE_HID_SYSTEM: i32 = 1;

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    }

    pub struct SystemKeys;

    impl KeyState for SystemKeys {
        fn down(&self, key: Key) -> Option<bool> {
            let code = codes_of(key)?.macos?;
            // SAFETY: a plain query of a key's state.
            Some(unsafe { CGEventSourceKeyState(SOURCE_HID_SYSTEM, code) })
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
mod platform {
    use super::*;
    use danywhere_core::append_text::KeyPlatform;
    use danywhere_core::key_combo::key_codes::Code;
    use danywhere_core::key_combo::key_labels::Keyboard;
    use danywhere_core::key_combo::keys_here::KeysHere;
    use danywhere_core::key_combo::Key;
    use danywhere_core::settings::KeyboardImplementation;

    pub struct SystemKeys;

    /// The code Tauri's plugin registers `key` by on `keyboard`.
    fn registered_by(key: Key, keyboard: Option<Keyboard>) -> Option<Code> {
        KeysHere::new(
            KeyPlatform::current(),
            KeyboardImplementation::Tauri,
            keyboard,
        )
        .taken(key)
    }

    #[cfg(target_os = "windows")]
    impl KeyState for SystemKeys {
        fn down(&self, key: Key) -> Option<bool> {
            use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
            let Code::Virtual(code) = registered_by(key, None)? else {
                return None;
            };
            // SAFETY: a plain query of a key's state; the high bit says it is
            // down now.
            Some(unsafe { GetAsyncKeyState(i32::from(code)) } < 0)
        }
    }

    #[cfg(target_os = "linux")]
    impl KeyState for SystemKeys {
        fn down(&self, key: Key) -> Option<bool> {
            use x11rb::protocol::xproto::ConnectionExt as _;
            let (conn, _) = x11rb::connect(None).ok()?;
            let keyboard = Keyboard {
                layouts: Vec::new(),
                keymap: Some(crate::keymap::read_from(&conn).ok()?),
            };
            let Code::Place(code) = registered_by(key, Some(keyboard))? else {
                return None;
            };
            let keys = conn.query_keymap().ok()?.reply().ok()?.keys;
            let byte = keys.get(usize::from(code / 8))?;
            Some(byte & (1 << (code % 8)) != 0)
        }
    }
}

#[cfg(test)]
mod tests;

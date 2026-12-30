//! DanyWhere: whether a key is down now, as the system holds it, for the
//! core's `main_key::KeyState`: the release of one of Tauri's shortcuts
//! waits for its main key to go up (`danywhere_core::main_key`).
//!
//! Only macOS reads it: its system shortcuts (Carbon, Tauri's shortcuts
//! without Accessibility and the Secure Input fallback) report a
//! combination released as soon as one of its keys goes up.
//! `CGEventSourceKeyState` of the HID system state reads the keys
//! themselves, by the virtual key code handy-keys reads for each key
//! (`key_combo::key_codes`); no event tap stands between, so a key read as
//! down is down. Elsewhere nothing is read ([`key_state`] is `None`): Tauri's
//! shortcuts on Windows (global-hotkey asks for the main key's state
//! itself) and X11's grabs report the release only with the main key, and
//! handy-keys keeps the rule itself on every system.

use std::sync::Arc;

use danywhere_core::main_key::KeyState;

/// The keys' state where this system's shortcuts need it: macOS only.
pub fn key_state() -> Option<Arc<dyn KeyState>> {
    #[cfg(target_os = "macos")]
    {
        Some(Arc::new(macos::SystemKeys))
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

#[cfg(target_os = "macos")]
mod macos {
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

#[cfg(test)]
mod tests;

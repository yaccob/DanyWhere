//! DanyWhere: whether a key is down now, as the system holds it, for the
//! core's `main_key::KeyState`: the release of one of Tauri's shortcuts
//! waits for its main key to go up (`danywhere_core::main_key`).
//!
//! Only macOS reads it: its system shortcuts (Carbon, Tauri's shortcuts
//! without Accessibility and the Secure Input fallback) report a
//! combination released as soon as one of its keys goes up.
//! `CGEventSourceKeyState` of the HID system state reads the keys
//! themselves, by the virtual key code handy-keys reads for each key
//! ([`MACOS_CODES`]); no event tap stands between, so a key read as down is
//! down. Elsewhere nothing is read ([`key_state`] is `None`): Tauri's
//! shortcuts on Windows (global-hotkey asks for the main key's state
//! itself) and X11's grabs report the release only with the main key, and
//! handy-keys keeps the rule itself on every system.

use std::sync::Arc;

#[cfg(any(test, target_os = "macos"))]
use danywhere_core::key_combo::Key;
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

/// macOS's virtual key code of each key, as handy-keys reads them
/// (`keycode_to_key` in the pinned fork's `src/platform/macos/keycode.rs`,
/// Carbon's `Events.h`).
#[cfg(any(test, target_os = "macos"))]
const MACOS_CODES: &[(Key, u16)] = &[
    (Key::A, 0x00),
    (Key::B, 0x0B),
    (Key::C, 0x08),
    (Key::D, 0x02),
    (Key::E, 0x0E),
    (Key::F, 0x03),
    (Key::G, 0x05),
    (Key::H, 0x04),
    (Key::I, 0x22),
    (Key::J, 0x26),
    (Key::K, 0x28),
    (Key::L, 0x25),
    (Key::M, 0x2E),
    (Key::N, 0x2D),
    (Key::O, 0x1F),
    (Key::P, 0x23),
    (Key::Q, 0x0C),
    (Key::R, 0x0F),
    (Key::S, 0x01),
    (Key::T, 0x11),
    (Key::U, 0x20),
    (Key::V, 0x09),
    (Key::W, 0x0D),
    (Key::X, 0x07),
    (Key::Y, 0x10),
    (Key::Z, 0x06),
    (Key::Num0, 0x1D),
    (Key::Num1, 0x12),
    (Key::Num2, 0x13),
    (Key::Num3, 0x14),
    (Key::Num4, 0x15),
    (Key::Num5, 0x17),
    (Key::Num6, 0x16),
    (Key::Num7, 0x1A),
    (Key::Num8, 0x1C),
    (Key::Num9, 0x19),
    (Key::F1, 0x7A),
    (Key::F2, 0x78),
    (Key::F3, 0x63),
    (Key::F4, 0x76),
    (Key::F5, 0x60),
    (Key::F6, 0x61),
    (Key::F7, 0x62),
    (Key::F8, 0x64),
    (Key::F9, 0x65),
    (Key::F10, 0x6D),
    (Key::F11, 0x67),
    (Key::F12, 0x6F),
    (Key::F13, 0x69),
    (Key::F14, 0x6B),
    (Key::F15, 0x71),
    (Key::F16, 0x6A),
    (Key::F17, 0x40),
    (Key::F18, 0x4F),
    (Key::F19, 0x50),
    (Key::F20, 0x5A),
    (Key::ContextMenu, 0x6E),
    (Key::Space, 0x31),
    (Key::Return, 0x24),
    (Key::Tab, 0x30),
    (Key::Escape, 0x35),
    (Key::Delete, 0x33),
    (Key::ForwardDelete, 0x75),
    (Key::Insert, 0x72),
    (Key::Home, 0x73),
    (Key::End, 0x77),
    (Key::PageUp, 0x74),
    (Key::PageDown, 0x79),
    (Key::LeftArrow, 0x7B),
    (Key::RightArrow, 0x7C),
    (Key::UpArrow, 0x7E),
    (Key::DownArrow, 0x7D),
    (Key::Minus, 0x1B),
    (Key::Equal, 0x18),
    (Key::LeftBracket, 0x21),
    (Key::RightBracket, 0x1E),
    (Key::Backslash, 0x2A),
    (Key::Semicolon, 0x29),
    (Key::Quote, 0x27),
    (Key::Comma, 0x2B),
    (Key::Period, 0x2F),
    (Key::Slash, 0x2C),
    (Key::Grave, 0x32),
    (Key::Section, 0x0A),
    (Key::Keypad0, 0x52),
    (Key::Keypad1, 0x53),
    (Key::Keypad2, 0x54),
    (Key::Keypad3, 0x55),
    (Key::Keypad4, 0x56),
    (Key::Keypad5, 0x57),
    (Key::Keypad6, 0x58),
    (Key::Keypad7, 0x59),
    (Key::Keypad8, 0x5B),
    (Key::Keypad9, 0x5C),
    (Key::KeypadDecimal, 0x41),
    (Key::KeypadMultiply, 0x43),
    (Key::KeypadPlus, 0x45),
    (Key::KeypadClear, 0x47),
    (Key::KeypadDivide, 0x4B),
    (Key::KeypadEnter, 0x4C),
    (Key::KeypadMinus, 0x4E),
    (Key::KeypadEquals, 0x51),
    (Key::JisYen, 0x5D),
    (Key::JisUnderscore, 0x5E),
    (Key::KeypadComma, 0x5F),
    (Key::JisEisu, 0x66),
    (Key::JisKana, 0x68),
    (Key::CapsLock, 0x39),
    (Key::Dictation, 0xB0),
];

#[cfg(target_os = "macos")]
fn code_in(table: &[(Key, u16)], key: Key) -> Option<u16> {
    table
        .iter()
        .find(|(known, _)| *known == key)
        .map(|&(_, code)| code)
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;

    /// `kCGEventSourceStateHIDSystemState`.
    const SOURCE_HID_SYSTEM: i32 = 1;

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    }

    pub struct SystemKeys;

    impl KeyState for SystemKeys {
        fn down(&self, key: Key) -> Option<bool> {
            let code = code_in(MACOS_CODES, key)?;
            // SAFETY: a plain query of a key's state.
            Some(unsafe { CGEventSourceKeyState(SOURCE_HID_SYSTEM, code) })
        }
    }
}

#[cfg(test)]
mod tests;

//! DanyWhere: which of some keys are down now, whoever hears them: a key held
//! on from before a recording is no press of any other key there
//! (`EffectRunner::keys_down` in the core).
//!
//! macOS reads them as [`crate::key_state`] does. Windows says it of every key
//! whose press nobody took from the app in front, and so of one that was down
//! before DanyWhere took it; while a program run as administrator is in front
//! it may name none. X11's server knows the keys by their place, 8 more than
//! the kernel's codes, on every current driver. Wayland tells no program, and
//! what its X server knows is of its own windows alone: `None` there.
//!
//! Not for the release of one of Tauri's shortcuts, which waits for its key
//! only where the system reports it too early (`key_state`).

use danywhere_core::key_combo::{Hotkey, Key};

/// Those of `keys` that are down now; `None` where this system can't say.
pub fn keys_down(keys: &[Key]) -> Option<Vec<Key>> {
    platform::keys_down(keys)
}

/// Whether the main key of `combination` is down now; `false` too where this
/// system can't say, or there is none.
pub fn is_down(combination: &str) -> bool {
    let combination = combination.parse::<Hotkey>().ok();
    let main = combination.and_then(|keys| keys.key);
    let down = main.and_then(|main| keys_down(&[main]));
    down.is_some_and(|down| !down.is_empty())
}

#[cfg(target_os = "macos")]
mod platform {
    use super::Key;

    pub fn keys_down(keys: &[Key]) -> Option<Vec<Key>> {
        let state = crate::key_state::key_state()?;
        let is_down = |key: &Key| state.down(*key) == Some(true);
        Some(keys.iter().copied().filter(is_down).collect())
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::Key;
    use danywhere_core::key_combo::key_codes::{codes_of, WindowsCode};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, MapVirtualKeyW, MAPVK_VSC_TO_VK_EX,
    };

    pub fn keys_down(keys: &[Key]) -> Option<Vec<Key>> {
        Some(keys.iter().copied().filter(|key| is_down(*key)).collect())
    }

    fn is_down(key: Key) -> bool {
        let virtual_key = match codes_of(key).and_then(|codes| codes.windows) {
            Some(WindowsCode::Virtual(code)) => u32::from(code),
            // SAFETY: a plain look at the keyboard layout; 0 for none.
            Some(WindowsCode::Scan(place)) => unsafe {
                MapVirtualKeyW(u32::from(place), MAPVK_VSC_TO_VK_EX)
            },
            None => 0,
        };
        // SAFETY: a plain query of a key's state; the high bit says it is down.
        virtual_key != 0 && unsafe { GetAsyncKeyState(virtual_key as i32) } < 0
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{down_in, Key};
    use x11rb::protocol::xproto::ConnectionExt as _;
    use x11rb::rust_connection::RustConnection;

    pub fn keys_down(keys: &[Key]) -> Option<Vec<Key>> {
        if crate::utils::is_wayland() {
            return None;
        }
        let (server, _) = RustConnection::connect(None).ok()?;
        let keymap = server.query_keymap().ok()?.reply().ok()?.keys;
        Some(down_in(&keymap, keys))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod platform {
    pub fn keys_down(_keys: &[super::Key]) -> Option<Vec<super::Key>> {
        None
    }
}

/// Those of `keys` whose bit is set in X11's `keymap`, one bit per key code.
#[cfg(any(test, target_os = "linux"))]
fn down_in(keymap: &[u8; 32], keys: &[Key]) -> Vec<Key> {
    let is_down = |key: &Key| {
        let codes = danywhere_core::key_combo::key_codes::codes_of(*key);
        let code = codes.and_then(|codes| codes.linux).map(|code| code + 8);
        code.is_some_and(|code| {
            let byte = keymap.get(usize::from(code / 8));
            byte.is_some_and(|byte| byte & (1 << (code % 8)) != 0)
        })
    };
    keys.iter().copied().filter(is_down).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x11_s_keymap_is_read_by_the_place_of_each_key() {
        let mut keymap = [0u8; 32];
        // As `xinput test` names them: a is 38, Return 36, Left 113.
        for code in [38usize, 113] {
            keymap[code / 8] |= 1 << (code % 8);
        }
        let asked = [Key::A, Key::S, Key::Return, Key::LeftArrow];
        assert_eq!(down_in(&keymap, &asked), [Key::A, Key::LeftArrow]);
        // F21 to F24 lie behind most keyboards' codes, none behind the map.
        assert!(down_in(&[0xff; 32], Key::ALL).contains(&Key::F24));
    }

    /// Nobody holds a key on a computer that runs tests; it answers or says
    /// that it can't, and never fails.
    #[test]
    fn the_system_is_asked() {
        if let Some(down) = keys_down(&[Key::F20, Key::Keypad7]) {
            assert!(down.len() <= 2);
        }
    }
}

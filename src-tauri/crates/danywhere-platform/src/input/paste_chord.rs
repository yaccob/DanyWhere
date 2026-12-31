//! The keys of a paste (Ctrl+V, Cmd+V, Ctrl+Shift+V, Shift+Insert): in which
//! order and in which pieces they go out.

use std::time::Duration;

use danywhere_core::append_text::KeyPlatform;
#[cfg(not(windows))]
use enigo::Keyboard;
use enigo::{Direction, Enigo, Key};

/// Where a paste's keys go, one call after the other.
trait KeysOut {
    /// Sends `keys` in their order; on Windows as one block, with nothing the
    /// person types in between.
    fn send(&mut self, keys: &[(Key, Direction)]) -> Result<(), String>;

    /// Lets `time` pass.
    fn pause(&mut self, time: Duration);
}

impl KeysOut for Enigo {
    #[cfg(windows)]
    fn send(&mut self, keys: &[(Key, Direction)]) -> Result<(), String> {
        block::send(keys, self.get_marker_value())
    }

    #[cfg(not(windows))]
    fn send(&mut self, keys: &[(Key, Direction)]) -> Result<(), String> {
        keys.iter()
            .try_for_each(|&(key, direction)| self.key(key, direction))
            .map_err(|e| e.to_string())
    }

    fn pause(&mut self, time: Duration) {
        std::thread::sleep(time);
    }
}

/// Sends `key` with `modifiers` around it.
pub(super) fn send(
    enigo: &mut Enigo,
    modifiers: &[Key],
    key: Key,
    hold: Duration,
) -> Result<(), String> {
    press(enigo, KeyPlatform::current(), modifiers, key, hold)
}

/// [`send`] to `out` on `system`. On Windows all keys go out in one call, so
/// no letter typed meanwhile meets a modifier and arrives as Ctrl+letter;
/// `hold` passes after them, since the callers count the time until the old
/// clipboard comes back from there. Elsewhere, where no such call exists, the
/// modifiers stay down for `hold` after the key, for an application that asks
/// for the keyboard's state while it handles the key (Minecraft on macOS).
fn press(
    out: &mut impl KeysOut,
    system: KeyPlatform,
    modifiers: &[Key],
    key: Key,
    hold: Duration,
) -> Result<(), String> {
    if system == KeyPlatform::Windows {
        let down = modifiers.iter().map(|&key| (key, Direction::Press));
        let up = modifiers.iter().rev().map(|&key| (key, Direction::Release));
        let keys: Vec<_> = down.chain([(key, Direction::Click)]).chain(up).collect();
        out.send(&keys)
            .map_err(|e| format!("Failed to press the keys of the paste: {e}"))?;
        out.pause(hold);
        return Ok(());
    }
    for &modifier in modifiers {
        out.send(&[(modifier, Direction::Press)])
            .map_err(|e| format!("Failed to press a modifier of the paste: {e}"))?;
    }
    out.send(&[(key, Direction::Click)])
        .map_err(|e| format!("Failed to click the key of the paste: {e}"))?;
    out.pause(hold);
    for &modifier in modifiers.iter().rev() {
        out.send(&[(modifier, Direction::Release)])
            .map_err(|e| format!("Failed to release a modifier of the paste: {e}"))?;
    }
    Ok(())
}

/// Several keys in one `SendInput`, which Enigo has only for text.
#[cfg(windows)]
mod block {
    use enigo::{Direction, Key};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, MapVirtualKeyExW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
        KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC_EX, VIRTUAL_KEY,
        VK_INSERT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    /// Sends `keys` marked with `mark`, each event as Enigo makes it: the
    /// virtual key, its scan code on the keyboard of the window in front and,
    /// for Insert, that it isn't the number pad's.
    pub(super) fn send(keys: &[(Key, Direction)], mark: usize) -> Result<(), String> {
        // SAFETY: plain queries; no window in front gives this thread's
        // layout.
        let layout =
            unsafe { GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None)) };
        let mut events = Vec::with_capacity(2 * keys.len());
        for &(key, direction) in keys {
            let key = VIRTUAL_KEY::try_from(key)?;
            // SAFETY: a plain query.
            let scan =
                unsafe { MapVirtualKeyExW(u32::from(key.0), MAPVK_VK_TO_VSC_EX, Some(layout)) };
            let flags = if key == VK_INSERT {
                KEYEVENTF_EXTENDEDKEY
            } else {
                KEYBD_EVENT_FLAGS::default()
            };
            let mut event = |flags| {
                events.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: key,
                            wScan: scan as u16,
                            dwFlags: flags,
                            time: 0,
                            dwExtraInfo: mark,
                        },
                    },
                });
            };
            if direction != Direction::Release {
                event(flags);
            }
            if direction != Direction::Press {
                event(flags | KEYEVENTF_KEYUP);
            }
        }
        // SAFETY: whole events of the size named.
        let sent = unsafe { SendInput(&events, std::mem::size_of::<INPUT>() as i32) };
        if sent as usize == events.len() {
            Ok(())
        } else {
            Err(format!(
                "Windows took {sent} of {} key events: {}",
                events.len(),
                std::io::Error::last_os_error()
            ))
        }
    }
}

#[cfg(all(test, windows))]
mod on_windows;
#[cfg(test)]
mod tests;

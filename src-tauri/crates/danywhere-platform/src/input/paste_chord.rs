//! The keys of a paste (Ctrl+V, Cmd+V, Ctrl+Shift+V, Shift+Insert): in which
//! order and in which pieces they go out.

use std::time::Duration;

use danywhere_core::append_text::KeyPlatform;
use enigo::{Direction, Enigo, Key, Keyboard};

/// Where a paste's keys go, one call after the other.
trait KeysOut {
    /// Sends `keys` in their order.
    fn send(&mut self, keys: &[(Key, Direction)]) -> Result<(), String>;

    /// Lets `time` pass.
    fn pause(&mut self, time: Duration);
}

impl KeysOut for Enigo {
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

/// [`send`] to `out` on `_system`: the modifiers stay down for `hold` after the key.
fn press(
    out: &mut impl KeysOut,
    _system: KeyPlatform,
    modifiers: &[Key],
    key: Key,
    hold: Duration,
) -> Result<(), String> {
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

#[cfg(all(test, windows))]
mod on_windows;
#[cfg(test)]
mod tests;

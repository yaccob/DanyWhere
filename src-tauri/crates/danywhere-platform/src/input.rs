use enigo::{Enigo, Key, Keyboard, Mouse, Settings};
use std::sync::Mutex;

#[cfg(target_os = "macos")]
mod macos {
    use super::Key;
    use crate::mac_layout::{Held, MacLayout, KEYCODE_COUNT};
    use log::{debug, warn};

    // kVK_ANSI_V. This is the behavior Handy used before layout-aware
    // resolution and remains the safest fallback if macOS cannot expose the
    // active layout.
    const ANSI_V_KEYCODE: u16 = 9;

    /// Resolves the physical key that macOS interprets as `character` (a
    /// lowercase letter) while Command is held. Including Command is
    /// important: non-Latin layouts commonly map Cmd shortcuts to their ANSI
    /// equivalents, while standard Dvorak does not.
    ///
    /// TIS APIs must run on the main thread; paste reaches this via
    /// `clipboard::with_enigo`, which hops there.
    fn resolve_command_keycode(character: u8) -> Result<u16, String> {
        let layout = MacLayout::in_use()?;
        (0..KEYCODE_COUNT)
            .find(|&keycode| layout.says(keycode, Held::Command) == Some(char::from(character)))
            .ok_or_else(|| {
                format!(
                    "could not map Cmd+{} in the current macOS keyboard layout",
                    char::from(character).to_ascii_uppercase()
                )
            })
    }

    /// The key for Cmd+`character` in the active layout, else `ansi`.
    fn command_key(character: u8, ansi: u16) -> u16 {
        let shown = char::from(character).to_ascii_uppercase();
        match resolve_command_keycode(character) {
            Ok(keycode) => {
                debug!("Resolved Cmd+{shown} for the active macOS layout to keycode {keycode}");
                keycode
            }
            Err(error) => {
                warn!(
                    "Could not resolve Cmd+{shown} for the active macOS layout ({error}); using ANSI {shown} keycode {ansi}"
                );
                ansi
            }
        }
    }

    pub(super) fn command_v_key() -> Key {
        Key::Other(u32::from(command_key(b'v', ANSI_V_KEYCODE)))
    }
}

/// Wrapper for Enigo to store in Tauri's managed state.
/// Enigo is wrapped in a Mutex since it requires mutable access.
pub struct EnigoState(pub Mutex<Enigo>);

/// Whether input simulation should be set up at all. Not when the user chose
/// to run without Accessibility: creating Enigo would make macOS prompt for
/// that permission again on every launch.
pub fn enigo_wanted(settings: &danywhere_core::settings::AppSettings) -> bool {
    crate::accessibility::state(settings).can_simulate_input()
}

impl EnigoState {
    pub fn new() -> Result<Self, String> {
        let enigo = Enigo::new(&Settings::default())
            .map_err(|e| format!("Failed to initialize Enigo: {}", e))?;
        Ok(Self(Mutex::new(enigo)))
    }
}

/// Get the current mouse cursor position using the managed Enigo instance.
/// Returns None if the state is not available or if getting the location fails.
pub fn get_cursor_position(host: &dyn crate::platform_host::PlatformHost) -> Option<(i32, i32)> {
    let enigo_state = host.enigo()?;
    let enigo = enigo_state.0.lock().ok()?;
    enigo.location().ok()
}

/// Sends a Ctrl+V or Cmd+V paste command using platform-specific virtual key codes.
/// This ensures the paste works regardless of keyboard layout (e.g., Russian, AZERTY, DVORAK).
/// Note: On Wayland, this may not work - callers should check for Wayland and use alternative methods.
///
/// `hold_ms` is how long the modifier stays held after the V click before being
/// released. Most applications read the modifier from the V event's flags and
/// need no hold at all, but applications that poll global keyboard state when
/// handling the key need the modifier to still be down — the hold insures
/// against those. Callers that can detect a failed chord (e.g. the
/// receipt-sequenced paste path) may use a much shorter hold.
pub fn send_paste_ctrl_v(enigo: &mut Enigo, hold_ms: u64) -> Result<(), String> {
    // Platform-specific key definitions
    #[cfg(target_os = "macos")]
    let (modifier_key, v_key_code) = (Key::Meta, macos::command_v_key());
    #[cfg(target_os = "windows")]
    let (modifier_key, v_key_code) = (Key::Control, Key::Other(0x56)); // VK_V
    #[cfg(target_os = "linux")]
    let (modifier_key, v_key_code) = (Key::Control, Key::Unicode('v'));

    // Press modifier + V
    enigo
        .key(modifier_key, enigo::Direction::Press)
        .map_err(|e| format!("Failed to press modifier key: {}", e))?;
    enigo
        .key(v_key_code, enigo::Direction::Click)
        .map_err(|e| format!("Failed to click V key: {}", e))?;

    std::thread::sleep(std::time::Duration::from_millis(hold_ms));

    enigo
        .key(modifier_key, enigo::Direction::Release)
        .map_err(|e| format!("Failed to release modifier key: {}", e))?;

    Ok(())
}

/// Sends a Ctrl+Shift+V paste command.
/// This is commonly used in terminal applications on Linux to paste without formatting.
/// Note: On Wayland, this may not work - callers should check for Wayland and use alternative methods.
pub fn send_paste_ctrl_shift_v(enigo: &mut Enigo, hold_ms: u64) -> Result<(), String> {
    // Platform-specific key definitions
    #[cfg(target_os = "macos")]
    let (modifier_key, v_key_code) = (Key::Meta, macos::command_v_key());
    #[cfg(target_os = "windows")]
    let (modifier_key, v_key_code) = (Key::Control, Key::Other(0x56)); // VK_V
    #[cfg(target_os = "linux")]
    let (modifier_key, v_key_code) = (Key::Control, Key::Unicode('v'));

    // Press Ctrl/Cmd + Shift + V
    enigo
        .key(modifier_key, enigo::Direction::Press)
        .map_err(|e| format!("Failed to press modifier key: {}", e))?;
    enigo
        .key(Key::Shift, enigo::Direction::Press)
        .map_err(|e| format!("Failed to press Shift key: {}", e))?;
    enigo
        .key(v_key_code, enigo::Direction::Click)
        .map_err(|e| format!("Failed to click V key: {}", e))?;

    std::thread::sleep(std::time::Duration::from_millis(hold_ms));

    enigo
        .key(Key::Shift, enigo::Direction::Release)
        .map_err(|e| format!("Failed to release Shift key: {}", e))?;
    enigo
        .key(modifier_key, enigo::Direction::Release)
        .map_err(|e| format!("Failed to release modifier key: {}", e))?;

    Ok(())
}

/// Sends a Shift+Insert paste command (Windows and Linux only).
/// This is more universal for terminal applications and legacy software.
/// Note: On Wayland, this may not work - callers should check for Wayland and use alternative methods.
pub fn send_paste_shift_insert(enigo: &mut Enigo, hold_ms: u64) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let insert_key_code = Key::Other(0x2D); // VK_INSERT
                                            // On Linux `Key::Other` is a keysym, and 0x76 is XK_v: that pressed Shift+V
                                            // and typed "V" instead of pasting. `Key::Insert` maps to XK_Insert.
    #[cfg(target_os = "linux")]
    let insert_key_code = Key::Insert;
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let insert_key_code = Key::Other(0x76); // Shift+Insert isn't offered here

    // Press Shift + Insert
    enigo
        .key(Key::Shift, enigo::Direction::Press)
        .map_err(|e| format!("Failed to press Shift key: {}", e))?;
    enigo
        .key(insert_key_code, enigo::Direction::Click)
        .map_err(|e| format!("Failed to click Insert key: {}", e))?;

    std::thread::sleep(std::time::Duration::from_millis(hold_ms));

    enigo
        .key(Key::Shift, enigo::Direction::Release)
        .map_err(|e| format!("Failed to release Shift key: {}", e))?;

    Ok(())
}

/// Pastes text directly using the enigo text method.
/// This tries to use system input methods if possible, otherwise simulates keystrokes one by one.
pub fn paste_text_direct(enigo: &mut Enigo, text: &str) -> Result<(), String> {
    enigo
        .text(text)
        .map_err(|e| format!("Failed to send text directly: {}", e))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::enigo_wanted;
    use danywhere_core::accessibility_choice::testing::{
        settings_without_accessibility, with_choice, with_system_trusted, STATES,
    };
    use danywhere_core::settings::get_default_settings;

    #[test]
    fn enigo_is_set_up_by_default() {
        assert!(enigo_wanted(&get_default_settings()));
    }

    #[test]
    fn enigo_is_not_set_up_without_accessibility() {
        // Setting it up would make macOS prompt for the permission the user
        // chose to go without, on every launch.
        assert!(!enigo_wanted(&settings_without_accessibility()));
    }

    #[test]
    fn enigo_follows_the_users_choice_whatever_macos_answers() {
        for (skipped, trusted) in STATES {
            let settings = with_choice(get_default_settings(), skipped);
            assert_eq!(
                with_system_trusted(trusted, || enigo_wanted(&settings)),
                !skipped,
                "skipped {skipped}, trusted {trusted}"
            );
        }
    }

    // A4: the shared Enigo comes from the app's host (`platform_host`).
    #[test]
    fn no_cursor_position_without_the_shared_enigo() {
        let fake = crate::platform_host::testing::FakeHost::with_settings(&get_default_settings());
        assert_eq!(super::get_cursor_position(&fake), None);
    }
}

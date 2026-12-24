//! Whether a stored combination can be registered by each of DanyWhere's
//! keyboard implementations: handy-keys (with Accessibility on macOS) and
//! Tauri's global-shortcut plugin.

use super::{accelerator, Hotkey};

/// The rule of Tauri's global-shortcut plugin: at least one main key, no
/// fn key, and a combination its parser takes ([`accelerator::parse`], after
/// [`accelerator::accelerator`] put it into the parser's names).
pub fn check_for_tauri(raw: &str) -> Result<(), String> {
    if raw.trim().is_empty() {
        return Err("Shortcut cannot be empty".into());
    }

    let modifiers = [
        "ctrl", "control", "shift", "alt", "option", "meta", "command", "cmd", "super", "win",
        "windows",
    ];

    // Check for fn key which Tauri doesn't support
    let parts: Vec<String> = raw.split('+').map(|p| p.trim().to_lowercase()).collect();
    for part in &parts {
        if part == "fn" || part == "function" {
            return Err("The 'fn' key is not supported by Tauri global shortcuts".into());
        }
    }

    // Check for at least one non-modifier key
    let has_non_modifier = parts.iter().any(|part| !modifiers.contains(&part.as_str()));

    if !has_non_modifier {
        return Err("Tauri shortcuts must include a main key (letter, number, F-key, etc.) in addition to modifiers".into());
    }

    // The name check above passes side-specific modifiers such as
    // `option_left`, which the handy-keys recorder saves but the accelerator
    // parser rejects. Parse here so a binding carried over from handy-keys is
    // reset to the default instead of failing to register.
    accelerator::parse(&accelerator::accelerator(raw))
        .map_err(|e| format!("Failed to parse shortcut '{}': {}", raw, e))
}

/// The rule of handy-keys, which is more permissive: modifiers alone and the
/// fn key are fine, as long as the combination parses.
pub fn check_for_handy_keys(raw: &str) -> Result<(), String> {
    if raw.trim().is_empty() {
        return Err("Shortcut cannot be empty".into());
    }
    raw.parse::<Hotkey>()
        .map(|_| ())
        .map_err(|e| format!("Invalid shortcut for HandyKeys: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tauri_needs_a_main_key_and_takes_no_fn() {
        assert_eq!(check_for_tauri("ctrl+space"), Ok(()));
        assert_eq!(check_for_tauri("option+shift+return"), Ok(()));
        assert!(check_for_tauri("ctrl+shift")
            .unwrap_err()
            .contains("main key"));
        assert!(check_for_tauri("fn+space").unwrap_err().contains("'fn'"));
        assert!(check_for_tauri("  ").unwrap_err().contains("empty"));
        assert!(check_for_tauri("option_left+k")
            .unwrap_err()
            .starts_with("Failed to parse shortcut 'option_left+k'"));
    }

    #[test]
    fn handy_keys_takes_modifiers_alone_sides_and_fn() {
        assert_eq!(check_for_handy_keys("option_left+shift"), Ok(()));
        assert_eq!(check_for_handy_keys("fn"), Ok(()));
        assert_eq!(check_for_handy_keys("ctrl+return"), Ok(()));
        assert!(check_for_handy_keys("ctrl+nokey")
            .unwrap_err()
            .starts_with("Invalid shortcut for HandyKeys: Unknown key"));
        assert!(check_for_handy_keys("").unwrap_err().contains("empty"));
    }
}

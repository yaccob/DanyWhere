//! Whether a stored combination can be registered by each of DanyWhere's
//! keyboard implementations: handy-keys (with Accessibility on macOS) and
//! Tauri's global-shortcut plugin.

use super::registration::has_keyboard_key;
use super::{accelerator, Hotkey, Key, Modifiers};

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

/// Whether macOS's system shortcuts (Carbon) report `combination` while
/// Secure Input is on: a key that types a character only with Control or
/// Command. Alone, with Shift, with Option (either side) or with both it
/// types into the password field instead, ⌥T a "†", and nothing says so.
/// Apple documents none of it; measured on macOS 27.2.1 (2026-12-24) with
/// letters, digits, punctuation and the keypad's characters. The space bar,
/// Return, Escape, Tab, ⌫, the arrows, F9 and the keypad's Enter came
/// through with Option and without. So Option is no guard here, as it is for
/// typing (`registration::has_typing_guard`). One with fn and a key it can't
/// express at all; modifiers alone and mouse buttons are heard without it. An
/// unreadable combination counts as reported; its registration fails on its
/// own.
pub fn heard_under_secure_input(combination: &str) -> bool {
    let Ok(hotkey) = combination.parse::<Hotkey>() else {
        return true;
    };
    if !has_keyboard_key(combination) {
        return true;
    }
    !hotkey.modifiers.contains(Modifiers::FN)
        && (hotkey
            .modifiers
            .intersects(Modifiers::CTRL | Modifiers::CMD)
            || !hotkey.key.is_some_and(types_a_character))
}

/// Whether macOS reports `key` with fn although nobody holds it
/// (`kCGEventFlagMaskSecondaryFn`): the arrows, the keys around them and the
/// function keys. handy-keys compares fn exactly, so there F5 is heard as
/// `fn+f5` alone, which is what recording a shortcut stores
/// (`key_sides::recorded`).
pub fn carries_fn_on_macos(key: Key) -> bool {
    use Key::*;
    is_function_key(key)
        || matches!(
            key,
            LeftArrow | RightArrow | UpArrow | DownArrow | Home | End | PageUp | PageDown
        )
        || matches!(key, ForwardDelete | Insert)
}

/// Whether `key` counts as any other key in a workflow while a recording
/// shows: one that writes, edits or moves the cursor, or a function key. Not
/// Escape, which cancels, nor a media, lock or mouse key.
pub fn may_be_any_other(key: Key) -> bool {
    use Key::*;
    types_a_character(key)
        || carries_fn_on_macos(key)
        || matches!(
            key,
            Space | Return | Tab | Delete | KeypadEnter | KeypadClear
        )
}

/// Whether a tap of `combination` on macOS may be a person typing: no
/// Control and no Command, and no function key. Space, Return, ⌫ and the
/// arrows count too, and so does Option, with which a key types there (⌥L
/// is "@" on a German keyboard). One that doesn't read counts as typed.
pub fn may_be_typed_on_macos(combination: &str) -> bool {
    let Ok(hotkey) = combination.parse::<Hotkey>() else {
        return true;
    };
    !hotkey.key.is_some_and(is_function_key)
        && !hotkey
            .modifiers
            .intersects(Modifiers::CTRL | Modifiers::CMD)
}

#[rustfmt::skip]
fn is_function_key(key: Key) -> bool {
    use Key::*;
    matches!(
        key,
        F1 | F2 | F3 | F4 | F5 | F6 | F7 | F8 | F9 | F10 | F11 | F12 | F13 | F14 | F15 | F16
            | F17 | F18 | F19 | F20 | F21 | F22 | F23 | F24
    )
}

/// Whether `key` types a character one sees: a letter, a digit, a sign.
#[rustfmt::skip]
fn types_a_character(key: Key) -> bool {
    use Key::*;
    matches!(
        key,
        A | B | C | D | E | F | G | H | I | J | K | L | M | N | O | P | Q | R | S | T | U |
            V | W | X | Y | Z | Num0 | Num1 | Num2 | Num3 | Num4 | Num5 | Num6 | Num7 | Num8 |
            Num9 | Minus | Equal | LeftBracket | RightBracket | Backslash | Semicolon | Quote |
            Comma | Period | Slash | Grave | Section | JisYen | JisUnderscore | Keypad0 |
            Keypad1 | Keypad2 | Keypad3 | Keypad4 | Keypad5 | Keypad6 | Keypad7 | Keypad8 |
            Keypad9 | KeypadDecimal | KeypadMultiply | KeypadPlus | KeypadDivide | KeypadMinus |
            KeypadEquals | KeypadComma
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_may_be_typed_unless_control_command_or_a_function_key_says_otherwise() {
        for typed in [
            "k",
            "shift+k",
            "space",
            "shift+space",
            "return",
            "delete",
            "left",
            "option+l",
            "option_right+space",
            "fn+k",
            "no such key",
        ] {
            assert!(may_be_typed_on_macos(typed), "{typed}");
        }
        for shortcut in [
            "ctrl+k",
            "cmd_right+space",
            "ctrl+option+l",
            "ctrl+shift+space",
            "f8",
            "shift+f8",
            "f20",
        ] {
            assert!(!may_be_typed_on_macos(shortcut), "{shortcut}");
        }
    }

    #[test]
    fn secure_input_keeps_the_keys_that_type_a_character() {
        for silent in [
            "t",
            "shift+t",
            "shift_left+t",
            "1",
            "-",
            "keypad1",
            "section",
            "fn+v",
            "fn+ctrl+space",
            "fn+tab",
            "option+t",
            "option+shift+t",
            "option+1",
            "option+period",
            "option+keypad1",
        ] {
            assert!(silent.parse::<Hotkey>().is_ok(), "{silent}");
            assert!(!heard_under_secure_input(silent), "{silent}");
        }
        for heard in [
            "ctrl+option+j",
            "cmd_right+1",
            "return",
            "shift+return",
            "escape",
            "tab",
            "space",
            "delete",
            "left",
            "f9",
            "keypadenter",
            "ctrl+shift",
            "fn",
            "fn+shift",
            "fn+mousex1",
        ] {
            assert!(heard.parse::<Hotkey>().is_ok(), "{heard}");
            assert!(heard_under_secure_input(heard), "{heard}");
        }
    }

    /// What was measured on macOS 27.2.1 (2026-12-24), key by key and with
    /// every set of modifiers, each on either side.
    #[test]
    fn only_control_or_command_brings_a_character_key_through_secure_input() {
        let characters = ["t", "1", "period", "-", "section", "keypad1", "keypadplus"];
        let others = [
            "space",
            "return",
            "escape",
            "tab",
            "delete",
            "left",
            "f9",
            "keypadenter",
        ];
        let sides = |name: &str| ["", "_left", "_right"].map(|side| format!("{name}{side}+"));
        let either = |name: &str| [vec![String::new()], sides(name).to_vec()].concat();
        let mut wrong = Vec::new();
        for ctrl in either("ctrl") {
            for option in either("option") {
                for shift in either("shift") {
                    for cmd in either("cmd") {
                        let held = format!("{ctrl}{option}{shift}{cmd}");
                        let through = !ctrl.is_empty() || !cmd.is_empty();
                        let keys = characters.map(|key| (key, through)).into_iter();
                        for (key, heard) in keys.chain(others.map(|key| (key, true))) {
                            let keys = format!("{held}{key}");
                            assert!(keys.parse::<Hotkey>().is_ok(), "{keys}");
                            if heard_under_secure_input(&keys) != heard {
                                wrong.push(keys);
                            }
                        }
                        // Modifiers alone: Secure Input doesn't touch them.
                        let alone = held.trim_end_matches('+');
                        if !alone.is_empty() && !heard_under_secure_input(alone) {
                            wrong.push(alone.to_string());
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
    }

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

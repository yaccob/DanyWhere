//! What Tauri's global-shortcut plugin accepts as a combination: the
//! accelerator syntax of global-hotkey 0.8 (`HotKey::from_str`), whose
//! parsing rules and key names are copied here, so that the core can check a
//! combination for the Tauri implementation without the plugin. The app
//! compares the copy with the plugin's parser on every name
//! (`shortcut::tauri_impl`, tests), so an update that changes the names
//! fails there.
//!
//! The copied rules are under global-hotkey's licence (Apache-2.0 OR MIT),
//! here the MIT one:
//!
//! MIT License
//!
//! Copyright (c) 2022-2022 Tauri Programme within The Commons Conservancy
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy
//! of this software and associated documentation files (the "Software"), to deal
//! in the Software without restriction, including without limitation the rights
//! to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
//! copies of the Software, and to permit persons to whom the Software is
//! furnished to do so, subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included in all
//! copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//! IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//! FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//! AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
//! LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//! OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
//! SOFTWARE.

use super::Key;
use crate::append_text::KeyPlatform;

/// Every key name the parser knows, in upper case as it compares them.
pub const KEY_NAMES: &[&str] = &[
    "BACKQUOTE",
    "`",
    "BACKSLASH",
    "\\",
    "BRACKETLEFT",
    "[",
    "BRACKETRIGHT",
    "]",
    "PAUSE",
    "PAUSEBREAK",
    "COMMA",
    ",",
    "DIGIT0",
    "0",
    "DIGIT1",
    "1",
    "DIGIT2",
    "2",
    "DIGIT3",
    "3",
    "DIGIT4",
    "4",
    "DIGIT5",
    "5",
    "DIGIT6",
    "6",
    "DIGIT7",
    "7",
    "DIGIT8",
    "8",
    "DIGIT9",
    "9",
    "EQUAL",
    "=",
    "KEYA",
    "A",
    "KEYB",
    "B",
    "KEYC",
    "C",
    "KEYD",
    "D",
    "KEYE",
    "E",
    "KEYF",
    "F",
    "KEYG",
    "G",
    "KEYH",
    "H",
    "KEYI",
    "I",
    "KEYJ",
    "J",
    "KEYK",
    "K",
    "KEYL",
    "L",
    "KEYM",
    "M",
    "KEYN",
    "N",
    "KEYO",
    "O",
    "KEYP",
    "P",
    "KEYQ",
    "Q",
    "KEYR",
    "R",
    "KEYS",
    "S",
    "KEYT",
    "T",
    "KEYU",
    "U",
    "KEYV",
    "V",
    "KEYW",
    "W",
    "KEYX",
    "X",
    "KEYY",
    "Y",
    "KEYZ",
    "Z",
    "MINUS",
    "-",
    "PERIOD",
    ".",
    "QUOTE",
    "'",
    "SEMICOLON",
    ";",
    "SLASH",
    "/",
    "BACKSPACE",
    "CAPSLOCK",
    "ENTER",
    "SPACE",
    "TAB",
    "DELETE",
    "END",
    "HOME",
    "INSERT",
    "PAGEDOWN",
    "PAGEUP",
    "PRINTSCREEN",
    "SCROLLLOCK",
    "ARROWDOWN",
    "DOWN",
    "ARROWLEFT",
    "LEFT",
    "ARROWRIGHT",
    "RIGHT",
    "ARROWUP",
    "UP",
    "NUMLOCK",
    "NUMPAD0",
    "NUM0",
    "NUMPAD1",
    "NUM1",
    "NUMPAD2",
    "NUM2",
    "NUMPAD3",
    "NUM3",
    "NUMPAD4",
    "NUM4",
    "NUMPAD5",
    "NUM5",
    "NUMPAD6",
    "NUM6",
    "NUMPAD7",
    "NUM7",
    "NUMPAD8",
    "NUM8",
    "NUMPAD9",
    "NUM9",
    "NUMPADADD",
    "NUMADD",
    "NUMPADPLUS",
    "NUMPLUS",
    "NUMPADDECIMAL",
    "NUMDECIMAL",
    "NUMPADDIVIDE",
    "NUMDIVIDE",
    "NUMPADENTER",
    "NUMENTER",
    "NUMPADEQUAL",
    "NUMEQUAL",
    "NUMPADMULTIPLY",
    "NUMMULTIPLY",
    "NUMPADSUBTRACT",
    "NUMSUBTRACT",
    "ESCAPE",
    "ESC",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "AUDIOVOLUMEDOWN",
    "VOLUMEDOWN",
    "AUDIOVOLUMEUP",
    "VOLUMEUP",
    "AUDIOVOLUMEMUTE",
    "VOLUMEMUTE",
    "MEDIAPLAY",
    "MEDIAPAUSE",
    "MEDIAPLAYPAUSE",
    "MEDIASTOP",
    "MEDIATRACKNEXT",
    "MEDIATRACKPREV",
    "MEDIATRACKPREVIOUS",
    "F13",
    "F14",
    "F15",
    "F16",
    "F17",
    "F18",
    "F19",
    "F20",
    "F21",
    "F22",
    "F23",
    "F24",
];

/// The modifier names, in upper case. global-hotkey maps the
/// "CommandOrControl" family to ⌘ on macOS and to Ctrl elsewhere; both are
/// accepted everywhere.
pub const MODIFIER_NAMES: &[&str] = &[
    "OPTION",
    "ALT",
    "CONTROL",
    "CTRL",
    "COMMAND",
    "CMD",
    "SUPER",
    "SHIFT",
    "COMMANDORCONTROL",
    "COMMANDORCTRL",
    "CMDORCTRL",
    "CMDORCONTROL",
];

/// A stored combination in the accelerator parser's names, each key the one
/// handy-keys means. The two name several keys differently, and one name
/// stands for two keys: "delete" is ⌫ for handy-keys and ⌦ for the parser. A
/// name handy-keys doesn't know stays as it is; a key the plugin can't take
/// keeps handy-keys' name, which the parser refuses.
pub fn accelerator(raw: &str) -> String {
    accelerator_on(raw, KeyPlatform::current())
}

/// [`accelerator`] on `platform`.
fn accelerator_on(raw: &str, platform: KeyPlatform) -> String {
    raw.split('+')
        .map(|part| plugin_name(part, platform).unwrap_or_else(|| part.to_string()))
        .collect::<Vec<_>>()
        .join("+")
}

/// The parser's name for `part` of a combination; `None` where `part` stays
/// as it is.
fn plugin_name(part: &str, platform: KeyPlatform) -> Option<String> {
    use KeyPlatform::{Linux, Macos};

    let name = part.trim().to_lowercase();
    if MODIFIER_NAMES.contains(&name.to_uppercase().as_str()) {
        return None;
    }
    match name.as_str() {
        "opt" => return Some("option".to_string()),
        "meta" | "win" | "windows" => return Some("super".to_string()),
        // On Linux "delete" is what older versions' window recorded for the
        // Delete key; reading the settings names it "forwarddelete"
        // (`settings::key_names`), so none comes here from them.
        "delete" if platform == Linux => return None,
        _ => {}
    }
    let key: Key = name.parse().ok()?;
    let plugin = match key {
        Key::Return => "enter",
        Key::Delete => "backspace",
        Key::ForwardDelete => "delete",
        Key::KeypadDecimal => "numpaddecimal",
        Key::KeypadMultiply => "numpadmultiply",
        Key::KeypadPlus => "numpadadd",
        Key::KeypadMinus => "numpadsubtract",
        Key::KeypadDivide => "numpaddivide",
        // The Clear key is where NumLock is, with the same keycode.
        Key::KeypadClear if platform == Macos => "numlock",
        // Only there: on Windows global-hotkey would take the main Enter
        // and the letter E for them, and under X11 it knows neither.
        Key::KeypadEnter if platform == Macos => "numpadenter",
        Key::KeypadEquals if platform == Macos => "numpadequal",
        // global-hotkey doesn't know it under X11.
        Key::PlayPause if platform != Linux => "mediaplaypause",
        Key::Stop => "mediastop",
        Key::PrevTrack => "mediatrackprevious",
        Key::NextTrack => "mediatracknext",
        // The same name in both, "keypad5" (the parser's "numpad5") aside;
        // a key the parser doesn't know keeps a name it refuses.
        _ => {
            let own = key.to_string().to_lowercase();
            return Some(match own.strip_prefix("keypad") {
                Some(digit) if digit.len() == 1 => format!("numpad{digit}"),
                _ => own,
            });
        }
    };
    Some(plugin.to_string())
}

/// Whether the plugin can't register the main key of `raw` on `platform`: it
/// has no name for it, or would take another key for it. A combination
/// without a main key, or with a name neither library knows, is left to
/// [`parse`].
pub fn cannot_take(raw: &str, platform: KeyPlatform) -> bool {
    raw.split('+').map(str::trim).any(|part| {
        if super::Modifiers::parse_single(part).is_some() {
            return false;
        }
        let name = plugin_name(part, platform)
            .unwrap_or_else(|| part.to_string())
            .to_uppercase();
        if KEY_NAMES.contains(&name.as_str()) {
            takes_another_key(&name, platform)
        } else {
            part.parse::<Key>().is_ok()
        }
    })
}

/// Whether global-hotkey 0.8 registers another key than the one its parser
/// reads in `name` (upper case): under X11 F1 for Num Lock, and for the
/// apostrophe whichever key has the keysym leftsinglequotemark; on Windows
/// the letter E for the keypad's =.
fn takes_another_key(name: &str, platform: KeyPlatform) -> bool {
    match platform {
        KeyPlatform::Macos => false,
        KeyPlatform::Windows => matches!(name, "NUMPADEQUAL" | "NUMEQUAL"),
        KeyPlatform::Linux => matches!(name, "NUMLOCK" | "QUOTE" | "'"),
    }
}

/// Whether `hotkey` parses as global-hotkey parses it, with its error text
/// when it doesn't.
pub fn parse(hotkey: &str) -> Result<(), String> {
    let tokens = hotkey.split('+').collect::<Vec<&str>>();
    let mut has_key = false;

    if tokens.len() == 1 {
        return parse_key(tokens[0]);
    }
    for raw in tokens {
        let token = raw.trim();
        if token.is_empty() {
            return Err(format!("Found empty token while parsing hotkey: {hotkey}"));
        }
        if has_key {
            return Err(invalid_format(hotkey));
        }
        if !MODIFIER_NAMES.contains(&token.to_uppercase().as_str()) {
            parse_key(token)?;
            has_key = true;
        }
    }
    if has_key {
        Ok(())
    } else {
        Err(invalid_format(hotkey))
    }
}

fn parse_key(key: &str) -> Result<(), String> {
    if KEY_NAMES.contains(&key.to_uppercase().as_str()) {
        Ok(())
    } else {
        Err(format!(
            "Couldn't recognize \"{key}\" as a valid key for hotkey, if you feel like it should be, please report this to https://github.com/tauri-apps/muda"
        ))
    }
}

fn invalid_format(hotkey: &str) -> String {
    format!(
        "Invalid hotkey format: \"{hotkey}\", an hotkey should have the modifiers first and only one main key, for example: \"Shift + Alt + K\""
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_modifier_and_a_key_parse_in_any_case() {
        assert_eq!(parse("ctrl+KeyX"), Ok(()));
        assert_eq!(parse("super+ctrl+SHIFT+alt+ArrowUp"), Ok(()));
        assert_eq!(parse("Digit5"), Ok(()));
        assert_eq!(parse("option + space"), Ok(()));
    }

    #[test]
    fn modifiers_alone_two_keys_and_empty_tokens_fail() {
        assert!(parse("ctrl+shift")
            .unwrap_err()
            .starts_with("Invalid hotkey format"));
        assert!(parse("ctrl+a+b")
            .unwrap_err()
            .starts_with("Invalid hotkey format"));
        assert!(parse("a+ctrl")
            .unwrap_err()
            .starts_with("Invalid hotkey format"));
        assert!(parse("ctrl++a")
            .unwrap_err()
            .starts_with("Found empty token"));
        assert!(parse("ctrl+return")
            .unwrap_err()
            .starts_with("Couldn't recognize"));
        assert!(parse("ctrl_left+a")
            .unwrap_err()
            .starts_with("Couldn't recognize"));
    }

    /// The key the parser reads in `name`, by its code's name in upper case
    /// ("[" is BRACKETLEFT); `None` where it knows no such key.
    fn code(name: &str) -> Option<String> {
        let name = name.trim().to_uppercase();
        if !KEY_NAMES.contains(&name.as_str()) {
            return None;
        }
        let code = match name.as_str() {
            "`" => "BACKQUOTE",
            "\\" => "BACKSLASH",
            "[" => "BRACKETLEFT",
            "]" => "BRACKETRIGHT",
            "," => "COMMA",
            "=" => "EQUAL",
            "-" => "MINUS",
            "." => "PERIOD",
            "'" => "QUOTE",
            ";" => "SEMICOLON",
            "/" => "SLASH",
            "ESC" => "ESCAPE",
            "UP" | "DOWN" | "LEFT" | "RIGHT" => return Some(format!("ARROW{name}")),
            _ if name.len() == 1 && name.as_bytes()[0].is_ascii_digit() => {
                return Some(format!("DIGIT{name}"))
            }
            _ if name.len() == 1 => return Some(format!("KEY{name}")),
            _ => match name.strip_prefix("NUM") {
                Some(rest) if rest != "LOCK" && !rest.starts_with("PAD") => {
                    return Some(format!("NUMPAD{rest}"))
                }
                _ => &name,
            },
        };
        Some(code.to_string())
    }

    /// The code under which the plugin takes the very key handy-keys means
    /// by `key`, from the key tables of both libraries (on macOS the same
    /// virtual keycode); `None` where the plugin can't take that key.
    fn same_key(key: Key, platform: KeyPlatform) -> Option<String> {
        use Key::*;
        use KeyPlatform::{Linux, Macos};
        let code = match key {
            A | B | C | D | E | F | G | H | I | J | K | L | M | N | O | P | Q | R | S | T | U
            | V | W | X | Y | Z => return Some(format!("KEY{key:?}")),
            Num0 | Num1 | Num2 | Num3 | Num4 | Num5 | Num6 | Num7 | Num8 | Num9 => {
                return Some(format!("{key:?}").replace("Num", "DIGIT"))
            }
            Keypad0 | Keypad1 | Keypad2 | Keypad3 | Keypad4 | Keypad5 | Keypad6 | Keypad7
            | Keypad8 | Keypad9 => return Some(format!("{key:?}").replace("Keypad", "NUMPAD")),
            F1 | F2 | F3 | F4 | F5 | F6 | F7 | F8 | F9 | F10 | F11 | F12 | F13 | F14 | F15
            | F16 | F17 | F18 | F19 | F20 | F21 | F22 | F23 | F24 => {
                return Some(format!("{key:?}"))
            }
            // ⌫, keycode 0x33 on macOS, VK_BACK, X11's BackSpace.
            Delete => "BACKSPACE",
            // ⌦, keycode 0x75 on macOS, VK_DELETE, X11's Delete.
            ForwardDelete => "DELETE",
            Return => "ENTER",
            Space => "SPACE",
            Tab => "TAB",
            Escape => "ESCAPE",
            Insert => "INSERT",
            Pause => "PAUSE",
            Home => "HOME",
            End => "END",
            PageUp => "PAGEUP",
            PageDown => "PAGEDOWN",
            LeftArrow => "ARROWLEFT",
            RightArrow => "ARROWRIGHT",
            UpArrow => "ARROWUP",
            DownArrow => "ARROWDOWN",
            Minus => "MINUS",
            Equal => "EQUAL",
            LeftBracket => "BRACKETLEFT",
            RightBracket => "BRACKETRIGHT",
            Backslash => "BACKSLASH",
            Semicolon => "SEMICOLON",
            Quote => "QUOTE",
            Comma => "COMMA",
            Period => "PERIOD",
            Slash => "SLASH",
            Grave => "BACKQUOTE",
            CapsLock => "CAPSLOCK",
            ScrollLock => "SCROLLLOCK",
            NumLock => "NUMLOCK",
            PrintScreen => "PRINTSCREEN",
            KeypadDecimal => "NUMPADDECIMAL",
            KeypadMultiply => "NUMPADMULTIPLY",
            KeypadPlus => "NUMPADADD",
            KeypadMinus => "NUMPADSUBTRACT",
            KeypadDivide => "NUMPADDIVIDE",
            // One keycode on macOS, 0x47; another key elsewhere.
            KeypadClear if platform == Macos => "NUMLOCK",
            // Windows would take the main Enter and the letter E, X11 knows
            // neither.
            KeypadEnter if platform == Macos => "NUMPADENTER",
            KeypadEquals if platform == Macos => "NUMPADEQUAL",
            // X11: unknown to the plugin.
            PlayPause if platform != Linux => "MEDIAPLAYPAUSE",
            Stop => "MEDIASTOP",
            PrevTrack => "MEDIATRACKPREVIOUS",
            NextTrack => "MEDIATRACKNEXT",
            KeypadClear | KeypadEnter | KeypadEquals | PlayPause => return None,
            KeypadComma | Section | JisYen | JisUnderscore | JisEisu | JisKana | ContextMenu
            | Dictation | MouseLeft | MouseRight | MouseMiddle | MouseX1 | MouseX2 => return None,
        };
        Some(code.to_string())
    }

    /// Every name handy-keys has for a key, from the copy of its parser.
    fn handy_names() -> Vec<String> {
        let source = include_str!("key.rs");
        let parser = &source[source.find("fn from_str").unwrap()..];
        let parser = &parser[..parser.find("Err(Error::UnknownKey").unwrap()];
        let names: Vec<String> = parser
            .lines()
            .filter_map(|line| line.trim().split_once(" => Ok(Key::"))
            .flat_map(|(names, _)| names.split(" | "))
            .map(|name| name.trim_matches('"').replace("\\\\", "\\"))
            // No combination can name a key by a plus or a space.
            .filter(|name| !name.contains('+') && name != " ")
            .collect();
        assert!(names.len() > 170, "too few names: {}", names.len());
        names
    }

    /// Whatever name handy-keys has for a key, the plugin takes that very
    /// key by it, or none at all: ⌃⌥⌫ was registered as ⌃⌥⌦, which did
    /// nothing in a password field and took ⌦ from other programs.
    #[test]
    fn every_key_of_handy_keys_is_the_same_key_for_the_plugin() {
        let mut all_wrong = Vec::new();
        for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
            let mut wrong = Vec::new();
            for name in handy_names() {
                if platform == KeyPlatform::Linux && name == "delete" {
                    continue; // `on_linux_delete_is_the_delete_key`
                }
                let key: Key = name.parse().unwrap_or_else(|_| panic!("{name:?}"));
                let registered = accelerator_on(&format!("ctrl+{name}"), platform);
                let got = code(registered.strip_prefix("ctrl+").unwrap());
                let expected = same_key(key, platform);
                if got != expected {
                    wrong.push(format!("{name}: {got:?}, not {expected:?}"));
                }
            }
            if !wrong.is_empty() {
                all_wrong.push(format!("{platform:?}, {}:", wrong.len()));
                all_wrong.append(&mut wrong);
            }
        }
        assert!(all_wrong.is_empty(), "{}", all_wrong.join("\n"));
    }

    /// On Linux the shortcuts were recorded by the window, which called the
    /// Delete key "delete" and Backspace "backspace".
    #[test]
    fn on_linux_delete_is_the_delete_key() {
        let on = |raw, platform| accelerator_on(raw, platform);
        assert_eq!(on("ctrl+delete", KeyPlatform::Linux), "ctrl+delete");
        assert_eq!(on("ctrl+backspace", KeyPlatform::Linux), "ctrl+backspace");
        assert_eq!(on("ctrl+Delete", KeyPlatform::Macos), "ctrl+backspace");
        assert_eq!(on("ctrl+Delete", KeyPlatform::Windows), "ctrl+backspace");
    }

    /// The modifiers for either side are the same for both; one side alone
    /// the plugin can't take, so it stays as it is and is refused.
    #[test]
    fn modifiers_stay_the_same_and_one_side_is_refused() {
        for name in ["opt", "meta", "win", "windows"] {
            let same = if name == "opt" { "option" } else { "super" };
            assert_eq!(accelerator(&format!("{name}+k")), format!("{same}+k"));
        }
        for name in MODIFIER_NAMES {
            let raw = format!("{}+k", name.to_lowercase());
            assert_eq!(accelerator(&raw), raw);
        }
        for group in ["ctrl", "option", "alt", "shift", "command", "super"] {
            for side in ["left", "right"] {
                let raw = format!("{group}_{side}+k");
                assert_eq!(accelerator(&raw), raw);
                assert!(parse(&raw).is_err(), "{raw}");
            }
        }
    }

    /// Every key handy-keys records is stored by a name of that key alone,
    /// which stays that key for the plugin after a switch of the library;
    /// on Linux Backspace was stored as "delete", which is Delete there.
    #[test]
    fn every_key_handy_keys_records_stays_itself_after_a_switch_of_the_library() {
        let mut wrong = Vec::new();
        for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
            for name in handy_names() {
                let key: Key = name.parse().unwrap_or_else(|_| panic!("{name:?}"));
                let pressed = super::super::Hotkey::new(super::super::Modifiers::CTRL, key);
                let stored = crate::key_sides::recorded_string(pressed.unwrap(), platform);
                let again = stored.parse::<super::super::Hotkey>().unwrap().key;
                let refused =
                    platform == KeyPlatform::Linux && matches!(key, Key::NumLock | Key::Quote);
                let expected = same_key(key, platform).filter(|_| !refused);
                let got = registered(&stored, platform);
                if again != Some(key) || got != expected {
                    wrong.push(format!("{platform:?} {key:?}: {stored}, {got:?}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// The key the plugin registers for `stored` on `platform`, by its
    /// code; `None` where it refuses it.
    fn registered(stored: &str, platform: KeyPlatform) -> Option<String> {
        if cannot_take(stored, platform) {
            return None;
        }
        let raw = accelerator_on(stored, platform);
        parse(&raw).ok()?;
        code(raw.rsplit('+').next()?)
    }

    /// Every key a field records from the window's own key events is
    /// registered as that very key or refused, never as another one: the
    /// second half of the way `src/lib/utils/windowKeys.test.ts` begins.
    /// The core reads each stored name too, else its press would be in no
    /// workflow.
    #[test]
    fn every_key_the_window_records_is_registered_as_itself() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("window_keys_cases.json")).expect("the table");
        let mut wrong = Vec::new();
        let mut checked = 0;
        for case in table["cases"].as_array().expect("its cases") {
            let name = case["name"].as_str().expect("a name");
            let takes = case["takes"].as_str().map(str::to_uppercase);
            for os in case["os"].as_array().expect("its systems") {
                let platform = KeyPlatform::named(os.as_str().expect("a system"));
                let got = registered(&format!("ctrl+alt+{name}"), platform);
                if got != takes {
                    wrong.push(format!("{platform:?} {name}: {got:?}, not {takes:?}"));
                }
                if name.parse::<Key>().is_err() {
                    wrong.push(format!("{name}: the core can't read it"));
                }
                checked += 1;
            }
        }
        assert!(checked > 150, "too few: {checked}");
        assert!(
            wrong.is_empty(),
            "{} of {checked}:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }

    /// What the plugin took by its own names before it still takes, as the
    /// same key: only "delete" and `num0` to `num9` are handy-keys' names of
    /// other keys, and what it takes another key for is refused.
    #[test]
    fn a_name_of_the_plugins_own_stays_its_key_or_is_refused() {
        for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
            for name in KEY_NAMES {
                let digit = name.len() == 4 && name.starts_with("NUM");
                let refused = match platform {
                    KeyPlatform::Macos => false,
                    KeyPlatform::Windows => ["NUMPADEQUAL", "NUMEQUAL"].contains(name),
                    KeyPlatform::Linux => ["NUMLOCK", "QUOTE", "'"].contains(name),
                };
                if digit || (*name == "DELETE" && platform != KeyPlatform::Linux) {
                    continue;
                }
                let expected = if refused { None } else { code(name) };
                assert_eq!(
                    registered(&format!("ctrl+{name}"), platform),
                    expected,
                    "{platform:?} {name}"
                );
            }
        }
    }

    #[test]
    fn a_combination_without_a_main_key_or_with_a_side_is_not_about_its_key() {
        for raw in [
            "ctrl",
            "ctrl+shift",
            "fn+k",
            "ctrl_left+k",
            "ctrl+nokey",
            "",
        ] {
            for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
                assert!(!cannot_take(raw, platform), "{raw:?}");
            }
        }
        assert!(cannot_take("ctrl_left+mouseleft", KeyPlatform::Macos));
    }

    /// A name handy-keys doesn't know, as the window's own recorder writes some.
    #[test]
    fn a_name_only_the_plugin_knows_stays() {
        for raw in [
            "ctrl+numpadenter",
            "ctrl+audiovolumeup",
            "ctrl+KeyX",
            "ctrl+numpad 1",
        ] {
            assert_eq!(accelerator(raw), raw);
        }
    }

    #[test]
    fn return_becomes_enter_and_a_side_stays() {
        assert_eq!(accelerator("ctrl+Return"), "ctrl+enter");
        assert_eq!(accelerator("ctrl+ return "), "ctrl+enter");
        assert_eq!(accelerator("option_left+k"), "option_left+k");
    }
}

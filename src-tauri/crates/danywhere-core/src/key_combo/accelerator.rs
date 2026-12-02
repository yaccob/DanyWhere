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

/// A stored combination in the accelerator parser's key names. handy-keys'
/// recorder writes Return as `return`, which the parser doesn't know (it
/// takes `enter`), so a combination with Return recorded with Accessibility
/// never registered without it.
pub fn accelerator(raw: &str) -> String {
    raw.split('+')
        .map(|part| {
            if part.trim().eq_ignore_ascii_case("return") {
                "enter"
            } else {
                part
            }
        })
        .collect::<Vec<_>>()
        .join("+")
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

    #[test]
    fn return_becomes_enter_and_everything_else_stays() {
        assert_eq!(accelerator("ctrl+Return"), "ctrl+enter");
        assert_eq!(accelerator("ctrl+ return "), "ctrl+enter");
        assert_eq!(accelerator("option_left+k"), "option_left+k");
    }
}

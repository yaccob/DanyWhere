//! The key that ended a recording (`AppendKey::Pressed`), as each tool is
//! told to press it: by its place on the keyboard, so that the application
//! gets the character this keyboard has there. dotool, ydotool and xdotool
//! take the code of the place; wtype makes a keyboard of its own and knows
//! only names, so it presses the keys whose name is the same on every
//! layout and leaves the others to the next way.

use danywhere_core::append_text::PressedKey;
use danywhere_core::key_combo::key_codes::{codes_of, modifier_codes};
use danywhere_core::key_combo::{Key, Modifiers};

use super::{YdotoolKeySyntax, WTYPE_SPARE_KEY};

/// X11's code of a key is the kernel's and this.
const X11_OFFSET: u16 = 8;

/// The kernel's codes of `key`, its modifiers first.
fn codes(key: PressedKey) -> Vec<u16> {
    let combination = key.combination();
    let main = combination.key.and_then(codes_of);
    modifier_codes(combination.modifiers)
        .into_iter()
        .chain(main)
        .filter_map(|codes| codes.linux)
        .collect()
}

/// X11's codes of `key`, its modifiers first.
fn x11_codes(key: PressedKey) -> Vec<u16> {
    codes(key).iter().map(|code| code + X11_OFFSET).collect()
}

/// dotool's command: `k:` before a code of the kernel's (dotool(1)), the
/// modifiers by name.
pub(super) fn dotool_line(key: PressedKey) -> String {
    let combination = key.combination();
    let named = [
        (Modifiers::CTRL_LEFT, "ctrl"),
        (Modifiers::CTRL_RIGHT, "ctrl"),
        (Modifiers::OPT_LEFT, "alt"),
        (Modifiers::OPT_RIGHT, "altgr"),
        (Modifiers::SHIFT_LEFT, "shift"),
        (Modifiers::SHIFT_RIGHT, "shift"),
        (Modifiers::CMD_LEFT, "super"),
        (Modifiers::CMD_RIGHT, "super"),
    ];
    let mut line = "key ".to_string();
    for (modifier, name) in named {
        if combination.modifiers.contains(modifier) {
            line.push_str(name);
            line.push('+');
        }
    }
    let code = codes(key).last().copied().unwrap_or_default();
    line.push_str(&format!("k:{code}\n"));
    line
}

/// ydotool 1.x's arguments; 0.1.x knows names only and is refused.
pub(super) fn ydotool_args(
    key: PressedKey,
    syntax: YdotoolKeySyntax,
) -> Result<Vec<String>, String> {
    if syntax == YdotoolKeySyntax::Symbolic {
        return Err("ydotool 0.1.x presses no key by its place".into());
    }
    let codes = codes(key);
    let mut args = vec!["key".to_string()];
    args.extend(codes.iter().map(|code| format!("{code}:1")));
    args.extend(codes.iter().rev().map(|code| format!("{code}:0")));
    Ok(args)
}

/// xdotool's names: it takes a code of X11's where no key symbol has that
/// name, which is so from 10 on; Escape's 9 is the digit's name.
pub(super) fn xdotool_names(key: PressedKey) -> Vec<String> {
    x11_codes(key)
        .iter()
        .map(|code| match code {
            9 => "Escape".to_string(),
            code => code.to_string(),
        })
        .collect()
}

/// wtype's arguments, for a key whose name every layout shares; else why
/// not.
pub(super) fn wtype_args(key: PressedKey) -> Result<Vec<&'static str>, String> {
    let combination = key.combination();
    let refused = || Err("wtype presses no key by its place".to_string());
    let Some(name) = combination.key.and_then(name_on_every_layout) else {
        return refused();
    };
    let named = [
        (Modifiers::CTRL, "ctrl"),
        (Modifiers::OPT_LEFT, "alt"),
        (Modifiers::SHIFT, "shift"),
        (Modifiers::CMD, "logo"),
    ];
    if combination.modifiers.contains(Modifiers::OPT_RIGHT) {
        return refused();
    }
    let held: Vec<&'static str> = named
        .iter()
        .filter(|(modifier, _)| combination.modifiers.intersects(*modifier))
        .map(|(_, name)| *name)
        .collect();
    let mut args = Vec::new();
    held.iter().for_each(|name| args.extend(["-M", *name]));
    args.extend(["-k", name]);
    held.iter()
        .rev()
        .for_each(|name| args.extend(["-m", *name]));
    args.extend(WTYPE_SPARE_KEY);
    Ok(args)
}

/// XKB's name of a key that is the same on every layout.
fn name_on_every_layout(key: Key) -> Option<&'static str> {
    Some(match key {
        Key::Space => "space",
        Key::Return => "Return",
        Key::Tab => "Tab",
        Key::Escape => "Escape",
        Key::Delete => "BackSpace",
        Key::ForwardDelete => "Delete",
        Key::Insert => "Insert",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "Page_Up",
        Key::PageDown => "Page_Down",
        Key::LeftArrow => "Left",
        Key::RightArrow => "Right",
        Key::UpArrow => "Up",
        Key::DownArrow => "Down",
        Key::KeypadEnter => "KP_Enter",
        Key::ContextMenu => "Menu",
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::append_text::AppendKey;

    fn key(combination: &str) -> PressedKey {
        match AppendKey::pressed(combination) {
            Some(AppendKey::Pressed(key)) => key,
            other => panic!("{combination}: {other:?}"),
        }
    }

    #[test]
    fn a_letter_goes_by_its_place() {
        assert_eq!(dotool_line(key("z")), "key k:44\n");
        assert_eq!(
            ydotool_args(key("z"), YdotoolKeySyntax::RawKeycodes).unwrap(),
            ["key", "44:1", "44:0"]
        );
        assert!(ydotool_args(key("z"), YdotoolKeySyntax::Symbolic).is_err());
        assert_eq!(xdotool_names(key("z")), ["52"]);
        assert!(wtype_args(key("z")).is_err(), "the next way presses it");
    }

    #[test]
    fn an_arrow_goes_through_every_tool() {
        assert_eq!(dotool_line(key("left")), "key k:105\n");
        assert_eq!(xdotool_names(key("left")), ["113"]);
        assert_eq!(
            wtype_args(key("shift+left")).unwrap(),
            [
                "-M",
                "shift",
                "-k",
                "Left",
                "-m",
                "shift",
                "-p",
                "VoidSymbol"
            ]
        );
    }

    #[test]
    fn modifiers_go_down_first_and_up_last_each_on_its_side() {
        assert_eq!(
            dotool_line(key("ctrl+alt_right+q")),
            "key ctrl+altgr+k:16\n"
        );
        assert_eq!(
            ydotool_args(key("ctrl+alt_right+q"), YdotoolKeySyntax::RawKeycodes).unwrap(),
            ["key", "29:1", "100:1", "16:1", "16:0", "100:0", "29:0"]
        );
        assert_eq!(xdotool_names(key("ctrl+alt_right+q")), ["37", "108", "24"]);
        assert!(wtype_args(key("alt_right+left")).is_err());
    }

    #[test]
    fn escape_is_no_digit_to_xdotool() {
        assert_eq!(xdotool_names(key("shift+escape")), ["50", "Escape"]);
    }
}

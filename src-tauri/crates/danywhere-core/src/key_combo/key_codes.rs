//! The codes a system sends a key press by, for the keys DanyWhere presses
//! itself (`own_keys`): the other way round than handy-keys reads them, so a
//! key goes out as the very one that was pressed, whatever the keyboard has
//! printed on it. A test beside what sends them (`danywhere-platform`'s
//! `own_keys_out`) holds the table to handy-keys' own.

use super::{Hotkey, Key, Modifiers};

/// A key on Windows, as handy-keys tells it there: punctuation by its
/// place, every other key by its virtual key, which is the same on every
/// layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowsCode {
    Virtual(u16),
    Scan(u16),
}

/// A key's code on each system; none where it has no such key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyCodes {
    /// The virtual key code, which names a place on the keyboard.
    pub macos: Option<u16>,
    pub windows: Option<WindowsCode>,
    /// The code of `linux/input-event-codes.h`; X11's is 8 more.
    pub linux: Option<u16>,
}

macro_rules! codes {
    ($(($key:ident, $macos:expr, $windows:expr, $linux:expr)),* $(,)?) => {
        /// Every key with a code.
        pub const KEYS_WITH_CODES: &[Key] = &[$(Key::$key),*];

        /// The codes of `key`; none for a mouse button, which is no key
        /// press.
        pub fn codes_of(key: Key) -> Option<KeyCodes> {
            use WindowsCode::{Scan, Virtual};
            match key {
                $(Key::$key => Some(KeyCodes {
                    macos: $macos,
                    windows: $windows,
                    linux: $linux,
                }),)*
                Key::MouseLeft
                | Key::MouseRight
                | Key::MouseMiddle
                | Key::MouseX1
                | Key::MouseX2 => None,
            }
        }
    };
}

codes! {
    (A, Some(0x00), Some(Virtual(0x41)), Some(30)),
    (B, Some(0x0b), Some(Virtual(0x42)), Some(48)),
    (C, Some(0x08), Some(Virtual(0x43)), Some(46)),
    (D, Some(0x02), Some(Virtual(0x44)), Some(32)),
    (E, Some(0x0e), Some(Virtual(0x45)), Some(18)),
    (F, Some(0x03), Some(Virtual(0x46)), Some(33)),
    (G, Some(0x05), Some(Virtual(0x47)), Some(34)),
    (H, Some(0x04), Some(Virtual(0x48)), Some(35)),
    (I, Some(0x22), Some(Virtual(0x49)), Some(23)),
    (J, Some(0x26), Some(Virtual(0x4a)), Some(36)),
    (K, Some(0x28), Some(Virtual(0x4b)), Some(37)),
    (L, Some(0x25), Some(Virtual(0x4c)), Some(38)),
    (M, Some(0x2e), Some(Virtual(0x4d)), Some(50)),
    (N, Some(0x2d), Some(Virtual(0x4e)), Some(49)),
    (O, Some(0x1f), Some(Virtual(0x4f)), Some(24)),
    (P, Some(0x23), Some(Virtual(0x50)), Some(25)),
    (Q, Some(0x0c), Some(Virtual(0x51)), Some(16)),
    (R, Some(0x0f), Some(Virtual(0x52)), Some(19)),
    (S, Some(0x01), Some(Virtual(0x53)), Some(31)),
    (T, Some(0x11), Some(Virtual(0x54)), Some(20)),
    (U, Some(0x20), Some(Virtual(0x55)), Some(22)),
    (V, Some(0x09), Some(Virtual(0x56)), Some(47)),
    (W, Some(0x0d), Some(Virtual(0x57)), Some(17)),
    (X, Some(0x07), Some(Virtual(0x58)), Some(45)),
    (Y, Some(0x10), Some(Virtual(0x59)), Some(21)),
    (Z, Some(0x06), Some(Virtual(0x5a)), Some(44)),
    (Num0, Some(0x1d), Some(Virtual(0x30)), Some(11)),
    (Num1, Some(0x12), Some(Virtual(0x31)), Some(2)),
    (Num2, Some(0x13), Some(Virtual(0x32)), Some(3)),
    (Num3, Some(0x14), Some(Virtual(0x33)), Some(4)),
    (Num4, Some(0x15), Some(Virtual(0x34)), Some(5)),
    (Num5, Some(0x17), Some(Virtual(0x35)), Some(6)),
    (Num6, Some(0x16), Some(Virtual(0x36)), Some(7)),
    (Num7, Some(0x1a), Some(Virtual(0x37)), Some(8)),
    (Num8, Some(0x1c), Some(Virtual(0x38)), Some(9)),
    (Num9, Some(0x19), Some(Virtual(0x39)), Some(10)),
    (PlayPause, None, Some(Virtual(0xb3)), None),
    (Stop, None, Some(Virtual(0xb2)), None),
    (PrevTrack, None, Some(Virtual(0xb1)), None),
    (NextTrack, None, Some(Virtual(0xb0)), None),
    (F1, Some(0x7a), Some(Virtual(0x70)), Some(59)),
    (F2, Some(0x78), Some(Virtual(0x71)), Some(60)),
    (F3, Some(0x63), Some(Virtual(0x72)), Some(61)),
    (F4, Some(0x76), Some(Virtual(0x73)), Some(62)),
    (F5, Some(0x60), Some(Virtual(0x74)), Some(63)),
    (F6, Some(0x61), Some(Virtual(0x75)), Some(64)),
    (F7, Some(0x62), Some(Virtual(0x76)), Some(65)),
    (F8, Some(0x64), Some(Virtual(0x77)), Some(66)),
    (F9, Some(0x65), Some(Virtual(0x78)), Some(67)),
    (F10, Some(0x6d), Some(Virtual(0x79)), Some(68)),
    (F11, Some(0x67), Some(Virtual(0x7a)), Some(87)),
    (F12, Some(0x6f), Some(Virtual(0x7b)), Some(88)),
    (F13, Some(0x69), Some(Virtual(0x7c)), Some(183)),
    (F14, Some(0x6b), Some(Virtual(0x7d)), Some(184)),
    (F15, Some(0x71), Some(Virtual(0x7e)), Some(185)),
    (F16, Some(0x6a), Some(Virtual(0x7f)), Some(186)),
    (F17, Some(0x40), Some(Virtual(0x80)), Some(187)),
    (F18, Some(0x4f), Some(Virtual(0x81)), Some(188)),
    (F19, Some(0x50), Some(Virtual(0x82)), Some(189)),
    (F20, Some(0x5a), Some(Virtual(0x83)), Some(190)),
    (F21, None, Some(Virtual(0x84)), Some(191)),
    (F22, None, Some(Virtual(0x85)), Some(192)),
    (F23, None, Some(Virtual(0x86)), Some(193)),
    (F24, None, Some(Virtual(0x87)), Some(194)),
    (Space, Some(0x31), Some(Virtual(0x20)), Some(57)),
    (Return, Some(0x24), Some(Virtual(0x0d)), Some(28)),
    (Tab, Some(0x30), Some(Virtual(0x09)), Some(15)),
    (Escape, Some(0x35), Some(Virtual(0x1b)), Some(1)),
    (Delete, Some(0x33), Some(Virtual(0x08)), Some(14)),
    (ForwardDelete, Some(0x75), Some(Virtual(0x2e)), Some(111)),
    (Insert, Some(0x72), Some(Virtual(0x2d)), Some(110)),
    (Pause, None, Some(Virtual(0x13)), Some(119)),
    (Home, Some(0x73), Some(Virtual(0x24)), Some(102)),
    (End, Some(0x77), Some(Virtual(0x23)), Some(107)),
    (PageUp, Some(0x74), Some(Virtual(0x21)), Some(104)),
    (PageDown, Some(0x79), Some(Virtual(0x22)), Some(109)),
    (LeftArrow, Some(0x7b), Some(Virtual(0x25)), Some(105)),
    (RightArrow, Some(0x7c), Some(Virtual(0x27)), Some(106)),
    (UpArrow, Some(0x7e), Some(Virtual(0x26)), Some(103)),
    (DownArrow, Some(0x7d), Some(Virtual(0x28)), Some(108)),
    (Minus, Some(0x1b), Some(Scan(0x0c)), Some(12)),
    (Equal, Some(0x18), Some(Scan(0x0d)), Some(13)),
    (LeftBracket, Some(0x21), Some(Scan(0x1a)), Some(26)),
    (RightBracket, Some(0x1e), Some(Scan(0x1b)), Some(27)),
    (Backslash, Some(0x2a), Some(Scan(0x2b)), Some(43)),
    (Semicolon, Some(0x29), Some(Scan(0x27)), Some(39)),
    (Quote, Some(0x27), Some(Scan(0x28)), Some(40)),
    (Comma, Some(0x2b), Some(Scan(0x33)), Some(51)),
    (Period, Some(0x2f), Some(Scan(0x34)), Some(52)),
    (Slash, Some(0x2c), Some(Scan(0x35)), Some(53)),
    (Grave, Some(0x32), Some(Scan(0x29)), Some(41)),
    (Section, Some(0x0a), Some(Scan(0x56)), Some(86)),
    (JisYen, Some(0x5d), None, Some(124)),
    (JisUnderscore, Some(0x5e), None, Some(89)),
    (JisEisu, Some(0x66), None, None),
    (JisKana, Some(0x68), None, None),
    (Keypad0, Some(0x52), Some(Virtual(0x60)), Some(82)),
    (Keypad1, Some(0x53), Some(Virtual(0x61)), Some(79)),
    (Keypad2, Some(0x54), Some(Virtual(0x62)), Some(80)),
    (Keypad3, Some(0x55), Some(Virtual(0x63)), Some(81)),
    (Keypad4, Some(0x56), Some(Virtual(0x64)), Some(75)),
    (Keypad5, Some(0x57), Some(Virtual(0x65)), Some(76)),
    (Keypad6, Some(0x58), Some(Virtual(0x66)), Some(77)),
    (Keypad7, Some(0x59), Some(Virtual(0x67)), Some(71)),
    (Keypad8, Some(0x5b), Some(Virtual(0x68)), Some(72)),
    (Keypad9, Some(0x5c), Some(Virtual(0x69)), Some(73)),
    (KeypadDecimal, Some(0x41), Some(Virtual(0x6e)), Some(83)),
    (KeypadMultiply, Some(0x43), Some(Virtual(0x6a)), Some(55)),
    (KeypadPlus, Some(0x45), Some(Virtual(0x6b)), Some(78)),
    (KeypadClear, Some(0x47), Some(Virtual(0x0c)), None),
    (KeypadDivide, Some(0x4b), Some(Virtual(0x6f)), Some(98)),
    (KeypadEnter, Some(0x4c), Some(Virtual(0x0d)), Some(96)),
    (KeypadMinus, Some(0x4e), Some(Virtual(0x6d)), Some(74)),
    (KeypadEquals, Some(0x51), None, Some(117)),
    (KeypadComma, Some(0x5f), None, Some(121)),
    (CapsLock, Some(0x39), Some(Virtual(0x14)), Some(58)),
    (ScrollLock, None, Some(Virtual(0x91)), Some(70)),
    (NumLock, None, Some(Virtual(0x90)), Some(69)),
    (PrintScreen, None, Some(Virtual(0x2c)), Some(99)),
    (ContextMenu, Some(0x6e), Some(Virtual(0x5d)), Some(127)),
    (Dictation, Some(0xb0), None, None),
}

/// The modifiers DanyWhere presses around a key, in this order, each with
/// its codes: one named without its side is the left one.
const MODIFIERS: [(Modifiers, u16, u16, u16); 8] = [
    (Modifiers::CTRL_LEFT, 0x3b, 0xa2, 29),
    (Modifiers::CTRL_RIGHT, 0x3e, 0xa3, 97),
    (Modifiers::OPT_LEFT, 0x3a, 0xa4, 56),
    (Modifiers::OPT_RIGHT, 0x3d, 0xa5, 100),
    (Modifiers::SHIFT_LEFT, 0x38, 0xa0, 42),
    (Modifiers::SHIFT_RIGHT, 0x3c, 0xa1, 54),
    (Modifiers::CMD_LEFT, 0x37, 0x5b, 125),
    (Modifiers::CMD_RIGHT, 0x36, 0x5c, 126),
];

/// The codes of `modifiers`, each kind once, in the order they are pressed.
/// macOS's Fn has none: it is no modifier a program presses.
pub fn modifier_codes(modifiers: Modifiers) -> Vec<KeyCodes> {
    let pressed = one_side(modifiers);
    MODIFIERS
        .iter()
        .filter(|(modifier, ..)| pressed.contains(*modifier))
        .map(|(_, macos, windows, linux)| KeyCodes {
            macos: Some(*macos),
            windows: Some(WindowsCode::Virtual(*windows)),
            linux: Some(*linux),
        })
        .collect()
}

/// `modifiers` as a hand presses them: of either side the left one.
pub fn one_side(modifiers: Modifiers) -> Modifiers {
    [
        (Modifiers::CTRL, Modifiers::CTRL_RIGHT),
        (Modifiers::OPT, Modifiers::OPT_RIGHT),
        (Modifiers::SHIFT, Modifiers::SHIFT_RIGHT),
        (Modifiers::CMD, Modifiers::CMD_RIGHT),
    ]
    .iter()
    .fold(modifiers, |all, (either, right)| {
        if all.contains(*either) {
            all.difference(*right)
        } else {
            all
        }
    })
}

/// Whether `combination` is one DanyWhere can press: a key of the keyboard,
/// with modifiers or without. Modifiers alone, a mouse button and a key held
/// with macOS's Fn are none; one macOS always reports with it
/// ([`comes_with_fn`]) is. The page "Workflow" offers by the same rule
/// (`canBePressed` in `src/lib/keyPress.ts`), and both are held to
/// `sent_keys_cases.json`.
pub fn can_be_pressed(combination: &Hotkey) -> bool {
    combination.key.is_some_and(|key| {
        codes_of(key).is_some()
            && (comes_with_fn(key) || !combination.modifiers.contains(Modifiers::FN))
    })
}

/// Whether macOS reports each press of `key` with Fn, whether or not a finger
/// is on that: the arrows, the keys around them and the function keys. Enigo
/// sends them with it, too.
fn comes_with_fn(key: Key) -> bool {
    use Key::*;
    matches!(
        key,
        LeftArrow
            | RightArrow
            | UpArrow
            | DownArrow
            | Home
            | End
            | PageUp
            | PageDown
            | ForwardDelete
            | Insert
            | Dictation
            | F1
            | F2
            | F3
            | F4
            | F5
            | F6
            | F7
            | F8
            | F9
            | F10
            | F11
            | F12
            | F13
            | F14
            | F15
            | F16
            | F17
            | F18
            | F19
            | F20
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_modifier_of_either_side_is_the_left_one_and_a_named_side_stays() {
        assert_eq!(one_side(Modifiers::SHIFT), Modifiers::SHIFT_LEFT);
        assert_eq!(one_side(Modifiers::OPT_RIGHT), Modifiers::OPT_RIGHT);
        let codes = modifier_codes(Modifiers::CTRL | Modifiers::OPT_RIGHT);
        let linux: Vec<_> = codes.iter().filter_map(|codes| codes.linux).collect();
        assert_eq!(linux, [29, 100]);
    }

    #[test]
    fn no_two_keys_have_one_code() {
        for (index, a) in KEYS_WITH_CODES.iter().enumerate() {
            for b in &KEYS_WITH_CODES[index + 1..] {
                let (x, y) = (codes_of(*a).unwrap(), codes_of(*b).unwrap());
                assert!(x.macos.is_none() || x.macos != y.macos, "{a:?} {b:?}");
                assert!(x.linux.is_none() || x.linux != y.linux, "{a:?} {b:?}");
                // Windows tells the keypad's Enter by a flag only, and both
                // go out as Enter.
                let enters = [*a, *b] == [Key::Return, Key::KeypadEnter];
                assert!(
                    x.windows.is_none() || x.windows != y.windows || enters,
                    "{a:?} {b:?}"
                );
            }
        }
    }

    /// Every key there is, and combinations as each system stores them, by
    /// the table the window's `canBePressed` is held to as well: a key new
    /// here is missing there until both sides know it.
    #[test]
    fn what_can_be_pressed_is_what_the_table_says_which_the_window_reads_too() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("sent_keys_cases.json")).expect("the table");
        let pressed = |keys: &str| {
            keys.parse::<Hotkey>()
                .is_ok_and(|keys| can_be_pressed(&keys))
        };
        let mut left = KEYS_WITH_CODES.to_vec();
        let mut wrong = Vec::new();
        for case in table["keys"].as_array().expect("the keys") {
            let name = case["key"].as_str().unwrap();
            let key: Key = name.parse().unwrap();
            let codes = codes_of(key);
            if codes.is_some() {
                let at = left.iter().position(|one| *one == key);
                left.remove(at.unwrap_or_else(|| panic!("{name} stands there twice")));
            }
            let alone = pressed(name);
            let with_fn = pressed(&format!("fn+{name}"));
            let without: Vec<&str> = codes.map_or_else(Vec::new, |codes| {
                [
                    ("macos", codes.macos.is_none()),
                    ("windows", codes.windows.is_none()),
                    ("linux", codes.linux.is_none()),
                ]
                .into_iter()
                .filter_map(|(system, none)| none.then_some(system))
                .collect()
            });
            let not_on: Vec<&str> = case["not_on"].as_array().map_or_else(Vec::new, |all| {
                all.iter().filter_map(|one| one.as_str()).collect()
            });
            if case["alone"] != alone || case["with_fn"] != with_fn || not_on != without {
                wrong.push(format!(
                    "{name}: {alone}, with Fn {with_fn}, not on {without:?}"
                ));
            }
        }
        assert_eq!(left, [], "missing in the table");
        for case in table["combinations"].as_array().expect("the combinations") {
            let keys = case["keys"].as_str().unwrap();
            if case["sent"] != pressed(keys) {
                wrong.push(format!("{keys:?}: {}", pressed(keys)));
            }
        }
        assert_eq!(wrong, Vec::<String>::new());
    }
}

use super::*;
use crate::key_combo::key_codes::KEYS_WITH_CODES;
use crate::key_combo::key_labels::{tests as label_tests, KeySign};
use crate::key_combo::pressed_keys::{places, Keymap};
use serde_json::Value;

const SYSTEM: KeyboardImplementation = KeyboardImplementation::Tauri;
const OURS: KeyboardImplementation = KeyboardImplementation::HandyKeys;
const FIRST_CODE: u8 = 8;
const PER_CODE: usize = 8;

/// The X server's lists the names of the pressed keys are tested on.
fn lists() -> Vec<(String, Keymap)> {
    let table: Value =
        serde_json::from_str(include_str!("../pressed_keys_cases.json")).expect("the table");
    let layouts = table["layouts"].as_array().expect("its layouts");
    let list = |layout: &Value| {
        let mut symbols = vec![0; PER_CODE * 248];
        for (code, row) in layout["symbols"].as_object().expect("the symbols") {
            let code: usize = code.parse().expect("a key code");
            for (column, symbol) in row.as_array().expect("a row").iter().enumerate() {
                symbols[(code - usize::from(FIRST_CODE)) * PER_CODE + column] =
                    symbol.as_u64().expect("a symbol") as u32;
            }
        }
        Keymap {
            first_code: FIRST_CODE,
            per_code: PER_CODE,
            symbols,
        }
    };
    let named = |layout: &Value| {
        (
            layout["name"].as_str().expect("a name").into(),
            list(layout),
        )
    };
    layouts.iter().map(named).collect()
}

/// The keyboard under X11 with the list `name`, its layout `group` in use.
pub(crate) fn under_x11(name: &str, group: usize) -> Keyboard {
    let (_, keymap) = lists()
        .into_iter()
        .find(|(one, _)| one == name)
        .expect("the layout");
    let sign = |place: &str| {
        let symbols = keymap.of(x_key_code(place)?)?;
        let says = |column: usize| char::from_u32(symbols[2 * group + column]);
        Some(KeySign {
            plain: says(0)?,
            shifted: says(1),
            virtual_key: 0,
        })
    };
    let signs = places().filter_map(|(place, _)| Some((place, sign(place)?)));
    Keyboard {
        layouts: vec![Layout(signs.collect())],
        keymap: Some(keymap),
    }
}

/// The keyboard on Windows with the layout `name` of the labels' table.
fn on_windows(name: &str) -> Keyboard {
    Keyboard {
        layouts: vec![label_tests::layout(&label_tests::table(), name)],
        keymap: None,
    }
}

fn linux(keyboard: Keyboard) -> KeysHere {
    KeysHere::new(KeyPlatform::Linux, SYSTEM, Some(keyboard))
}

fn windows(keyboard: Keyboard) -> KeysHere {
    KeysHere::new(KeyPlatform::Windows, SYSTEM, Some(keyboard))
}

/// What the application in front gets of the key pressed for `name`.
fn writes(here: &KeysHere, name: &str) -> Option<char> {
    let layout = here.layout().expect("a keyboard");
    let mut keys = layout.0.iter();
    let (_, says) = match (here.pressed(key(name))?, here.platform) {
        (Code::Virtual(pressed), _) => keys.find(|(_, says)| says.virtual_key == pressed)?,
        (Code::Place(code), platform) => {
            let code = code
                + if platform == KeyPlatform::Windows {
                    8
                } else {
                    0
                };
            keys.find(|(place, _)| x_key_code(place).map(u16::from) == Some(code))?
        }
    };
    Some(says.plain)
}

fn key(name: &str) -> Key {
    name.parse().expect("a key")
}

/// The key code global-hotkey 0.8 registers `name` at under X11: the first
/// key with the sign, a letter as the capital, in any column.
pub(crate) fn grabbed(keymap: &Keymap, name: &str) -> Option<u16> {
    let sign = u32::from(name.to_uppercase().chars().next()?);
    let mut keys = keymap.symbols.chunks(keymap.per_code);
    let index = keys.position(|symbols| symbols.contains(&sign))?;
    Some(u16::from(keymap.first_code) + index as u16)
}

/// The names of the keys the system's shortcuts take by what they say.
const NAMES: &str = r"abcdefghijklmnopqrstuvwxyz0123456789`-=[]\;,./";

fn names() -> impl Iterator<Item = String> {
    NAMES.chars().map(String::from)
}

#[test]
fn on_a_german_keyboard_the_systems_shortcuts_names_write_their_signs() {
    let x11 = linux(under_x11("German", 0));
    let windows = windows(on_windows("German (PC)"));
    let all = [
        (&x11, "z", 'z'),
        (&x11, "y", 'y'),
        (&x11, "-", '-'),
        (&windows, "-", '-'),
        (&windows, "z", 'z'),
        (&windows, "y", 'y'),
    ];
    let wrong: Vec<_> = all
        .iter()
        .filter(|(here, name, sign)| writes(here, name) != Some(*sign))
        .map(|(here, name, _)| (here.platform, *name, writes(here, name)))
        .collect();
    assert_eq!(wrong, []);
    assert_eq!(x11.pressed(Key::Z), Some(Code::Place(29)));
    assert_eq!(windows.pressed(Key::Minus), Some(Code::Virtual(0xBD)));
}

/// Under X11 the very key the shortcut would be on goes out, whatever the
/// keyboard, and on Windows the sign's virtual key.
#[test]
fn the_key_that_goes_out_is_the_one_the_library_registers() {
    let mut elsewhere = 0;
    for (name, keymap) in lists() {
        let here = linux(under_x11(&name, 0));
        for sign in names() {
            let Some(code) = grabbed(&keymap, &sign) else {
                continue;
            };
            let pressed = here.pressed(key(&sign));
            assert_eq!(pressed, Some(Code::Place(code)), "{sign} on {name}");
            let by_place = KeysHere::by_place(KeyPlatform::Linux).pressed(key(&sign));
            elsewhere += usize::from(pressed != by_place);
        }
    }
    assert!(elsewhere > 15, "too few: {elsewhere}");
    let here = windows(on_windows("German (PC)"));
    for sign in names() {
        let taken = virtual_key(sign.chars().next().expect("a sign"));
        assert_eq!(here.pressed(key(&sign)), taken.map(Code::Virtual), "{sign}");
    }
}

/// Whether two names are the same key is what the keys pressed and
/// registered say, not the names: under X11 "[" and "8" are one key of a
/// German keyboard, and the key of "z" is not the one "y" is on.
#[test]
fn a_shortcut_hears_a_key_that_lands_on_its_own() {
    let mut other_names = 0;
    for (name, keymap) in lists() {
        let here = linux(under_x11(&name, 0));
        for bound in names() {
            let Some(registered) = grabbed(&keymap, &bound) else {
                continue;
            };
            for sent in names() {
                let lands = here.pressed(key(&sent)) == Some(Code::Place(registered));
                let told = here.same_key(key(&bound), key(&sent));
                assert_eq!(told, lands, "{sent} sent, {bound} registered on {name}");
                other_names += usize::from(lands && bound != sent);
            }
        }
    }
    assert!(other_names > 10, "too few: {other_names}");
}

/// The key beside the left Shift has no name the system's shortcuts take and
/// goes out by its place, where a shortcut on what lies there hears it.
#[test]
fn on_windows_a_key_sent_by_its_place_meets_the_shortcut_on_its_virtual_key() {
    let mut keyboard = on_windows("German (PC)");
    let german = windows(keyboard.clone());
    assert_eq!(german.pressed(Key::Section), Some(Code::Place(0x56)));
    assert!(!german.same_key(Key::Backslash, Key::Section));
    // As on the British keyboard.
    let sign = keyboard.layouts[0].0.get_mut("IntlBackslash");
    sign.expect("the key").virtual_key = 0xDC;
    let british = windows(keyboard);
    assert!(british.same_key(Key::Backslash, Key::Section));
    assert!(!british.same_key(Key::Minus, Key::Section));
    assert!(!british.same_key(Key::F5, Key::Section));
    let unread = KeysHere::new(KeyPlatform::Windows, SYSTEM, None);
    assert!(unread.same_key(Key::Backslash, Key::Section));
    assert!(!unread.same_key(Key::F5, Key::Section));
}

/// The library has no key for these: the one that says the sign goes out.
#[test]
fn a_sign_no_shortcut_can_be_on_is_written_by_the_key_that_says_it() {
    let french = windows(on_windows("French (PC)"));
    assert_eq!(writes(&french, "-"), Some('-'));
    assert!(french.same_key(Key::Num6, Key::Minus), "the key of the 6");
    let french = linux(under_x11("French", 0));
    assert_eq!(writes(&french, "'"), Some('\''));
    assert!(french.same_key(Key::Num4, Key::Quote), "the key of the 4");
}

/// Nothing tells where a shortcut's sign lies: the key goes by its place, and
/// every shortcut on a writing key steps aside for it.
#[test]
fn where_x11s_keyboard_cannot_be_read_a_key_goes_by_its_place_and_meets_any() {
    let here = KeysHere::new(KeyPlatform::Linux, SYSTEM, None);
    assert_eq!(here.pressed(Key::Z), Some(Code::Place(52)));
    for bound in names() {
        assert!(here.same_key(key(&bound), Key::Z), "{bound}");
    }
    for (bound, sent) in [
        (Key::F5, Key::Z),
        (Key::Z, Key::Return),
        (Key::Space, Key::Z),
        (Key::Keypad1, Key::Num1),
    ] {
        assert!(!here.same_key(bound, sent), "{bound:?} {sent:?}");
    }
    assert!(here.same_key(Key::Return, Key::Return));
    // Windows finds a sign's key without us.
    let here = KeysHere::new(KeyPlatform::Windows, SYSTEM, None);
    assert_eq!(here.pressed(Key::Minus), Some(Code::Virtual(0xBD)));
    assert!(!here.same_key(Key::Slash, Key::Minus));
}

/// With our library and on macOS a key goes by its place and a shortcut hears
/// its own name alone, whatever the keyboard; and so do the keys that say
/// nothing, with every library.
#[test]
fn by_place_nothing_asks_the_keyboard() {
    let mut keyboard = on_windows("German (PC)");
    keyboard.keymap = under_x11("German", 0).keymap;
    for (platform, implementation) in [
        (KeyPlatform::Macos, OURS),
        (KeyPlatform::Windows, OURS),
        (KeyPlatform::Linux, OURS),
        (KeyPlatform::Macos, SYSTEM),
        (KeyPlatform::Windows, SYSTEM),
        (KeyPlatform::Linux, SYSTEM),
    ] {
        let here = KeysHere::new(platform, implementation, Some(keyboard.clone()));
        for sent in KEYS_WITH_CODES {
            if here.sign(*sent).is_some() {
                continue;
            }
            let by_place = codes_of(*sent).and_then(|codes| codes.on(platform));
            assert_eq!(here.pressed(*sent), by_place, "{sent:?} on {platform:?}");
            for bound in KEYS_WITH_CODES {
                // Windows sends the keypad's Enter as Enter.
                let enters = [*bound, *sent] == [Key::Return, Key::KeypadEnter]
                    || [*bound, *sent] == [Key::KeypadEnter, Key::Return];
                if !(enters && platform == KeyPlatform::Windows && implementation == SYSTEM) {
                    let told = here.same_key(*bound, *sent);
                    assert_eq!(told, bound == sent, "{bound:?} {sent:?} on {platform:?}");
                }
            }
        }
    }
}

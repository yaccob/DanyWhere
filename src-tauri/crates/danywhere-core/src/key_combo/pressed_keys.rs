//! The names under which the system's shortcuts (Tauri's plugin) take the
//! very key a person presses while a field records it, on Linux.
//!
//! The window knows a key by its place (`KeyboardEvent.code`, "KeyY"), but
//! global-hotkey 0.8 registers what a key says: under X11 it looks for the
//! first key code whose symbols, in any column, hold the letter or sign
//! (`keysym_to_keycode`). On a German keyboard the key at the place of "Y"
//! says Z, so its place as the name registered another key. [`names`] turns
//! that search round: from the keyboard's symbols it says which names end at
//! each place, and that none does (ö under X11), so the field stores a name
//! that takes the key pressed, or refuses it.
//!
//! Windows registers what a key says too, and the window has its virtual
//! key in the event (`src/lib/utils/pressedKey.ts`). macOS registers places,
//! as the window records them. A stored name always meant the letter, so
//! nothing stored changes. A key DanyWhere presses itself by such a name is
//! found by the same search (`keys_here`).

use std::collections::BTreeMap;

use crate::append_text::KeyPlatform;

/// The symbols of the keyboard as the X server lists them
/// (`GetKeyboardMapping`): `per_code` for each key code from `first_code` on,
/// the columns of every layout set up beside each other.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keymap {
    pub first_code: u8,
    pub per_code: usize,
    pub symbols: Vec<u32>,
}

/// The port that reads the keyboard's symbols; `None` where there is no X
/// server to ask.
pub trait SystemKeymap {
    fn keymap(&self) -> Option<Keymap>;
}

/// The writing keys: the name of their place (`KeyboardEvent.code`), their X
/// key code (evdev's and 8), and the name DanyWhere has for the place, that
/// of the English keyboard.
const PLACES: [(&str, u8, Option<char>); 50] = [
    ("Digit1", 10, Some('1')),
    ("Digit2", 11, Some('2')),
    ("Digit3", 12, Some('3')),
    ("Digit4", 13, Some('4')),
    ("Digit5", 14, Some('5')),
    ("Digit6", 15, Some('6')),
    ("Digit7", 16, Some('7')),
    ("Digit8", 17, Some('8')),
    ("Digit9", 18, Some('9')),
    ("Digit0", 19, Some('0')),
    ("Minus", 20, Some('-')),
    ("Equal", 21, Some('=')),
    ("KeyQ", 24, Some('q')),
    ("KeyW", 25, Some('w')),
    ("KeyE", 26, Some('e')),
    ("KeyR", 27, Some('r')),
    ("KeyT", 28, Some('t')),
    ("KeyY", 29, Some('y')),
    ("KeyU", 30, Some('u')),
    ("KeyI", 31, Some('i')),
    ("KeyO", 32, Some('o')),
    ("KeyP", 33, Some('p')),
    ("BracketLeft", 34, Some('[')),
    ("BracketRight", 35, Some(']')),
    ("KeyA", 38, Some('a')),
    ("KeyS", 39, Some('s')),
    ("KeyD", 40, Some('d')),
    ("KeyF", 41, Some('f')),
    ("KeyG", 42, Some('g')),
    ("KeyH", 43, Some('h')),
    ("KeyJ", 44, Some('j')),
    ("KeyK", 45, Some('k')),
    ("KeyL", 46, Some('l')),
    ("Semicolon", 47, Some(';')),
    ("Quote", 48, None),
    ("Backquote", 49, Some('`')),
    ("Backslash", 51, Some('\\')),
    ("KeyZ", 52, Some('z')),
    ("KeyX", 53, Some('x')),
    ("KeyC", 54, Some('c')),
    ("KeyV", 55, Some('v')),
    ("KeyB", 56, Some('b')),
    ("KeyN", 57, Some('n')),
    ("KeyM", 58, Some('m')),
    ("Comma", 59, Some(',')),
    ("Period", 60, Some('.')),
    ("Slash", 61, Some('/')),
    ("IntlBackslash", 94, None),
    ("IntlRo", 97, None),
    ("IntlYen", 132, None),
];

/// The writing keys' places, each with the name DanyWhere has for it.
pub(super) fn places() -> impl Iterator<Item = (&'static str, Option<char>)> {
    PLACES.iter().map(|(place, _, own)| (*place, *own))
}

/// The X key code of the key at `place`.
pub fn x_key_code(place: &str) -> Option<u8> {
    let (_, code, _) = PLACES.iter().find(|(name, _, _)| *name == place)?;
    Some(*code)
}

/// The place of the key with the X key code `code`, where it is a writing key.
pub(super) fn place_of(code: u16) -> Option<&'static str> {
    let (place, _, _) = PLACES.iter().find(|(_, one, _)| u16::from(*one) == code)?;
    Some(*place)
}

/// The symbol global-hotkey looks for under X11 for `name`: the capital
/// letter, else the sign itself. Never the apostrophe, for which it takes
/// another key (`accelerator::cannot_take`).
fn symbol(name: char) -> u32 {
    u32::from(name.to_ascii_uppercase())
}

impl Keymap {
    /// The symbols of each key, the first of [`Keymap::first_code`].
    fn keys(&self) -> impl Iterator<Item = &[u32]> {
        self.symbols.chunks(self.per_code.max(1))
    }

    /// The key that `name` registers, counted from the first, and the column
    /// its symbol is in there.
    fn end(&self, name: char) -> Option<(usize, usize)> {
        self.keys().enumerate().find_map(|(key, symbols)| {
            let column = symbols.iter().position(|s| *s == symbol(name))?;
            Some((key, column))
        })
    }

    /// The place of the key that `name` registers; `None` where it is none
    /// of the writing keys, or where nothing is registered by that name.
    pub(super) fn registered(&self, name: char) -> Option<&'static str> {
        PLACES.iter().find(|(_, _, own)| *own == Some(name))?;
        let (key, _) = self.end(name)?;
        PLACES
            .iter()
            .find(|(_, code, _)| self.index(*code) == Some(key))
            .map(|(place, _, _)| *place)
    }

    /// Which key of the list has the X key code `code`.
    fn index(&self, code: u8) -> Option<usize> {
        code.checked_sub(self.first_code).map(usize::from)
    }

    /// The symbols of the key with the X key code `code`.
    pub fn of(&self, code: u8) -> Option<&[u32]> {
        self.keys().nth(self.index(code)?)
    }
}

/// The names each writing key can be registered by, by the name of its
/// place: that of the place first where it is one, then in the order of the
/// key's symbols. An empty list is a key that can't be registered. Empty as a
/// whole where the names are the window's own business: on macOS and Windows,
/// and without an X server.
pub fn names(platform: KeyPlatform, system: &dyn SystemKeymap) -> BTreeMap<String, Vec<String>> {
    if platform != KeyPlatform::Linux {
        return BTreeMap::new();
    }
    let Some(keymap) = system.keymap() else {
        return BTreeMap::new();
    };
    if keymap.per_code == 0 {
        return BTreeMap::new();
    }
    // Where each name ends, with the column its symbol is in there.
    let ends: Vec<(char, usize, usize)> = PLACES
        .iter()
        .filter_map(|(_, _, name)| *name)
        .filter_map(|name| keymap.end(name).map(|(key, column)| (name, key, column)))
        .collect();
    PLACES
        .iter()
        .map(|(place, code, own)| {
            let key = keymap.index(*code);
            let mut here: Vec<(bool, usize, char)> = ends
                .iter()
                .filter(|(_, end, _)| Some(*end) == key)
                .map(|(name, _, column)| (Some(*name) != *own, *column, *name))
                .collect();
            here.sort_unstable();
            let names = here.into_iter().map(|(_, _, name)| name.to_string());
            (place.to_string(), names.collect())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    struct Fake(Option<Keymap>);

    impl SystemKeymap for Fake {
        fn keymap(&self) -> Option<Keymap> {
            self.0.clone()
        }
    }

    /// The keyboard of `layout` in the table, read from an X server.
    fn keyboard(layout: &Value) -> Fake {
        let rows = layout["symbols"].as_object().expect("the symbols");
        let per_code = 7;
        let first_code = 8;
        let mut symbols = vec![0; per_code * 248];
        for (code, row) in rows {
            let at = (code.parse::<usize>().expect("a key code") - first_code) * per_code;
            for (column, symbol) in row.as_array().expect("a row").iter().enumerate() {
                symbols[at + column] = symbol.as_u64().expect("a symbol") as u32;
            }
        }
        Fake(Some(Keymap {
            first_code: 8,
            per_code,
            symbols,
        }))
    }

    /// The other side is `src/lib/utils/pressedKey.test.ts`, which reads the
    /// same table.
    #[test]
    fn each_key_is_called_by_what_takes_it_on_each_keyboard() {
        let table: Value =
            serde_json::from_str(include_str!("pressed_keys_cases.json")).expect("the table");
        let mut checked = 0;
        for layout in table["layouts"].as_array().expect("its layouts") {
            let got = names(KeyPlatform::Linux, &keyboard(layout));
            for key in layout["keys"].as_array().expect("its keys") {
                let place = key["code"].as_str().expect("a place");
                let expected: Vec<&str> = key["names"]
                    .as_array()
                    .expect("the names")
                    .iter()
                    .filter_map(Value::as_str)
                    .collect();
                assert_eq!(got[place], expected, "{} {place}", layout["name"]);
                checked += 1;
            }
        }
        assert!(checked > 40, "too few: {checked}");
    }

    /// No two places share a name, and every name is one the plugin takes.
    #[test]
    fn a_name_belongs_to_one_key_and_can_be_registered() {
        let table: Value =
            serde_json::from_str(include_str!("pressed_keys_cases.json")).expect("the table");
        for layout in table["layouts"].as_array().expect("its layouts") {
            let got = names(KeyPlatform::Linux, &keyboard(layout));
            let mut all: Vec<&String> = got.values().flatten().collect();
            let count = all.len();
            all.sort();
            all.dedup();
            assert_eq!(all.len(), count, "{}", layout["name"]);
            for name in all {
                let raw = format!("ctrl+{name}");
                assert!(!super::super::accelerator::cannot_take(
                    &raw,
                    KeyPlatform::Linux
                ));
                assert_eq!(super::super::accelerator::parse(&raw), Ok(()));
            }
        }
    }

    /// global-hotkey's `keysym_to_keycode`: the first key that has `symbol` in
    /// any column.
    fn registered(keymap: &Keymap, symbol: u32) -> Option<usize> {
        let rows = keymap.symbols.chunks(keymap.per_code);
        let row = rows.enumerate().find(|(_, row)| row.contains(&symbol))?.0;
        Some(usize::from(keymap.first_code) + row)
    }

    /// Generated keyboards, several layouts wide, with letters and signs
    /// anywhere, twice or nowhere: a key has exactly the names whose search
    /// ends at it.
    #[test]
    fn on_any_keyboard_a_key_has_the_names_that_take_it_and_no_other() {
        const NAMES: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789`-=[]\\;,./";
        let others = [0, 0, 0x27, 0x61, 0x7a, 0xdf, 0xf6, 0x6c1, 0x7e1, 0xfe50];
        let pool: Vec<u32> = NAMES.chars().map(u32::from).chain(others).collect();
        let mut seed: u64 = 674;
        let mut below = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let (mut taken, mut refused) = (0, 0);
        for keyboard in 0..300 {
            let per_code = 1 + below(8);
            let keymap = Keymap {
                first_code: 8 + below(6) as u8,
                per_code,
                symbols: (0..per_code * (30 + below(200)))
                    .map(|_| match below(4) {
                        0 => pool[below(pool.len())],
                        _ => 0,
                    })
                    .collect(),
            };
            let got = names(KeyPlatform::Linux, &Fake(Some(keymap.clone())));
            assert_eq!(got.len(), PLACES.len());
            for (place, here) in &got {
                let code = usize::from(x_key_code(place).expect("a place"));
                let mut here: Vec<String> = here.iter().map(|n| n.to_uppercase()).collect();
                here.sort();
                let mut expected: Vec<String> = NAMES
                    .chars()
                    .filter(|name| registered(&keymap, u32::from(*name)) == Some(code))
                    .map(String::from)
                    .collect();
                expected.sort();
                assert_eq!(here, expected, "keyboard {keyboard}, {place}");
                if here.is_empty() {
                    refused += 1;
                } else {
                    taken += 1;
                }
            }
        }
        assert!(taken > 2000 && refused > 2000, "{taken} and {refused}");
    }

    #[test]
    fn elsewhere_and_without_a_keyboard_to_ask_the_window_decides() {
        let table: Value =
            serde_json::from_str(include_str!("pressed_keys_cases.json")).expect("the table");
        let german = keyboard(&table["layouts"][0]);
        assert!(names(KeyPlatform::Macos, &german).is_empty());
        assert!(names(KeyPlatform::Windows, &german).is_empty());
        assert!(names(KeyPlatform::Linux, &Fake(None)).is_empty());
        assert!(names(KeyPlatform::Linux, &Fake(Some(Keymap::default()))).is_empty());
    }
}

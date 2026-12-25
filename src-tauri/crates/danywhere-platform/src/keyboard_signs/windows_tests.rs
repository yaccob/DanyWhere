use super::*;
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::key_combo::key_labels::{labels, Keyboard};
use danywhere_core::settings::KeyboardImplementation;
use serde_json::Value;
use std::collections::BTreeMap;

fn table() -> Value {
    serde_json::from_str(include_str!(
        "../../../danywhere-core/src/key_combo/key_labels_cases.json"
    ))
    .expect("the table")
}

/// A layout that answers as Windows documents it, from what its keys say:
/// the scan code's virtual key, and what each types without Shift and with
/// it.
struct Described {
    /// By scan code.
    keys: BTreeMap<u32, u32>,
    /// By virtual key.
    types: BTreeMap<u32, (char, Option<char>)>,
    /// The virtual keys whose plain sign is dead.
    dead: Vec<u32>,
    /// Whether signs come back as capitals, which Windows leaves open.
    capitals: bool,
}

impl Answers for Described {
    fn virtual_key(&self, scan_code: u32) -> u32 {
        self.keys.get(&scan_code).copied().unwrap_or(0)
    }

    fn says(&self, key: u32) -> u32 {
        if (0x41..=0x5A).contains(&key) {
            return key;
        }
        let Some((plain, _)) = self.types.get(&key) else {
            return 0;
        };
        let said = if self.capitals { upper(*plain) } else { *plain };
        u32::from(said) | (u32::from(self.dead.contains(&key)) << 31)
    }

    fn typed_by(&self, character: u16) -> i16 {
        let character = char::from_u32(u32::from(character));
        let mut keys = self.types.iter();
        keys.find_map(|(key, (plain, shifted))| {
            // A dead key types no character by itself.
            if self.dead.contains(key) {
                None
            } else if Some(*plain) == character {
                Some(*key as i16)
            } else if shifted.is_some() && *shifted == character {
                Some(*key as i16 | 0x100)
            } else {
                None
            }
        })
        .unwrap_or(-1)
    }
}

fn described(name: &str, dead: &[u32], capitals: bool) -> Described {
    let layout = &table()["layouts"][name];
    let (mut keys, mut types) = (BTreeMap::new(), BTreeMap::new());
    for (place, says) in layout["signs"].as_object().expect("its signs") {
        let key = layout["virtual_keys"][place].as_u64().expect("its key") as u32;
        let mut says = says.as_str().expect("signs").chars();
        let scan_code = u32::from(x_key_code(place).expect("a place")) - 8;
        keys.insert(scan_code, key);
        types.insert(key, (says.next().expect("a sign"), says.next()));
    }
    Described {
        keys,
        types,
        dead: dead.to_vec(),
        capitals,
    }
}

const WAYS: [(&str, KeyboardImplementation); 2] = [
    ("windows-handy", KeyboardImplementation::HandyKeys),
    ("windows-system", KeyboardImplementation::Tauri),
];

#[test]
fn what_windows_answers_gives_the_labels_of_the_table() {
    let table = table();
    for (name, dead) in [
        ("German (PC)", &[0xDC, 0xDD][..]),
        ("French (PC)", &[0xDD][..]),
        ("US (PC)", &[][..]),
    ] {
        for capitals in [false, true] {
            let keyboard = Keyboard {
                layouts: vec![signs(&described(name, dead, capitals))],
                keymap: None,
            };
            for (way, implementation) in WAYS {
                let cases = table["cases"].as_array().expect("its cases");
                let case = cases
                    .iter()
                    .find(|case| case["way"] == way && case["layouts"][0] == name)
                    .expect("its case");
                let mut expected: BTreeMap<String, String> =
                    serde_json::from_value(case["labels"].clone()).expect("labels");
                // The name only a window gives it.
                let mut got = labels(KeyPlatform::Windows, implementation, Some(&keyboard));
                expected.remove("intlbackslash");
                got.remove("intlbackslash");
                assert_eq!(got, expected, "{name}, {way}, capitals {capitals}");
            }
        }
    }
}

/// Windows names the letters' virtual keys A to Z whatever the layout says;
/// that is no Latin letter on the key.
#[test]
fn a_russian_layout_has_no_latin_letters() {
    let mut russian = described("US (PC)", &[], false);
    for (letter, key) in ('а'..='я').zip(0x41..=0x5A) {
        russian.types.insert(key, (letter, Some(upper(letter))));
    }
    let read = signs(&russian);
    assert_eq!(read.0.get("KeyA"), None);
    let labels_with = |layouts| {
        labels(
            KeyPlatform::Windows,
            KeyboardImplementation::Tauri,
            Some(&Keyboard {
                layouts,
                keymap: None,
            }),
        )
    };
    assert!(labels_with(vec![read.clone()]).is_empty());
    let german = signs(&described("German (PC)", &[0xDC, 0xDD], false));
    assert_eq!(labels_with(vec![read, german])["`"], "Ö");
}

#[test]
fn turkish_letters_keep_their_dots() {
    let mut turkish = described("US (PC)", &[], false);
    turkish.types.insert(0x49, ('ı', Some('I')));
    turkish.types.insert(0xDE, ('i', Some('İ')));
    let read = signs(&turkish);
    assert_eq!(read.0["Quote"].shifted, Some('İ'));
    // Its virtual key says I, which it doesn't type without Shift.
    assert_eq!(read.0.get("KeyI"), None);
}

#[test]
fn an_empty_layout_says_nothing() {
    let nothing = Described {
        keys: BTreeMap::new(),
        types: BTreeMap::new(),
        dead: Vec::new(),
        capitals: false,
    };
    assert_eq!(signs(&nothing), Layout::default());
}

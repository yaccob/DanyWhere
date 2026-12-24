use super::*;
use crate::events::testing::RecordingSink;
use serde_json::Value;

fn table() -> Value {
    serde_json::from_str(include_str!("../key_labels_cases.json")).expect("the table")
}

/// The layout called `name` in the table.
fn layout(table: &Value, name: &str) -> Layout {
    let layout = &table["layouts"][name];
    let signs = layout["signs"].as_object().expect("its signs");
    let place = |name: &str| {
        let mut all = places().map(|(place, _)| place);
        all.find(|place| *place == name).expect("a place")
    };
    Layout(
        signs
            .iter()
            .map(|(name, says)| {
                let mut says = says.as_str().expect("signs").chars();
                let key = layout["virtual_keys"][name].as_u64().unwrap_or(0);
                let sign = KeySign {
                    plain: says.next().expect("a sign"),
                    shifted: says.next(),
                    virtual_key: key as u16,
                };
                (place(name), sign)
            })
            .collect(),
    )
}

fn keyboard(table: &Value, names: &[&str]) -> Keyboard {
    Keyboard {
        layouts: names.iter().map(|name| layout(table, name)).collect(),
        keymap: None,
    }
}

fn labels_of(one: &Value) -> BTreeMap<String, String> {
    serde_json::from_value(one.clone()).expect("labels")
}

const HANDY_KEYS: KeyboardImplementation = KeyboardImplementation::HandyKeys;
const SYSTEM: KeyboardImplementation = KeyboardImplementation::Tauri;

/// The other side is `src/lib/utils/keyLabels.test.ts`, which shows
/// combinations with these labels.
#[test]
fn each_name_is_shown_as_what_is_printed_on_its_key() {
    let table = table();
    let cases = table["cases"].as_array().expect("its cases");
    for case in cases {
        let names: Vec<&str> = case["layouts"]
            .as_array()
            .expect("its layouts")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let keyboard = keyboard(&table, &names);
        let ways: &[_] = match case["way"].as_str().expect("a way") {
            // Both libraries register places there.
            "macos" => &[
                (KeyPlatform::Macos, HANDY_KEYS),
                (KeyPlatform::Macos, SYSTEM),
            ],
            "linux-handy" => &[(KeyPlatform::Linux, HANDY_KEYS)],
            "windows-handy" => &[(KeyPlatform::Windows, HANDY_KEYS)],
            "windows-system" => &[(KeyPlatform::Windows, SYSTEM)],
            way => panic!("no such way: {way}"),
        };
        for (platform, implementation) in ways {
            assert_eq!(
                labels(*platform, *implementation, Some(&keyboard)),
                labels_of(&case["labels"]),
                "{names:?} on {platform:?} with {implementation:?}"
            );
        }
    }
    assert!(cases.len() > 14, "too few: {}", cases.len());
}

/// Whatever the layout: a label is one character one can see, never what
/// Option types, and never the two letters of a capital ß.
#[test]
fn a_label_is_one_character_of_the_key_itself() {
    let sign = |plain, shifted| KeySign {
        plain,
        shifted,
        virtual_key: 0,
    };
    for (plain, shifted, expected) in [
        ('ß', Some('?'), Some('ß')),
        ('ö', Some('Ö'), Some('Ö')),
        ('é', Some('2'), Some('é')),
        // Swiss: Shift makes another letter, a small one.
        ('ü', Some('è'), Some('ü')),
        ('i', Some('İ'), Some('İ')),
        ('ı', Some('I'), Some('I')),
        ('ñ', None, Some('ñ')),
        ('´', Some('`'), Some('´')),
        (' ', None, None),
        ('\u{a0}', None, None),
        ('\u{8}', None, None),
        // A combining accent has nothing to stand on.
        ('\u{301}', Some('?'), None),
    ] {
        assert_eq!(printed(&sign(plain, shifted)), expected, "{plain:?}");
    }
}

#[test]
fn a_key_that_says_nothing_keeps_its_name() {
    let table = table();
    let mut german = layout(&table, "German (Mac)");
    german.0.remove("KeyY");
    let keyboard = Keyboard {
        layouts: vec![german],
        keymap: None,
    };
    let labels = labels(KeyPlatform::Macos, HANDY_KEYS, Some(&keyboard));
    assert_eq!(labels.get("y"), None);
    assert_eq!(labels["z"], "Y");
}

#[test]
fn without_the_x_servers_list_linux_system_shortcuts_keep_their_names() {
    let table = table();
    let keyboard = keyboard(&table, &["German (PC)"]);
    assert!(labels(KeyPlatform::Linux, SYSTEM, Some(&keyboard)).is_empty());
}

#[test]
fn the_windows_hear_of_another_layout_and_only_of_that() {
    let table = table();
    let (sink, now) = (RecordingSink::default(), KeyboardNow::default());
    let labels = |now: &KeyboardNow| now.labels(KeyPlatform::Macos, HANDY_KEYS);
    assert!(labels(&now).is_empty());

    let german = keyboard(&table, &["German (Mac)"]);
    now.is(Some(german.clone()), &sink);
    assert_eq!(sink.take(), [CoreEvent::KeyLabelsChanged]);
    assert_eq!(labels(&now)["y"], "Z");

    now.is(Some(german), &sink);
    assert_eq!(sink.take(), []);

    now.is(Some(keyboard(&table, &["French (Mac)"])), &sink);
    assert_eq!(sink.take(), [CoreEvent::KeyLabelsChanged]);
    assert_eq!(labels(&now).get("y"), None);
    assert_eq!(labels(&now)["q"], "A");

    now.is(None, &sink);
    assert_eq!(sink.take(), [CoreEvent::KeyLabelsChanged]);
    assert!(labels(&now).is_empty());
}

/// Who hears of the change may ask for the labels at once.
#[test]
fn it_is_told_after_the_lock_is_let_go_of() {
    struct Asks<'a>(&'a KeyboardNow);
    impl EventSink for Asks<'_> {
        fn send(&self, _: CoreEvent) {
            assert!(self.0 .0.try_lock().is_ok());
        }
    }
    let now = KeyboardNow::default();
    now.is(Some(Keyboard::default()), &Asks(&now));
}

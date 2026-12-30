use super::*;
use crate::events::testing::RecordingSink;
use serde_json::Value;

pub(in crate::key_combo) fn table() -> Value {
    serde_json::from_str(include_str!("../key_labels_cases.json")).expect("the table")
}

/// The layout called `name` in the table.
pub(in crate::key_combo) fn layout(table: &Value, name: &str) -> Layout {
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
    german.0.remove("Minus");
    let labels = shown_on(german);
    assert_eq!(labels.get("-"), None);
    assert_eq!(labels["y"], "Z");
    // It says "-", which the key without a sign is called by now.
    assert_eq!(labels.get("/"), None);
}

/// The labels of a Mac's keyboard.
fn shown_on(layout: Layout) -> BTreeMap<String, String> {
    let keyboard = Keyboard {
        layouts: vec![layout],
        keymap: None,
    };
    labels(KeyPlatform::Macos, HANDY_KEYS, Some(&keyboard))
}

/// Of two keys that say the same, one is shown by its name, so that no
/// combination reads like another.
#[test]
fn two_keys_that_say_the_same_have_two_labels() {
    let table = table();
    for (changed, expected) in [
        // Vietnamese: 5 is a grave accent, as the key it is called by.
        (&[("Digit5", '`')][..], &[][..]),
        // Latin American: neither is called by what both say.
        (
            &[("Backquote", '|'), ("IntlBackslash", '|')][..],
            &[("`", "|")][..],
        ),
        // B gives way to P, and C to B then.
        (&[("KeyB", 'p'), ("KeyC", 'b')][..], &[][..]),
        (
            &[("KeyB", 'p'), ("KeyP", 'b')][..],
            &[("b", "P"), ("p", "B")][..],
        ),
    ] {
        let mut layout = layout(&table, "US (Mac)");
        for (place, plain) in changed {
            let capital = plain.is_lowercase().then(|| plain.to_ascii_uppercase());
            let sign = layout.0.get_mut(place).expect("a key");
            (sign.plain, sign.shifted) = (*plain, capital);
        }
        let mut labels = shown_on(layout);
        assert_eq!(labels.remove("intlbackslash").as_deref(), Some("§"));
        let expected = expected.iter().map(|(a, b)| (a.to_string(), b.to_string()));
        assert_eq!(labels, expected.collect(), "{changed:?}");
    }
}

/// Keyboards made up from the table's, their keys exchanged, doubled and taken
/// away: no two keys are shown alike, and a key is shown by its name only
/// where it says nothing or another one is shown by what it says.
#[test]
fn no_two_keys_are_shown_alike_whatever_the_keyboard() {
    let table = table();
    let names_of_layouts: Vec<&String> =
        table["layouts"].as_object().expect("them").keys().collect();
    let all: Vec<&'static str> = places().map(|(place, _)| place).collect();
    let mut state = 689_u64;
    let mut below = |end: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize % end
    };
    let mut gave_way = 0;
    for _ in 0..1_000 {
        let mut layout = layout(&table, names_of_layouts[below(names_of_layouts.len())]);
        for _ in 0..below(12) {
            let (one, other) = (all[below(all.len())], all[below(all.len())]);
            let signs = (layout.0.remove(one), layout.0.get(other).copied());
            match (below(4), signs) {
                (0, _) => {}
                (1, (Some(sign), Some(double))) => {
                    let virtual_key = sign.virtual_key;
                    layout.0.insert(
                        one,
                        KeySign {
                            virtual_key,
                            ..double
                        },
                    );
                }
                (_, (Some(sign), Some(others))) if one != other => {
                    layout.0.insert(one, others);
                    layout.0.insert(other, sign);
                }
                (_, (sign, _)) => layout.0.extend(sign.map(|sign| (one, sign))),
            }
        }
        if !layout.has_latin_letters() {
            continue;
        }
        let mut symbols = vec![0; 2 * 248];
        for (place, sign) in &layout.0 {
            let key =
                usize::from(crate::key_combo::pressed_keys::x_key_code(place).expect("a key"));
            symbols[2 * (key - 8)] = u32::from(sign.plain);
            symbols[2 * (key - 8) + 1] = sign.shifted.map_or(0, u32::from);
        }
        let keyboard = Keyboard {
            layouts: vec![layout.clone()],
            keymap: Some(Keymap {
                first_code: 8,
                per_code: 2,
                symbols,
            }),
        };
        for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
            for way in [HANDY_KEYS, SYSTEM] {
                let labels = labels(platform, way, Some(&keyboard));
                let keymap = keyboard.keymap.as_ref();
                let mut shown = Vec::new();
                for (place, name) in names() {
                    let label = labels.get(&name).cloned();
                    match key_of(&name, place, platform, way, &layout, keymap) {
                        Some(place) => {
                            let text = label.unwrap_or_else(|| name.to_uppercase());
                            shown.push((name, place, text));
                        }
                        None => assert_eq!(label, None, "{name} has no key"),
                    }
                }
                let key_shown_as = |text: &str| shown.iter().find(|(_, _, one)| one == text);
                for (name, place, text) in &shown {
                    let told = || format!("{name} at {place} on {platform:?}, {way:?}: {shown:?}");
                    let (_, first, _) = key_shown_as(text).expect("itself");
                    assert_eq!(first, place, "two keys called {text}: {}", told());
                    let says = layout.0.get(place).and_then(printed).map(String::from);
                    if says.as_ref() != Some(text) {
                        assert_eq!(*text, own_text(name), "{}", told());
                        let taken = says.map(|says| key_shown_as(&says).is_some());
                        assert_ne!(taken, Some(false), "no key has its label: {}", told());
                        gave_way += usize::from(taken.is_some());
                    }
                }
            }
        }
    }
    assert!(gave_way > 1_000, "too few: {gave_way}");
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

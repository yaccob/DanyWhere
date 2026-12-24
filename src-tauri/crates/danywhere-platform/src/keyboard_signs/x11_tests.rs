use super::*;
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::key_combo::key_labels::labels;
use danywhere_core::key_combo::pressed_keys::{names, SystemKeymap};
use danywhere_core::settings::KeyboardImplementation;
use serde_json::Value;

struct Listed(Keymap);

impl SystemKeymap for Listed {
    fn keymap(&self) -> Option<Keymap> {
        Some(self.0.clone())
    }
}

/// The X server's lists the names of the pressed keys are tested on.
fn lists() -> Vec<(String, Keymap)> {
    let table: Value = serde_json::from_str(include_str!(
        "../../../danywhere-core/src/key_combo/pressed_keys_cases.json"
    ))
    .expect("the table");
    let layouts = table["layouts"].as_array().expect("its layouts");
    layouts
        .iter()
        .map(|layout| {
            let (per_code, first_code) = (8, 8);
            let mut symbols = vec![0; per_code * 248];
            for (code, row) in layout["symbols"].as_object().expect("symbols") {
                let at = (code.parse::<usize>().expect("a code") - first_code) * per_code;
                for (column, symbol) in row.as_array().expect("a row").iter().enumerate() {
                    symbols[at + column] = symbol.as_u64().expect("a symbol") as u32;
                }
            }
            let keymap = Keymap {
                first_code: 8,
                per_code,
                symbols,
            };
            (layout["name"].as_str().expect("a name").into(), keymap)
        })
        .collect()
}

fn list(name: &str) -> Keymap {
    let mut lists = lists().into_iter();
    lists.find(|(one, _)| one == name).expect("the layout").1
}

/// The labels where the layout `group` of the list `name` is in use, as
/// "name label" in the names' order.
fn shown(name: &str, group: usize, implementation: KeyboardImplementation) -> String {
    let keyboard = keyboard(list(name), group);
    labels(KeyPlatform::Linux, implementation, keyboard.as_ref())
        .into_iter()
        .filter(|(name, _)| name != "intlbackslash")
        .map(|(name, label)| format!("{name}{label}"))
        .collect::<Vec<_>>()
        .join(" ")
}

const HANDY_KEYS: KeyboardImplementation = KeyboardImplementation::HandyKeys;
const SYSTEM: KeyboardImplementation = KeyboardImplementation::Tauri;

#[test]
fn handy_keys_names_a_place_and_the_label_says_what_lies_there() {
    let german = r"'Ä -ß /- ;Ö =´ [Ü \# ]+ `^ yZ zY §<";
    assert_eq!(shown("German", 0, HANDY_KEYS), german);
    assert_eq!(
        shown("French", 0, HANDY_KEYS),
        r#"'ù ,; -) .: /! 0à 1& 2é 3" 4' 5( 6- 7è 8_ 9ç ;M [^ \* ]$ `² aQ m, qA wZ zW §<"#
    );
    assert_eq!(shown("English (US)", 0, HANDY_KEYS), "§<");
    assert_eq!(shown("English (UK)", 0, HANDY_KEYS), r"\# §\");
}

/// global-hotkey takes the first key that has the sign in any column: "\" is
/// on ß with AltGr, "/" on 7 with Shift.
#[test]
fn a_system_shortcut_is_shown_as_the_key_it_takes() {
    assert_eq!(shown("German", 0, SYSTEM), r"/7 ;, =0 [8 \ß ]9");
    assert_eq!(shown("English (US)", 0, SYSTEM), r"");
}

#[test]
fn of_two_layouts_the_one_in_use_says_what_is_shown() {
    let both = "English (US) and German";
    assert_eq!(shown(both, 0, HANDY_KEYS), "§<");
    assert_eq!(shown(both, 1, HANDY_KEYS), shown("German", 0, HANDY_KEYS));
    // Both letters end at the key of the English Y, which says Z in German.
    assert!(shown(both, 0, SYSTEM).ends_with("zY"));
    assert!(shown(both, 1, SYSTEM).ends_with("yZ"));
}

#[test]
fn a_layout_without_latin_letters_leaves_the_labels_to_the_other_one() {
    let both = "English (US) and Russian";
    for implementation in [HANDY_KEYS, SYSTEM] {
        assert_eq!(
            shown(both, 1, implementation),
            shown(both, 0, implementation)
        );
    }
}

/// The list doesn't say where a third layout lies.
#[test]
fn a_third_layout_is_unknown() {
    assert_eq!(keyboard(list("German"), 2), None);
    assert_eq!(shown("German", 3, HANDY_KEYS), "");
}

/// The key a field stored under a name shows what that very key says: the
/// labels go back the way the names came.
#[test]
fn a_recorded_key_is_shown_as_the_key_pressed() {
    let mut checked = 0;
    for (layout, keymap) in lists() {
        let group = usize::from(layout.contains("and German"));
        let says = signs(&keymap, group);
        let read = keyboard(keymap.clone(), group);
        let labels = labels(KeyPlatform::Linux, SYSTEM, read.as_ref());
        for (place, names) in names(KeyPlatform::Linux, &Listed(keymap)) {
            for name in names {
                let shown = labels.get(&name).cloned();
                let shown = shown.unwrap_or(name.to_uppercase());
                let sign = &says.0[place.as_str()];
                let printed = [Some(sign.plain), sign.shifted];
                assert!(
                    printed.contains(&shown.chars().next()),
                    "{layout}: {place} was stored as {name}, shown as {shown}"
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 200, "too few: {checked}");
}

#[test]
fn symbols_of_every_alphabet_have_their_character() {
    for (symbol, expected) in [
        (0xfc, Some('ü')),
        // Polish, Turkish and Cyrillic, from before Unicode.
        (0x1b3, Some('ł')),
        (0x2b9, Some('ı')),
        (0x6c1, Some('а')),
        (0x0100_1e9e, Some('ẞ')),
        (0xfe50, Some('`')),
        (0xfe51, Some('´')),
        (0xfe52, Some('^')),
        (0xfe57, Some('¨')),
        (0xfe5c, Some('˛')),
        (0xfe5d, None),
        (0, None),
        // Left Shift.
        (0xffe1, None),
    ] {
        assert_eq!(character(symbol), expected, "{symbol:#x}");
    }
}

/// The X server tells a client that uses XKB of another list of symbols
/// (setxkbmap, a session that sets up its layouts late, another keyboard)
/// only where it asked for that.
#[cfg(target_os = "linux")]
#[test]
fn the_x_server_is_asked_to_tell_another_list_and_another_layout() {
    use x11rb::protocol::xkb::{EventType, MapPart, NKNDetail, StatePart};

    let asked = system::events();
    let keyboard = asked.details.new_keyboard_notify;
    let keyboard = keyboard.map(|one| (one.affect_new_keyboard, one.new_keyboard_details));
    assert_eq!(keyboard, Some((NKNDetail::KEYCODES, NKNDetail::KEYCODES)));
    let layout = asked.details.state_notify;
    let layout = layout.map(|one| (one.affect_state, one.state_details));
    assert_eq!(layout, Some((StatePart::GROUP_LOCK, StatePart::GROUP_LOCK)));
    assert_eq!(asked.select_all, EventType::MAP_NOTIFY);
    assert_eq!(
        (asked.affect_map, asked.map),
        (MapPart::KEY_SYMS, MapPart::KEY_SYMS)
    );
    // Panics where the events and their details don't fit together.
    let (request, _) = asked.serialize(135);
    let new_keyboard_map_and_state = 0b111u16.to_ne_bytes();
    assert_eq!(request[0][6..8], new_keyboard_map_and_state);
}

/// On a real X server, whose layout it changes: `xvfb-run cargo test -p
/// danywhere-platform --lib an_x_server -- --ignored`, with `setxkbmap`.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs an X server of its own and setxkbmap"]
fn an_x_server_tells_each_switch_of_the_layout() {
    use std::sync::mpsc;
    use std::time::Duration;

    let set = |layout: &str| {
        let status = std::process::Command::new("setxkbmap").arg(layout).status();
        assert!(status.expect("setxkbmap").success());
    };
    set("us");
    let (tell, told) = mpsc::channel();
    std::thread::spawn(move || {
        follow(&move |keyboard: Option<Keyboard>| {
            let _ = tell.send(labels(KeyPlatform::Linux, HANDY_KEYS, keyboard.as_ref()));
        })
    });
    // A switch may be told in several steps.
    let wait_for = |label: Option<&str>| loop {
        let labels = told
            .recv_timeout(Duration::from_secs(10))
            .expect("the switch");
        if labels.get("y").map(String::as_str) == label {
            break;
        }
    };
    wait_for(None);
    set("de");
    wait_for(Some("Z"));
    set("us");
    wait_for(None);
}

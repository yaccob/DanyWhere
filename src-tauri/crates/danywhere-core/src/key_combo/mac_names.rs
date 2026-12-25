//! DanyWhere: a stored combination as macOS names it, in the app's language,
//! for the tray's line about the keys another app holds (`key_lock`): the
//! symbols on the keys written together, ⌥ first and the others in the order
//! of the menus, a word set apart by a space ("⌥⌃D", "⌃ Leertaste").
//!
//! The windows name combinations with `formatKeyCombination`
//! (`src/lib/utils/keyboard.ts`); both are held to the cases of
//! `mac_names_cases.json`. Only macOS: no other system has such a line.

use std::collections::BTreeMap;

use crate::tray_i18n::TrayStrings;

/// The modifiers in the order they are named, with every name they are
/// stored by.
const MODIFIERS: [(&str, &[&str]); 5] = [
    ("fn", &["fn", "function"]),
    ("⌥", &["option", "opt", "alt"]),
    ("⌃", &["ctrl", "control"]),
    ("⇧", &["shift"]),
    ("⌘", &["command", "cmd", "meta", "super", "win", "windows"]),
];

/// `combination` as macOS names it, with the words of `strings` and
/// `labels`, what is printed on the keys (`key_labels::labels`).
pub fn mac_name(
    combination: &str,
    strings: &TrayStrings,
    labels: &BTreeMap<String, String>,
) -> String {
    let mut modifiers: Vec<(usize, String)> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    for part in combination.split('+') {
        let part = part.trim().to_lowercase();
        if part.is_empty() {
            continue;
        }
        let sides = [
            ("_left", &strings.key_name_left),
            ("_right", &strings.key_name_right),
        ];
        let sided = sides
            .iter()
            .find_map(|(end, word)| Some((modifier(part.strip_suffix(end)?)?, *word)));
        if let Some((at, word)) = sided {
            modifiers.push((at, word.replace("{{key}}", MODIFIERS[at].0)));
        } else if let Some(at) = modifier(&part) {
            modifiers.push((at, MODIFIERS[at].0.to_string()));
        } else {
            let printed = labels.get(&part).cloned();
            keys.push(printed.unwrap_or_else(|| key_name(&part, strings)));
        }
    }
    modifiers.sort_by_key(|(at, _)| *at);
    let labels = modifiers.into_iter().map(|(_, label)| label).chain(keys);
    let mut name = String::new();
    let mut after_a_word = false;
    for label in labels {
        let word = is_word(&label);
        if !name.is_empty() && (word || after_a_word) {
            name.push(' ');
        }
        name.push_str(&label);
        after_a_word = word;
    }
    name
}

fn modifier(name: &str) -> Option<usize> {
    MODIFIERS
        .iter()
        .position(|(_, names)| names.contains(&name))
}

/// A label written in letters, which macOS sets apart by a space.
fn is_word(label: &str) -> bool {
    let mut letters = 0;
    label.chars().any(|c| {
        letters = if c.is_alphabetic() { letters + 1 } else { 0 };
        letters == 2 || c == ' '
    })
}

/// A main key's label.
fn key_name(name: &str, strings: &TrayStrings) -> String {
    let word = match name {
        "up" => "↑",
        "down" => "↓",
        "left" => "←",
        "right" => "→",
        "return" | "enter" => "↩",
        "tab" => "⇥",
        // handy-keys, macOS's backend, calls Backspace "delete".
        "delete" | "backspace" => "⌫",
        "forwarddelete" => "⌦",
        "escape" | "esc" => "esc",
        "home" => "↖",
        "end" => "↘",
        "pageup" => "⇞",
        "pagedown" => "⇟",
        "capslock" => "⇪",
        "keypadenter" => "⌤",
        "jiseisu" | "eisu" => "英数",
        "jiskana" | "kana" => "かな",
        "jisunderscore" => "_",
        "space" => &strings.key_name_space,
        "insert" => &strings.key_name_insert,
        "numlock" => &strings.key_name_num_lock,
        "scrolllock" => &strings.key_name_scroll_lock,
        "printscreen" => &strings.key_name_print_screen,
        "pause" => &strings.key_name_pause,
        "contextmenu" | "menu" => &strings.key_name_menu,
        "playpause" => &strings.key_name_play_pause,
        "stop" => &strings.key_name_stop,
        "prevtrack" => &strings.key_name_previous_track,
        "nexttrack" => &strings.key_name_next_track,
        "mouseleft" => &strings.key_name_mouse_left,
        "mouseright" => &strings.key_name_mouse_right,
        "mousemiddle" => &strings.key_name_mouse_middle,
        "mousex1" => &strings.key_name_mouse_back,
        "mousex2" => &strings.key_name_mouse_forward,
        "dictation" => &strings.key_name_dictation,
        _ => {
            return match name.strip_prefix("keypad") {
                Some(own) if !own.is_empty() => {
                    strings.key_name_keypad.replace("{{key}}", &keypad_key(own))
                }
                _ => capitalized(name),
            }
        }
    };
    word.to_string()
}

/// A keypad key's own part ("1", "+").
fn keypad_key(own: &str) -> String {
    match own {
        "plus" => "+",
        "minus" => "-",
        "multiply" => "*",
        "divide" => "/",
        "decimal" => ".",
        "equals" => "=",
        "comma" => ",",
        "clear" => "⌧",
        _ => return own.to_uppercase(),
    }
    .to_string()
}

/// Any other key: a letter, a digit, a sign, F5 as printed.
fn capitalized(name: &str) -> String {
    let mut rest = name.chars();
    rest.next()
        .map(|first| first.to_uppercase().chain(rest).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tray_i18n::get_tray_translations;

    /// The cases the window's names are checked against too
    /// (`src/lib/utils/keyNames.test.ts`).
    #[test]
    fn every_shared_case_is_named_as_the_window_names_it() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("mac_names_cases.json")).expect("the table");
        let cases = table["cases"].as_array().expect("its cases");
        assert!(cases.len() > 50, "too few cases: {}", cases.len());
        for case in cases {
            let keys = case["keys"].as_str().expect("keys");
            for locale in ["en", "de"] {
                let strings = get_tray_translations(Some(locale.to_string()));
                let name = case[locale].as_str().expect("a name");
                assert_eq!(
                    mac_name(keys, &strings, &BTreeMap::new()),
                    name,
                    "{keys} in {locale}"
                );
            }
        }
    }

    /// A key is called what is printed on it, as in the windows
    /// (`src/lib/utils/keyLabels.test.ts`).
    #[test]
    fn a_key_is_named_by_what_is_printed_on_it() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("key_labels_cases.json")).expect("the table");
        let strings = get_tray_translations(Some("en".to_string()));
        let mut checked = 0;
        for case in table["shown"].as_array().expect("its cases") {
            if case["os"] != "macos" {
                continue;
            }
            let of_layout = |one: &&serde_json::Value| {
                one["way"] == case["way"] && one["layouts"] == serde_json::json!([case["layout"]])
            };
            let mut layouts = table["cases"].as_array().expect("the layouts").iter();
            let labels = &layouts.find(of_layout).expect("its layout")["labels"];
            let labels = serde_json::from_value(labels.clone()).expect("its labels");
            let stored = case["stored"].as_str().expect("keys");
            assert_eq!(
                mac_name(stored, &strings, &labels),
                case["text"],
                "{stored}"
            );
            checked += 1;
        }
        assert!(checked > 15, "too few cases: {checked}");
    }
}

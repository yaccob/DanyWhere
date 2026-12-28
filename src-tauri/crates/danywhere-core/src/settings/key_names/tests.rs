use serde_json::{json, Value};

use super::*;
use crate::key_combo::{Hotkey, Key};
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::{loaded_for, loaded_with_change, SystemFacts};
use crate::workflow::edit::{Edit, Target};
use crate::workflow::stored::{edit_layer, lossless, settle};
use crate::workflow::{Action, On, Step, Workflow, REST};

mod whole_files;

const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];
const LIBRARIES: [KeyboardImplementation; 2] = [
    KeyboardImplementation::HandyKeys,
    KeyboardImplementation::Tauri,
];
const WORK: &str = "profile_1795300000001";

fn facts(platform: KeyPlatform) -> SystemFacts {
    SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    }
}

/// The key "delete" was registered as before there was one name per key,
/// from the two libraries' own tables.
fn delete_was(library: KeyboardImplementation) -> Key {
    match library {
        KeyboardImplementation::Tauri => Key::ForwardDelete,
        _ => Key::Delete,
    }
}

fn key_of(combination: &str) -> Option<Key> {
    combination.parse::<Hotkey>().expect(combination).key
}

/// Settings of `platform` with `library` as an older version stored them:
/// "delete" in every list, the whole app's shortcuts and a profile.
fn older(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    let mut settings = loaded_for(&facts(platform), json!({}));
    settings.keyboard_implementation = library;
    settings.start_keys.push(StartKey {
        id: "own".to_string(),
        shortcut: "ctrl+alt+delete".to_string(),
    });
    for list in [
        &mut settings.hold_keys,
        &mut settings.end_keys,
        &mut settings.instruction_keys,
    ] {
        let mut key = list[0].clone();
        key.id = format!("{}_own", key.id);
        key.shortcut = "ctrl+shift+alt+delete".to_string();
        list.push(key);
    }
    settings
        .bindings
        .get_mut("paste_last_transcript")
        .expect("the shortcut")
        .current_binding = "super+delete".to_string();
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    settings.workflow = None;
    settings.default_values.as_mut().unwrap().workflow = None;
    let work = crate::profiles::profile_for_test(&settings, WORK, "Work", |_| {});
    settings.profiles = vec![work];
    settings.active_profile_id = DEFAULT_PROFILE_ID.to_string();
    settle(&mut settings, platform, None);
    settings
}

/// Every combination of `settings` with "delete" as an older version had
/// it, by where it is.
fn combinations(settings: &AppSettings) -> Vec<(String, String)> {
    fn walk(at: &str, value: &Value, found: &mut Vec<(String, String)>) {
        match value {
            Value::Object(map) => {
                for (name, inner) in map {
                    match (name.as_str(), inner.as_str()) {
                        ("shortcut" | "current_binding" | "keys", Some(keys)) => {
                            found.push((format!("{at}.{name}"), keys.to_string()))
                        }
                        _ => walk(&format!("{at}.{name}"), inner, found),
                    }
                }
            }
            Value::Array(list) => {
                for (index, inner) in list.iter().enumerate() {
                    walk(&format!("{at}[{index}]"), inner, found);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    walk("", &serde_json::to_value(settings).unwrap(), &mut found);
    found
}

#[test]
fn a_stored_delete_stays_the_key_it_was_registered_as() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let what = format!("{platform:?} {library:?}");
            let before = older(platform, library);
            let (after, changed) =
                loaded_with_change(&facts(platform), serde_json::to_value(&before).unwrap());
            assert!(changed, "{what}");
            let (was, is) = (combinations(&before), combinations(&after));
            assert_eq!(was.len(), is.len(), "{what}: none went or came");
            let mut deletes = 0;
            for ((at, was), (at_now, is)) in was.iter().zip(&is) {
                assert_eq!(at, at_now, "{what}");
                if !was.split('+').any(|part| part == "delete") {
                    assert_eq!(was, is, "{what} {at}");
                    continue;
                }
                deletes += 1;
                assert_eq!(key_of(is), Some(delete_was(library)), "{what} {at}: {is}");
                assert!(!is.split('+').any(|part| part == "delete"), "{what} {at}");
            }
            assert!(deletes > 15, "{what}: only {deletes}");

            let stored = serde_json::to_value(&after).unwrap();
            let (again, changed) = loaded_with_change(&facts(platform), stored);
            assert!(!changed, "{what}: a second start changes nothing");
            assert_eq!(combinations(&again), is, "{what}");
        }
    }
}

/// The library is what the keys were stored with, not one chosen later: a
/// switch after the update leaves each key what it is.
#[test]
fn a_switch_of_the_library_afterwards_leaves_the_key() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let stored = serde_json::to_value(older(platform, library)).unwrap();
            let mut settings = loaded_for(&facts(platform), stored);
            for next in LIBRARIES {
                settings.keyboard_implementation = next;
                let stored = serde_json::to_value(&settings).unwrap();
                settings = loaded_for(&facts(platform), stored);
                let own = &settings.start_keys.last().unwrap().shortcut;
                assert_eq!(key_of(own), Some(delete_was(library)), "{own}");
            }
        }
    }
}

/// Without a library nothing was registered: the key is the one the page
/// showed, which is the factory library's of the system.
#[test]
fn without_a_library_the_key_is_the_one_shown() {
    for (platform, key) in [
        (KeyPlatform::Macos, Key::Delete),
        (KeyPlatform::Windows, Key::Delete),
        (KeyPlatform::Linux, Key::ForwardDelete),
    ] {
        let stored = serde_json::to_value(older(platform, KeyboardImplementation::None)).unwrap();
        let settings = loaded_for(&facts(platform), stored);
        let own = &settings.start_keys.last().unwrap().shortcut;
        assert_eq!(key_of(own), Some(key), "{platform:?}");
    }
}

/// A workflow a person changed comes through with its keys, its boxes and
/// its note, whether "delete" is in the lists, in the workflow alone or in
/// both; none is replaced by the lists'.
#[test]
fn a_workflow_a_person_changed_is_kept_with_its_keys() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            for in_lists in [true, false] {
                for layer in [DEFAULT_PROFILE_ID, WORK] {
                    let what = format!("{platform:?} {library:?} {in_lists} {layer}");
                    let mut before = older(platform, library);
                    if !in_lists {
                        let text = serde_json::to_string(&before).unwrap();
                        let text = text.replace("+delete\"", "+f9\"");
                        before = serde_json::from_str(&text).unwrap();
                        settle(&mut before, platform, None);
                    }
                    let stored = crate::workflow::stored::of_layer(&before, layer).unwrap();
                    let exits = Workflow::from_json(stored).unwrap().exits;
                    let mut ends = exits.iter().filter(|exit| {
                        exit.from != REST
                            && exit.on == On::Press
                            && crate::workflow::complete::testing::rests(&exits, exit.to)
                    });
                    let end = ends.next().expect("an end").clone();
                    let edit = Edit::AddExit {
                        from: Target::Circle(REST),
                        on: On::Press,
                        keys: Some("ctrl+super+delete".to_string()),
                        ms: None,
                        to: Target::New(1),
                        steps: vec![Step::of(Action::StartRecording)],
                        like: None,
                    };
                    let back = Edit::AddExit {
                        from: Target::New(1),
                        on: On::Press,
                        keys: Some("ctrl+super+f8".to_string()),
                        ms: None,
                        to: Target::Circle(REST),
                        steps: end.steps.clone(),
                        like: Some(end.id.clone()),
                    };
                    let edits = vec![edit, back];
                    edit_layer(&mut before, layer, &Edit::Several { edits }, platform)
                        .expect("the change");
                    settle(&mut before, platform, None);
                    let of = |settings: &AppSettings| {
                        crate::workflow::stored::of_layer(settings, layer)
                            .cloned()
                            .expect("a workflow")
                    };
                    assert!(!lossless(&of(&before)), "{what}: changed by a person");

                    let stored = serde_json::to_value(&before).unwrap();
                    let after = loaded_for(&facts(platform), stored);
                    let now = of(&after);
                    assert!(!lossless(&now), "{what}: replaced by the lists'");
                    let was = Workflow::from_json(&of(&before)).unwrap();
                    let is = Workflow::from_json(&now).unwrap();
                    assert_eq!(was.exits.len(), is.exits.len(), "{what}");
                    let mut deletes = 0;
                    for (was, is) in was.exits.iter().zip(&is.exits) {
                        assert_eq!((&was.id, was.from, was.to), (&is.id, is.from, is.to));
                        assert_eq!(was.steps, is.steps, "{what}");
                        let keys = was.keys.as_deref().unwrap_or_default();
                        if keys.split('+').any(|part| part == "delete") {
                            deletes += 1;
                            let key = key_of(is.keys.as_deref().unwrap());
                            assert_eq!(key, Some(delete_was(library)), "{what}");
                        } else {
                            assert_eq!(was.keys, is.keys, "{what}");
                        }
                    }
                    assert!(deletes > usize::from(in_lists), "{what}: {deletes}");
                    let stored = serde_json::to_value(&after).unwrap();
                    let (_, changed) = loaded_with_change(&facts(platform), stored);
                    assert!(!changed, "{what}: once");
                }
            }
        }
    }
}

/// The browser's names of the system's shortcuts become the core's, for the
/// key the plugin registers under either: with handy-keys they stay.
#[test]
fn a_browser_s_name_becomes_the_core_s_for_the_same_key() {
    use crate::key_combo::accelerator::KEY_NAMES;
    for platform in SYSTEMS {
        for name in KEY_NAMES {
            let raw = format!("ctrl+{}", name.to_lowercase());
            let Some(now) = renamed(&raw, platform, KeyboardImplementation::Tauri) else {
                continue;
            };
            assert!(key_of(&now).is_some(), "{raw}: {now}");
            assert!(
                platform != KeyPlatform::current()
                    || KeyboardImplementation::Tauri.check_shortcut(&now).is_ok(),
                "{platform:?} {now}"
            );
            assert_eq!(renamed(&now, platform, KeyboardImplementation::Tauri), None);
        }
        assert_eq!(
            renamed(
                "ctrl+mediastop",
                platform,
                KeyboardImplementation::HandyKeys
            ),
            None
        );
    }
}

/// Two names of one key are one key for the check whether it is taken.
#[test]
fn the_old_and_the_new_name_of_a_key_are_the_same_press() {
    for (old, new, platform, library) in [
        (
            "ctrl+delete",
            "ctrl+forwarddelete",
            KeyPlatform::Windows,
            KeyboardImplementation::Tauri,
        ),
        (
            "ctrl+delete",
            "ctrl+forwarddelete",
            KeyPlatform::Linux,
            KeyboardImplementation::Tauri,
        ),
        (
            "ctrl+Delete",
            "ctrl+backspace",
            KeyPlatform::Linux,
            KeyboardImplementation::HandyKeys,
        ),
        (
            "cmd+numpadenter",
            "cmd+keypadenter",
            KeyPlatform::Macos,
            KeyboardImplementation::Tauri,
        ),
        (
            "ctrl+numlock",
            "ctrl+keypadclear",
            KeyPlatform::Macos,
            KeyboardImplementation::Tauri,
        ),
        (
            "ctrl+numpadenter",
            "ctrl+return",
            KeyPlatform::Windows,
            KeyboardImplementation::Tauri,
        ),
        (
            "ctrl+mediaplaypause",
            "ctrl+playpause",
            KeyPlatform::Macos,
            KeyboardImplementation::Tauri,
        ),
    ] {
        let stored = renamed(old, platform, library).expect(old);
        assert!(crate::key_sides::identical_press(&stored, new), "{old}");
        assert!(!crate::key_sides::identical_press(old, new) || old == "ctrl+Delete");
    }
    assert!(!crate::key_sides::same_press(
        "ctrl+backspace",
        "ctrl+forwarddelete"
    ));
}

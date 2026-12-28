//! A workflow a person changed, read with another keyboard library or on
//! another system than it was changed on: the fallback while another app
//! holds the keys, a switch of the keyboard library in the settings, the
//! settings of another computer. The same workflow runs, whatever of it
//! can't be registered there, and going there and back leaves it as it was,
//! byte for byte.

use super::*;
use crate::end_keys::EndKey;
use crate::settings::testing::MemoryFile;
use crate::start_keys::StartKey;
use crate::workflow::edit::{Edit, Target};
use crate::workflow::{On, REST};

const WORK: &str = "profile_1795300000001";
const LAYERS: [&str; 2] = [DEFAULT_PROFILE_ID, WORK];
const EVERY_LIBRARY: [KeyboardImplementation; 3] = [
    KeyboardImplementation::HandyKeys,
    KeyboardImplementation::Tauri,
    KeyboardImplementation::None,
];

fn end(settings: &AppSettings, id: &str, shortcut: &str) -> EndKey {
    EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        ..settings.end_keys[0].clone()
    }
}

/// The settings of `platform` with handy-keys, a hold shortcut alone beside
/// the factory's keys, a second start shortcut and an end shortcut of its
/// own, in the defaults and a profile that follows them; and `layer`'s
/// workflow changed on the page: the second start's box at rest taken away,
/// the end moved to `end_keys`, a start box added at rest on `added`.
fn changed(platform: KeyPlatform, layer: &str, end_keys: &str, added: &str) -> AppSettings {
    let mut settings = crate::settings::loaded_for(&facts(platform), json!({}));
    settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    settings.start_keys.push(StartKey {
        id: "gone".to_string(),
        shortcut: "alt+d".to_string(),
    });
    let hold = end(&settings, "alone", "ctrl+x");
    settings.hold_keys.push(hold);
    let enter = end(&settings, "enter", "ctrl+return");
    settings.end_keys.push(enter);
    let press = end(&settings, "press_gone", "alt+d");
    settings.end_keys.push(press);
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    settings.workflow = None;
    settings.default_values.as_mut().unwrap().workflow = None;
    let work = crate::profiles::profile_for_test(&settings, WORK, "Work", |_| {});
    settings.profiles = vec![work];
    settings.active_profile_id = DEFAULT_PROFILE_ID.to_string();
    settle(&mut settings, platform, None);

    let before = workflow_of(&super::layer(&settings, layer)).exits;
    let gone = before
        .iter()
        .find(|exit| exit.from == REST && exit.keys.as_deref() == Some("alt+d"))
        .expect("the second start's box");
    let ends = before
        .iter()
        .find(|exit| {
            crate::workflow::complete::testing::rests(&before, exit.to)
                && exit.keys.as_deref() == Some("ctrl+return")
        })
        .expect("the end's box");
    let mut edits = vec![Edit::RemoveExit {
        exit: gone.id.clone(),
    }];
    let moved = before
        .iter()
        .filter(|exit| exit.on == On::Press && exit.keys.as_deref() == Some("ctrl+return"));
    edits.extend(moved.map(|exit| Edit::SetEvent {
        exit: exit.id.clone(),
        on: On::Press,
        keys: Some(end_keys.to_string()),
    }));
    edits.push(Edit::AddExit {
        from: Target::Circle(REST),
        on: On::Press,
        keys: Some(added.to_string()),
        ms: None,
        to: Target::New(1),
        steps: vec![Step::of(Action::StartRecording)],
        like: None,
    });
    edits.push(Edit::AddExit {
        from: Target::New(1),
        on: On::Press,
        keys: Some(added.to_string()),
        ms: None,
        to: Target::Circle(REST),
        steps: ends.steps.clone(),
        like: Some(ends.id.clone()),
    });
    edit_layer(&mut settings, layer, &Edit::Several { edits }, platform).expect("the changes");
    settle(&mut settings, platform, None);
    assert!(
        !lossless(super::layer(&settings, layer).workflow.as_ref().unwrap()),
        "{platform:?}: the lists can't say it"
    );
    settings
}

/// What a test goes through: its name, the system it was changed on, the
/// layer changed, and the settings.
type Change = (String, KeyPlatform, &'static str, AppSettings);

/// The changed workflows the tests go through: on every system, in the
/// defaults and in a profile, with keys every library takes and with keys
/// only handy-keys does; made once for all of them.
fn every_change() -> Vec<Change> {
    static CASES: std::sync::OnceLock<Vec<Change>> = std::sync::OnceLock::new();
    let cases = CASES.get_or_init(|| {
        let mut cases = Vec::new();
        for platform in SYSTEMS {
            for layer in LAYERS {
                for (end_keys, added) in [("ctrl+f10", "ctrl+f11"), ("fn+f10", "ctrl_left+f11")] {
                    cases.push((
                        format!("{platform:?}, {layer}, {end_keys}"),
                        platform,
                        layer,
                        changed(platform, layer, end_keys, added),
                    ));
                }
            }
        }
        cases
    });
    cases.clone()
}

fn text(settings: &AppSettings, layer: &str) -> String {
    super::layer(settings, layer).workflow.unwrap().to_string()
}

#[test]
fn a_changed_workflow_runs_as_it_is_with_every_library_and_on_every_system() {
    let mut other = Vec::new();
    for (what, _, layer, settings) in every_change() {
        let values = super::layer(&settings, layer);
        let stored = body(&workflow_of(&values));
        for platform in SYSTEMS {
            for library in EVERY_LIBRARY {
                let (made, source) = runs(&values, settings.hold_threshold_ms, platform, library);
                if source != Source::Stored || made.workflow != stored {
                    other.push(format!("{what}: on {platform:?} with {library:?}"));
                }
                let kept =
                    crate::workflow::make(&values, settings.hold_threshold_ms, platform, library);
                assert!(kept.runs, "{what}: on {platform:?} with {library:?}");
            }
        }
    }
    assert_eq!(other, Vec::<String>::new(), "another workflow runs");
}

#[test]
fn a_switch_of_the_library_there_and_back_leaves_a_changed_workflow_byte_for_byte() {
    for (what, platform, layer, mut settings) in every_change() {
        let mut kept = settle(&mut settings, platform, None).kept;
        let before = text(&settings, layer);
        for there in [KeyboardImplementation::Tauri, KeyboardImplementation::None] {
            for library in [there, KeyboardImplementation::HandyKeys] {
                settings.keyboard_implementation = library;
                kept = settle_after_change(&mut settings, platform, Some(&kept)).kept;
                // And as the next start reads it.
                kept = settle(&mut settings, platform, Some(&kept)).kept;
                let values = super::layer(&settings, layer);
                let (made, source) = runs(&values, settings.hold_threshold_ms, platform, library);
                assert_eq!(source, Source::Stored, "{what}: with {library:?}");
                assert_eq!(made.workflow, body(&workflow_of(&values)), "{what}");
            }
            assert_eq!(text(&settings, layer), before, "{what}: {there:?} and back");
            assert_eq!(kept.layers[layer].earlier, None, "{what}: nothing replaced");
        }
    }
}

#[test]
fn settings_taken_to_another_system_and_back_keep_a_changed_workflow_byte_for_byte() {
    for (what, platform, layer, settings) in every_change() {
        let before = text(&settings, layer);
        for there in SYSTEMS.into_iter().filter(|there| *there != platform) {
            let stored = serde_json::to_value(&settings).unwrap();
            let elsewhere = crate::settings::loaded_for(&facts(there), stored);
            let values = super::layer(&elsewhere, layer);
            let library = elsewhere.keyboard_implementation;
            let (made, source) = runs(&values, elsewhere.hold_threshold_ms, there, library);
            assert_eq!(source, Source::Stored, "{what}: on {there:?}");
            assert_eq!(made.workflow, body(&workflow_of(&values)), "{what}");
            let stored = serde_json::to_value(&elsewhere).unwrap();
            let back = crate::settings::loaded_for(&facts(platform), stored);
            assert_eq!(text(&back, layer), before, "{what}: {there:?} and back");
        }
    }
}

/// A workflow changed by a build that didn't note its lists yet
/// (`from_lists.lists`) is known by its checksum alone, which names the
/// library and the system it was changed with.
#[test]
fn one_that_notes_no_lists_is_known_with_another_library_too() {
    for (what, platform, layer, mut settings) in every_change() {
        let strip = |stored: &mut Value| {
            let note = stored[FROM_LISTS].as_object_mut().unwrap();
            note.remove("lists").expect("noted by this build");
        };
        let values = if layer == DEFAULT_PROFILE_ID {
            settings.default_values.as_mut().unwrap()
        } else {
            &mut settings.profiles[0].values
        };
        strip(values.workflow.as_mut().unwrap());
        let before = text(&settings, layer);
        for library in [
            KeyboardImplementation::Tauri,
            KeyboardImplementation::HandyKeys,
        ] {
            let values = super::layer(&settings, layer);
            let (_, source) = runs(&values, settings.hold_threshold_ms, platform, library);
            assert_eq!(source, Source::Stored, "{what}: read with {library:?}");
            settings.keyboard_implementation = library;
            settle(&mut settings, platform, None);
        }
        assert_eq!(text(&settings, layer), before, "{what}: there and back");
        // Other lists: not theirs any more, whatever reads it.
        let mut values = super::layer(&settings, layer);
        values.end_keys[0].append_text.push('!');
        for library in EVERY_LIBRARY {
            let (_, source) = runs(&values, settings.hold_threshold_ms, platform, library);
            assert_eq!(source, Source::Lists, "{what}: other lists, {library:?}");
        }
    }
}

/// Lists changed since: with no library does the workflow they replaced run.
#[test]
fn a_changed_workflow_of_other_lists_runs_with_no_library() {
    for (what, _, layer, settings) in every_change() {
        let mut values = super::layer(&settings, layer);
        values.hold_keys.pop();
        for platform in SYSTEMS {
            for library in EVERY_LIBRARY {
                let (_, source) = runs(&values, settings.hold_threshold_ms, platform, library);
                assert_eq!(source, Source::Lists, "{what}: {platform:?} {library:?}");
            }
        }
    }
}

/// The page "Workflow" with no keyboard library draws the workflow the
/// person changed, every key of it grey.
#[test]
fn the_picture_without_a_keyboard_library_is_the_changed_workflow() {
    use crate::profile_layers::Scope;
    for (what, platform, layer, mut settings) in every_change() {
        settings.keyboard_implementation = KeyboardImplementation::None;
        settle(&mut settings, platform, None);
        let scope = match layer {
            DEFAULT_PROFILE_ID => Scope::Defaults,
            id => Scope::Profile { id: id.to_string() },
        };
        let view = crate::workflow::view::view(&settings, &scope, platform, false).unwrap();
        let at_rest: Vec<&str> = view
            .diagram
            .transitions
            .iter()
            .filter(|one| one.from == 0)
            .map(|one| one.keys.as_str())
            .collect();
        assert!(!at_rest.contains(&"alt+d"), "{what}: {at_rest:?}");
        assert!(
            at_rest.iter().any(|keys| keys.contains("f11")),
            "{what}: {at_rest:?}"
        );
    }
}

/// The way through the settings file: the library switched and switched
/// back by two changes of the settings, with `workflows.json` beside them.
#[test]
fn through_the_settings_file_nothing_is_replaced_and_nothing_offered() {
    let platform = crate::settings::system_platform();
    for layer in LAYERS {
        let settings = changed(platform, layer, "fn+f10", "ctrl_left+f11");
        let memory = MemoryFile::holding(serde_json::to_value(&settings).unwrap());
        let before = text(&crate::settings::load(&memory), layer);
        for library in [
            KeyboardImplementation::Tauri,
            KeyboardImplementation::HandyKeys,
        ] {
            crate::settings::update(&memory, |settings| {
                settings.keyboard_implementation = library;
                Ok(())
            })
            .unwrap();
        }
        let settings = crate::settings::load(&memory);
        assert_eq!(text(&settings, layer), before);
        let kept = Kept::read(&memory.kept().unwrap()).unwrap();
        let offered = previous(&settings, Some(&kept), layer, platform);
        assert_eq!(offered, None, "{layer}");
    }
}

/// What a switch of the library takes from a changed workflow is told, key
/// by key, in the defaults and in a profile; nothing of a workflow the lists
/// make, whose keys go back to the factory's.
#[test]
fn the_keys_a_switch_of_the_library_takes_from_a_changed_workflow_are_told() {
    use crate::workflow::view::keys_lost;
    use KeyboardImplementation::{HandyKeys, None, Tauri};
    let platform = KeyPlatform::Macos;
    let with = |mut settings: AppSettings, library| {
        settings.keyboard_implementation = library;
        settle(&mut settings, platform, Option::None);
        settings
    };
    for layer in LAYERS {
        let settings = changed(platform, layer, "fn+f10", "ctrl_left+f11");
        let mut lost = keys_lost(&with(settings.clone(), Tauri), HandyKeys, platform);
        lost.sort();
        assert_eq!(lost, ["ctrl_left+f11", "fn+f10"], "{layer}");
        let back = keys_lost(&with(settings.clone(), HandyKeys), Tauri, platform);
        assert_eq!(back, Vec::<String>::new(), "{layer}: back");
        let none = keys_lost(&with(settings, None), HandyKeys, platform);
        assert_eq!(none, Vec::<String>::new(), "{layer}: no library");
        let settings = changed(platform, layer, "ctrl+f10", "ctrl+f11");
        let all_there = keys_lost(&with(settings, Tauri), HandyKeys, platform);
        assert_eq!(all_there, Vec::<String>::new(), "{layer}: all taken");
    }
    let mut unchanged = crate::settings::loaded_for(&facts(platform), json!({}));
    unchanged.start_keys[0].shortcut = "fn+space".to_string();
    let lost = keys_lost(&with(unchanged, Tauri), HandyKeys, platform);
    assert_eq!(lost, Vec::<String>::new(), "the lists' workflow");
}

/// Settings whose lists have a start shortcut (the factory's own) on keys
/// only handy-keys takes, `layer`'s workflow changed.
fn with_a_key_tauri_refuses(platform: KeyPlatform, layer: &str) -> AppSettings {
    let mut settings = changed(platform, layer, "fn+f10", "ctrl_left+f11");
    settings.start_keys[0].shortcut = "fn+space".to_string();
    // As a list written beside the workflow has it: noted as these lists.
    let _ = crate::profile_layers::route_flat(&mut settings);
    let hold = settings.hold_threshold_ms;
    let library = settings.keyboard_implementation;
    let values = super::layer(&settings, layer);
    let sha256 = changed_checksum(&values, hold, platform, library);
    let stored = changed_form(&workflow_of(&values), &sha256, &values);
    put_layer(&mut settings, layer, stored, true);
    settle(&mut settings, platform, None);
    assert!(!lossless(
        super::layer(&settings, layer).workflow.as_ref().unwrap()
    ));
    settings
}

/// DanyWhere resets a start or hold shortcut of the lists the new library
/// refuses, but never one whose change would reach a changed workflow, in
/// the defaults or in a profile whose lists follow them.
#[test]
fn no_reset_of_a_refused_key_reaches_a_changed_workflow() {
    let platform = crate::settings::system_platform();
    let takes = |keys: &str| KeyboardImplementation::Tauri.check_shortcut(keys).is_ok();
    for layer in LAYERS {
        let mut settings = with_a_key_tauri_refuses(platform, layer);
        let before = settings.clone();
        settings.keyboard_implementation = KeyboardImplementation::Tauri;
        let reset = crate::start_keys::reset_invalid_keys(&mut settings, takes);
        assert_eq!(reset, Vec::<String>::new(), "{layer}");
        assert_eq!(settings.start_keys, before.start_keys, "{layer}");
    }
    // With nothing changed the key goes back to the factory's, as ever.
    let mut settings = crate::settings::loaded_for(&facts(platform), json!({}));
    settings.start_keys[0].shortcut = "fn+space".to_string();
    let reset = crate::start_keys::reset_invalid_keys(&mut settings, takes);
    assert_eq!(reset.len(), 1);
    assert!(takes(&settings.start_keys[0].shortcut));
}

/// "Continue without Accessibility" switches the library too, and back
/// again leaves the workflow as it was.
#[test]
fn going_on_without_accessibility_and_back_leaves_a_changed_workflow_byte_for_byte() {
    let platform = crate::settings::system_platform();
    for layer in LAYERS {
        let settings = with_a_key_tauri_refuses(platform, layer);
        let memory = MemoryFile::holding(serde_json::to_value(&settings).unwrap());
        let before = text(&crate::settings::load(&memory), layer);
        crate::settings::update(&memory, |settings| {
            crate::accessibility_choice::apply_no_accessibility_mode(settings);
            Ok(())
        })
        .unwrap();
        let without = crate::settings::load(&memory);
        let library = without.keyboard_implementation;
        assert_eq!(library, KeyboardImplementation::Tauri);
        let values = super::layer(&without, layer);
        let (_, source) = runs(&values, without.hold_threshold_ms, platform, library);
        assert_eq!(source, Source::Stored, "{layer}");
        crate::settings::update(&memory, |settings| {
            settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
            Ok(())
        })
        .unwrap();
        assert_eq!(text(&crate::settings::load(&memory), layer), before);
    }
}

/// What the page says of a changed workflow whose hold shortcut hands its
/// short press on where nothing can: a hint, naming that key, and none of
/// "any other key".
#[test]
fn a_key_nothing_hands_on_here_is_a_hint_beside_the_picture() {
    let settings = {
        let mut settings = changed(
            KeyPlatform::Macos,
            DEFAULT_PROFILE_ID,
            "ctrl+f10",
            "ctrl+f11",
        );
        settings.keyboard_implementation = KeyboardImplementation::Tauri;
        settle(&mut settings, KeyPlatform::Macos, None);
        settings
    };
    let scope = crate::profile_layers::Scope::Defaults;
    let view = crate::workflow::view::view(&settings, &scope, KeyPlatform::Macos, false).unwrap();
    let hints: Vec<_> = view
        .hints
        .iter()
        .filter(|hint| hint.code == "step-needs")
        .map(|hint| (hint.keys.as_deref(), hint.error))
        .collect();
    // The factory's own hold shortcut alone, whose keys are those of the
    // system the test runs on, and the one added.
    let starts = |keys: &str| settings.start_keys.iter().any(|one| one.shortcut == keys);
    let alone: Vec<_> = settings
        .hold_keys
        .iter()
        .map(|hold| hold.shortcut.as_str())
        .filter(|keys| !starts(keys))
        .map(|keys| (Some(keys), false))
        .collect();
    assert_eq!(alone.len(), 2, "{alone:?}");
    assert_eq!(hints, alone);
}

/// Changed on the page with another library, none among them, and on
/// another system: what the exits stand for stays noted, so the workflow
/// still runs where it was changed first, and a change is checked there as
/// it is at home.
#[test]
fn a_change_made_with_another_library_keeps_what_the_exits_stand_for() {
    use KeyboardImplementation::{HandyKeys, None as NoLibrary, Tauri};
    for (what, home, layer, settings) in every_change() {
        let before = workflow_of(&super::layer(&settings, layer));
        for (platform, library) in [
            (KeyPlatform::Macos, Tauri),
            (KeyPlatform::Windows, HandyKeys),
            (KeyPlatform::Linux, Tauri),
            (home, NoLibrary),
        ] {
            let what = format!("{what}: on {platform:?} with {library:?}");
            let mut there = settings.clone();
            there.keyboard_implementation = library;
            settle(&mut there, platform, None);
            let hold = Edit::SetHoldMs { ms: 700 };
            edit_layer(&mut there, layer, &hold, platform).expect("the hold time");
            // Steps no end carries out are refused as at home.
            let stops = |exit: &&crate::workflow::Exit| {
                crate::workflow::complete::testing::rests(&before.exits, exit.to)
                    && exit.on == On::Press
                    && exit
                        .steps
                        .iter()
                        .any(|step| step.action == Action::StopRecording)
            };
            let end = before.exits.iter().find(stops).expect("an end's box");
            let without_history = Edit::SetStepsOfEnd {
                exit: end.id.clone(),
                steps: vec![Step::of(Action::StopRecording), Step::of(Action::Insert)],
            };
            let refused = edit_layer(&mut there, layer, &without_history, platform);
            assert!(refused.is_err(), "{what}");
            there.keyboard_implementation = HandyKeys;
            settle(&mut there, home, None);
            let values = super::layer(&there, layer);
            let (made, source) = runs(&values, there.hold_threshold_ms, home, HandyKeys);
            assert_eq!(source, Source::Stored, "{what}");
            assert_eq!(made.workflow.hold_ms, 700, "{what}");
            assert_eq!(made.workflow.exits, body(&before).exits, "{what}");
        }
    }
}

/// With no keyboard library, a change of the lists a changed workflow can't
/// take is refused as it is with one, though the commands alone stay the same.
#[test]
fn lists_changed_without_a_library_never_replace_a_changed_workflow_either() {
    let platform = crate::settings::system_platform();
    for library in EVERY_LIBRARY {
        let mut settings = changed(platform, DEFAULT_PROFILE_ID, "ctrl+f10", "ctrl+f11");
        settings.keyboard_implementation = library;
        settle(&mut settings, platform, None);
        let mut next = settings.clone();
        next.hold_keys.retain(|hold| hold.id != "alone");
        assert!(!leaves_changed(&settings, &next, platform), "{library:?}");
        let replaced = replaced_by(&settings, platform, &[DEFAULT_PROFILE_ID], |settings| {
            settings.hold_keys.retain(|hold| hold.id != "alone");
            Ok(())
        });
        assert!(replaced.layers.is_empty(), "{library:?}");
        assert_eq!(replaced.blocked, [DEFAULT_PROFILE_ID], "{library:?}");
    }
}

/// An imported profile's changed workflow, or one the lists replaced, comes
/// back with another library as with its own, and runs with both; where that
/// library doesn't take one of its keys it is refused, and comes back with
/// its own.
#[test]
fn a_replaced_workflow_comes_back_with_another_library_that_takes_its_keys() {
    for (what, home, layer, mut settings) in every_change() {
        let mut kept = settle(&mut settings, home, None).kept;
        let was = workflow_of(&super::layer(&settings, layer));
        let takes_all = |library| {
            let pressed = was.exits.iter().filter(|exit| exit.on == On::Press);
            let mut keys = pressed.filter_map(|exit| exit.keys.as_deref());
            keys.all(|keys| {
                keys == crate::workflow::OTHER_KEY
                    || crate::workflow::registration::library_takes(keys, library)
            })
        };
        // Replaced by a value of the lists, and that taken back.
        let hold = settings.hold_keys.clone();
        settings.hold_keys.retain(|hold| hold.id != "alone");
        let _ = crate::profile_layers::route_flat(&mut settings);
        kept = settle_after_change(&mut settings, home, Some(&kept)).kept;
        settings.hold_keys = hold;
        let _ = crate::profile_layers::route_flat(&mut settings);
        kept = settle_after_change(&mut settings, home, Some(&kept)).kept;
        for library in EVERY_LIBRARY {
            let what = format!("{what}: brought back with {library:?}");
            let (mut settings, mut kept) = (settings.clone(), kept.clone());
            settings.keyboard_implementation = library;
            kept = settle_after_change(&mut settings, home, Some(&kept)).kept;
            if !takes_all(library) {
                let refused = bring_back(&mut settings, &kept, layer, home).unwrap_err();
                assert!(
                    refused.starts_with("previous-key-not-taken:"),
                    "{what}: {refused}"
                );
                settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
                kept = settle_after_change(&mut settings, home, Some(&kept)).kept;
            }
            bring_back(&mut settings, &kept, layer, home).expect(&what);
            kept = settle_after_change(&mut settings, home, Some(&kept)).kept;
            for library in [library, KeyboardImplementation::HandyKeys] {
                settings.keyboard_implementation = library;
                settle(&mut settings, home, Some(&kept));
                let values = super::layer(&settings, layer);
                let (made, source) = runs(&values, settings.hold_threshold_ms, home, library);
                assert_eq!(source, Source::Stored, "{what}, then {library:?}");
                assert_eq!(made.workflow.exits, body(&was).exits, "{what}");
            }
        }
    }
}

/// The commands from outside that end a secret recording (only handy-keys on
/// macOS records so) taken away with another library: what is left that
/// library's lists read too, and undo brings back the workflow before, which
/// they don't.
#[test]
fn undo_with_another_library_brings_back_the_commands_its_lists_don_t_have() {
    let platform = KeyPlatform::Macos;
    let commands_away = |settings: &mut AppSettings, layer: &str, name: &str| {
        let edits = workflow_of(&super::layer(settings, layer))
            .exits
            .iter()
            .filter(|exit| exit.on == On::Command && exit.keys.as_deref() == Some(name))
            .map(|exit| Edit::RemoveExit {
                exit: exit.id.clone(),
            })
            .collect();
        let edit = Edit::Several { edits };
        let done = edit_layer(settings, layer, &edit, platform).expect("the commands away");
        settle(settings, platform, None);
        done.undo.expect("its undo")
    };
    let exits =
        |settings: &AppSettings, layer: &str| workflow_of(&super::layer(settings, layer)).exits;
    for layer in LAYERS {
        let mut settings = changed(platform, layer, "ctrl+f10", "ctrl+f11");
        commands_away(&mut settings, layer, crate::workflow::TOGGLE);
        settings.keyboard_implementation = KeyboardImplementation::Tauri;
        settle(&mut settings, platform, None);
        let before = exits(&settings, layer);
        let undo = commands_away(&mut settings, layer, crate::workflow::TOGGLE_POST_PROCESS);
        let undone = edit_layer(&mut settings, layer, &undo, platform);
        assert_eq!(undone.err().map(|refused| refused.code), None, "{layer}");
        settle(&mut settings, platform, None);
        assert_eq!(exits(&settings, layer), before, "{layer}");
    }
}

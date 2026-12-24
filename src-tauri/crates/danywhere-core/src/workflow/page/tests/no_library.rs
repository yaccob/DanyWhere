//! A command from outside changed while Keyboard Implementation is on None,
//! where only the commands start and finish a recording: once a keyboard
//! library is chosen again, every key is there as before.

use std::collections::BTreeSet;

use super::*;
use crate::settings::KeyboardImplementation;
use crate::workflow::registration::heard;
use crate::workflow::stored::{followed, runs, settle};

const PROFILE: &str = "profile_1795300000001";
const TOGGLE: &str = "toggle";

fn settings_of(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    let facts = crate::settings::SystemFacts {
        platform: Some(platform),
        ..Default::default()
    };
    let mut settings = crate::settings::loaded_for(&facts, json!({}));
    settings.keyboard_implementation = library;
    let own = crate::profiles::profile_for_test(&settings, PROFILE, "Work", |_| {});
    settings.profiles.push(own);
    settle(&mut settings, platform, None);
    settings
}

/// The settings with another keyboard library, as a switch of it stores them.
fn switched(
    mut settings: AppSettings,
    library: KeyboardImplementation,
    platform: KeyPlatform,
) -> AppSettings {
    settings.keyboard_implementation = library;
    settle(&mut settings, platform, None);
    settings
}

fn values(settings: &AppSettings, scope: &Scope) -> ProfileValues {
    followed(settings, values_of(settings, scope).unwrap())
}

/// The keys DanyWhere hears, at rest and in a recording.
fn keys(
    settings: &AppSettings,
    scope: &Scope,
    platform: KeyPlatform,
) -> (BTreeSet<String>, BTreeSet<String>) {
    let library = settings.keyboard_implementation;
    let values = values(settings, scope);
    let (made, _) = runs(&values, settings.hold_threshold_ms, platform, library);
    let heard = heard(&values, &made, platform, library);
    let of = |rest: bool| {
        let exits = made.workflow.exits.iter();
        exits
            .filter(|exit| heard.contains(&exit.id) && (exit.from == 0) == rest)
            .filter_map(|exit| exit.keys.clone())
            .collect()
    };
    (of(true), of(false))
}

/// Every change of a command the page offers, by its name.
fn changes(page: &WorkflowEditing) -> Vec<(&'static str, Value)> {
    let commands = || page.exits.iter().filter(|exit| exit.on == "command");
    let start = commands()
        .find(|exit| exit.from == 0 && exit.keys.as_deref() == Some(TOGGLE))
        .expect("the command at rest");
    let other = commands()
        .find(|exit| exit.from == 0 && exit.keys.as_deref() != Some(TOGGLE))
        .expect("the other one");
    vec![
        ("removed", json!({ "op": "remove_exit", "exit": other.id })),
        (
            "every one of its name removed",
            json!({ "op": "several", "edits": commands()
                .filter(|exit| exit.keys == other.keys)
                .map(|exit| json!({ "op": "remove_exit", "exit": exit.id }))
                .collect::<Vec<_>>() }),
        ),
        (
            "one put in the other's place",
            json!({ "op": "several", "edits": [
                { "op": "remove_exit", "exit": start.id },
                { "op": "set_event", "exit": other.id, "on": "command", "keys": TOGGLE },
            ] }),
        ),
    ]
}

#[test]
fn a_command_changed_without_a_keyboard_library_leaves_every_key_for_later() {
    use KeyboardImplementation::{HandyKeys, None, Tauri};
    let mut wrong = Vec::new();
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        for library in [HandyKeys, Tauri] {
            for scope in [
                Scope::Defaults,
                Scope::Profile {
                    id: PROFILE.to_string(),
                },
            ] {
                let settings = settings_of(platform, library);
                let before = keys(&settings, &scope, platform);
                assert!(!before.0.is_empty(), "{platform:?} {library:?}");
                let without = switched(settings, None, platform);
                assert_eq!(keys(&without, &scope, platform), Default::default());
                let page = editing(&without, &scope, platform).unwrap();
                for (name, change) in changes(&page) {
                    let mut changed = without.clone();
                    let what = format!("{platform:?} {library:?} {scope:?}: {name}");
                    if let Err(code) = edit(&mut changed, &scope, &change, platform) {
                        wrong.push(format!("{what}: refused {code}"));
                        continue;
                    }
                    settle(&mut changed, platform, Option::None);
                    let page = editing(&changed, &scope, platform).unwrap();
                    assert!(page.changed && page.runs, "{what}: the change holds");
                    let again = switched(changed, library, platform);
                    let after = keys(&again, &scope, platform);
                    if after != before {
                        wrong.push(format!("{what}: {before:?} became {after:?}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

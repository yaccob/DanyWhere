//! What a press is, read from the workflow (`workflow::roles`).

use super::super::from_lists::Origin;
use super::super::kept::make;
use super::super::roles::{all, roles, roles_of};
use super::super::{On, REST};
use crate::append_text::KeyPlatform;
use crate::end_keys::EndChoice;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, KeyboardImplementation, SystemFacts};
use crate::start_keys::Roles;

fn factory_settings(platform: KeyPlatform) -> AppSettings {
    let facts = SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    };
    crate::settings::get_default_settings_for(&facts)
}

/// The binding of the factory's first start shortcut.
fn first_start(values: &ProfileValues) -> String {
    crate::start_keys::start_binding_id(&values.start_keys[0].id)
}

/// The factory's keys, on each system with both libraries: what a press of
/// the start combination is in the workflow is what the lists say.
#[test]
fn the_factory_s_start_key_is_what_the_lists_say() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let settings = factory_settings(platform);
        let values = ProfileValues::from_settings(&settings);
        for library in [
            KeyboardImplementation::HandyKeys,
            KeyboardImplementation::Tauri,
        ] {
            let made = super::super::from_lists(&values, 500, platform, library);
            let binding = first_start(&values);
            let lists = crate::start_keys::roles_in(&settings, &binding);
            assert!(lists.start.is_some(), "{platform:?}");
            assert_eq!(roles_of(&made, &binding), lists, "{platform:?} {library:?}");
            // Worked out with the workflow, looked up at the press.
            let kept = make(&values, 500, platform, library);
            assert!(kept.runs);
            assert_eq!(roles(&kept, &settings, &binding), lists);
        }
    }
}

/// A start shortcut alone starts, a hold shortcut alone holds, and the
/// two on one combination do both.
#[test]
fn a_start_key_starts_a_hold_key_holds() {
    let settings = factory_settings(KeyPlatform::Macos);
    let mut values = ProfileValues::from_settings(&settings);
    let start = first_start(&values);
    let hold = crate::start_keys::hold_binding_id(&values.hold_keys[0].id);
    let hold_id = values.hold_keys[0].id.clone();
    let both = |values: &ProfileValues, id: &str| {
        let made = super::super::from_lists(
            values,
            500,
            KeyPlatform::Macos,
            KeyboardImplementation::HandyKeys,
        );
        roles_of(&made, id)
    };
    let together = both(&values, &start);
    assert!(together.start.is_some());
    assert_eq!(together.hold.as_deref(), Some(hold_id.as_str()));

    values.start_keys[0].shortcut = "f19".to_string();
    let alone = both(&values, &hold);
    assert_eq!(alone.start, None);
    assert_eq!(alone.hold.as_deref(), Some(hold_id.as_str()));
    let started = both(&values, &start);
    assert!(started.start.is_some());
    assert_eq!(started.hold, None);
}

/// A binding no exit at rest starts under is nothing (the profile changed
/// since it was registered).
#[test]
fn a_binding_nothing_starts_under_is_nothing() {
    let settings = factory_settings(KeyPlatform::Macos);
    let values = ProfileValues::from_settings(&settings);
    let made = super::super::from_lists(
        &values,
        500,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    assert_eq!(roles_of(&made, "start_key:gone"), Roles::default());
}

/// The workflow decides, not the lists: where its exit for a press of the
/// start combination in a recording stands for another end, that press is
/// that end, and where it stands for none, the press ends nothing.
#[test]
fn a_press_in_a_recording_is_what_the_workflow_s_exit_stands_for() {
    let settings = factory_settings(KeyPlatform::Macos);
    let values = ProfileValues::from_settings(&settings);
    let binding = first_start(&values);
    let combo = values.start_keys[0].shortcut.clone();
    let mut kept = make(
        &values,
        500,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    assert!(kept.runs);
    let pressing: Vec<String> = kept
        .made
        .workflow
        .exits
        .iter()
        .filter(|exit| {
            exit.from != REST
                && exit.on == On::Press
                && exit
                    .keys
                    .as_deref()
                    .is_some_and(|keys| crate::key_sides::identical_press(keys, &combo))
                && matches!(
                    kept.made.origins.get(&exit.id),
                    Some(Origin::Ends(EndChoice::Key(_)))
                )
        })
        .map(|exit| exit.id.clone())
        .collect();
    assert!(!pressing.is_empty());
    let lists = crate::start_keys::roles_in(&settings, &binding);
    assert!(lists.end.is_some());

    for id in &pressing {
        kept.made.origins.insert(
            id.clone(),
            Origin::Ends(EndChoice::Key("end_from_the_workflow".to_string())),
        );
    }
    kept.roles = all(&kept.made);
    assert_eq!(
        roles(&kept, &settings, &binding).end.as_deref(),
        Some("end_from_the_workflow")
    );

    kept.made
        .workflow
        .exits
        .retain(|exit| !pressing.contains(&exit.id));
    kept.roles = all(&kept.made);
    assert_eq!(roles(&kept, &settings, &binding).end, None);
}

/// A workflow with an error doesn't run: a press is what the lists say,
/// never nothing.
#[test]
fn a_workflow_with_an_error_leaves_a_press_to_the_lists() {
    let settings = factory_settings(KeyPlatform::Macos);
    let values = ProfileValues::from_settings(&settings);
    let binding = first_start(&values);
    let mut kept = make(
        &values,
        500,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    kept.runs = false;
    kept.made.workflow.exits.clear();
    kept.made.origins.clear();
    kept.roles.clear();
    let lists = crate::start_keys::roles_in(&settings, &binding);
    assert!(lists.start.is_some());
    assert_eq!(roles(&kept, &settings, &binding), lists);
}

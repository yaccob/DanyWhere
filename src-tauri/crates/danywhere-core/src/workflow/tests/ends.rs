//! How a tapped start key's recording ends, read from the workflow
//! (`ends::when_tapped`), and every end a recording can take
//! (`ends::ends_taken`).

use super::super::ends::{ends_taken, when_tapped, Said, TakenEnd};
use super::super::{from_lists, registration};
use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::{KeyboardImplementation, SystemFacts};

fn factory(platform: KeyPlatform) -> ProfileValues {
    let facts = SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    };
    ProfileValues::from_settings(&crate::settings::get_default_settings_for(&facts))
}

/// A start shortcut with no hold shortcut on its combination: its release
/// takes no exit and the recording runs on, so its next tap ends it.
#[test]
fn a_start_key_alone_is_ended_by_its_next_tap() {
    for library in [
        KeyboardImplementation::HandyKeys,
        KeyboardImplementation::Tauri,
    ] {
        let mut values = factory(KeyPlatform::Macos);
        values.hold_keys.clear();
        let made = from_lists(&values, 500, KeyPlatform::Macos, library);
        let combo = values.start_keys[0].shortcut.clone();
        let end = when_tapped(&made.workflow, &combo);
        assert!(end.is_some(), "{library:?}: {combo}'s next tap ends it");
    }
}

/// A combination that begins nothing gives nothing.
#[test]
fn a_key_that_starts_nothing_gives_nothing() {
    let values = factory(KeyPlatform::Macos);
    let made = from_lists(
        &values,
        500,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    assert!(when_tapped(&made.workflow, "f20").is_none());
}

/// Every way out of a recording, as [`ends_taken`] reaches them: at a key
/// and at a command, before and after a spoken instruction.
#[test]
fn the_ends_taken_are_those_a_recording_reaches_here() {
    let values = factory(KeyPlatform::Macos);
    let made = from_lists(
        &values,
        500,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    let heard = registration::heard(
        &values,
        &made,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    let ends = ends_taken(&made, &heard);
    let keys = |said: Option<Said>| {
        ends.iter()
            .filter(|end| end.said == said && !end.by_command())
            .count()
    };
    assert!(keys(None) > 0);
    assert!(keys(Some(Said::AfterDictation)) > 0);
    assert_eq!(keys(Some(Said::Alone)), 0);
    assert!(ends.iter().any(TakenEnd::by_command));

    // Without a keyboard library only the commands are left.
    let none = KeyboardImplementation::None;
    let made = from_lists(&values, 500, KeyPlatform::Macos, none);
    let heard = registration::heard(&values, &made, KeyPlatform::Macos, none);
    let ends = ends_taken(&made, &heard);
    assert!(!ends.is_empty());
    assert!(ends.iter().all(TakenEnd::by_command));
}

/// Linux registers no key of a recording's own, so an instruction shortcut
/// that isn't a start or hold shortcut's combination cuts nothing there.
#[test]
fn a_key_the_system_doesnt_register_leads_to_no_end() {
    let mut values = factory(KeyPlatform::Linux);
    values.instruction_keys[0].shortcut = "tab".to_string();
    let said = |platform: KeyPlatform| {
        let library = KeyboardImplementation::HandyKeys;
        let made = from_lists(&values, 500, platform, library);
        let heard = registration::heard(&values, &made, platform, library);
        ends_taken(&made, &heard)
            .iter()
            .any(|end| end.said.is_some())
    };
    assert!(!said(KeyPlatform::Linux));
    assert!(said(KeyPlatform::Macos));
}

/// A template's key that starts the spoken instruction at rest: its ends
/// are those of an instruction alone. On the running system and on Linux:
/// applying a template checks its keys for the running one, and only Linux'
/// lists pass on each.
#[test]
fn an_instruction_from_rest_is_told_from_one_after_a_dictation() {
    let library = KeyboardImplementation::HandyKeys;
    for platform in [crate::settings::system_platform(), KeyPlatform::Linux] {
        let mut settings = crate::settings::get_default_settings_for(&SystemFacts {
            platform: Some(platform),
            ..SystemFacts::default()
        });
        settings.keyboard_implementation = library;
        settings.default_values = Some(ProfileValues::from_settings(&settings));
        crate::workflow::stored::settle(&mut settings, platform, None);
        crate::workflow::page::apply_template(
            &mut settings,
            &crate::profile_layers::Scope::Defaults,
            crate::workflow::templates::Template::OneKeyAsSpoken,
            platform,
        )
        .unwrap();
        let kept = crate::workflow::make(
            settings.default_values.as_ref().unwrap(),
            settings.hold_threshold_ms,
            platform,
            library,
        );
        let heard = registration::heard(&kept.values, &kept.made, platform, library);
        let ends = ends_taken(&kept.made, &heard);
        for said in [None, Some(Said::AfterDictation), Some(Said::Alone)] {
            assert!(
                ends.iter().any(|end| end.said == said),
                "{platform:?} {said:?}"
            );
        }
    }
}

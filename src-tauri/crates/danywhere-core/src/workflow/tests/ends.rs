//! How a tapped start key's recording ends, read from the workflow
//! (`ends::when_tapped`).

use super::super::ends::when_tapped;
use super::super::from_lists;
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

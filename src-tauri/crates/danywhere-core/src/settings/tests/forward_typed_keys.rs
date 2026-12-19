//! "Forward typed keys" (`forward_typed_keys`, `crate::typed_keys`) is on
//! out of the box, and an installation from before is switched on once, at
//! its first start of a version that knows it on: the settings' schema 5 is
//! the note that this happened, written in the same write as the switch, and
//! from then on DanyWhere never changes the value by itself again.

use super::super::testing::MemoryFile;
use super::super::*;
use crate::typed_keys::{applies, availability, Availability};

const PLATFORMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];

fn facts_on(platform: KeyPlatform) -> SystemFacts {
    SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    }
}

/// A store as a version from before wrote it: schema `schema`, and the
/// setting as `forward` says (`None`: a version from before 0.9.10, which
/// didn't have it).
fn store_before(schema: u32, forward: Option<bool>) -> serde_json::Value {
    let mut stored = serde_json::to_value(get_default_settings()).unwrap();
    let map = stored.as_object_mut().unwrap();
    map.insert("settings_schema_version".into(), schema.into());
    match forward {
        Some(on) => map.insert("forward_typed_keys".into(), on.into()),
        None => map.remove("forward_typed_keys"),
    };
    stored
}

/// The next start of the store `file` holds, as the app's start reads it.
fn start(file: &MemoryFile) -> AppSettings {
    load(file)
}

#[test]
fn a_new_installation_has_it_on_on_every_system() {
    for platform in PLATFORMS {
        let facts = facts_on(platform);
        let settings = get_default_settings_for(&facts);
        assert!(
            settings.forward_typed_keys,
            "{platform:?}: on out of the box"
        );
        assert_eq!(
            settings.settings_schema_version, CURRENT_SETTINGS_SCHEMA_VERSION,
            "{platform:?}: a new installation carries the note at once"
        );
        let (first_start, _) = migrations::loaded_with(&facts, None);
        assert!(first_start.forward_typed_keys, "{platform:?}: first start");
    }
    // The next start of a new installation changes nothing.
    let file = MemoryFile::default();
    let first = start(&file);
    assert!(first.forward_typed_keys);
    let writes = file.writes();
    assert!(start(&file).forward_typed_keys);
    assert_eq!(file.writes(), writes, "a second start writes nothing");
}

#[test]
fn an_update_from_any_older_version_switches_it_on_exactly_once() {
    // From before 0.9.10 (no key, schema 3 or 4), and from 0.9.10 to 0.11.x
    // with it left off, straight to this version.
    for (schema, forward) in [(3, None), (4, None), (4, Some(false))] {
        let file = MemoryFile::holding(store_before(schema, forward));
        let settings = start(&file);
        assert!(
            settings.forward_typed_keys,
            "schema {schema}, {forward:?}: switched on"
        );
        assert_eq!(file.writes(), 1, "switch and note go in one write");
        let stored = file.stored().unwrap();
        assert_eq!(stored["forward_typed_keys"], true);
        assert_eq!(
            stored["settings_schema_version"], CURRENT_SETTINGS_SCHEMA_VERSION,
            "the note is in the same write"
        );
        // Every later start leaves it.
        assert!(start(&file).forward_typed_keys);
        assert!(start(&file).forward_typed_keys);
        assert_eq!(file.writes(), 1, "switched exactly once");
    }
}

#[test]
fn switched_off_after_the_update_it_stays_off_through_further_updates() {
    let file = MemoryFile::holding(store_before(4, Some(false)));
    assert!(start(&file).forward_typed_keys);
    // The person switches it off.
    let mut stored = file.stored().unwrap();
    stored["forward_typed_keys"] = false.into();
    let file = MemoryFile::holding(stored);
    // The next start, and the start of a version after it, which reads the
    // same store again.
    for _ in 0..2 {
        assert!(!start(&file).forward_typed_keys, "stays off");
    }
    assert_eq!(file.writes(), 0, "nothing to change");
}

#[test]
fn switched_on_by_the_person_before_it_stays_on_and_gets_the_note() {
    let file = MemoryFile::holding(store_before(4, Some(true)));
    let settings = start(&file);
    assert!(settings.forward_typed_keys);
    let stored = file.stored().unwrap();
    assert_eq!(stored["forward_typed_keys"], true);
    assert_eq!(
        stored["settings_schema_version"],
        CURRENT_SETTINGS_SCHEMA_VERSION
    );
}

/// An older version writes the store again with the fields it knows: the
/// schema number it doesn't lower (its migrations only raise one below
/// theirs), and a version from before 0.9.10 drops the setting itself.
/// Back on this version, a choice made here stays.
#[test]
fn a_return_to_an_older_version_and_forward_again_keeps_the_choice() {
    let file = MemoryFile::holding(store_before(4, Some(false)));
    start(&file);
    let mut stored = file.stored().unwrap();
    stored["forward_typed_keys"] = false.into();
    // 0.9.10 to 0.11.x: knows the setting, keeps schema 5.
    let as_0_11 = stored.clone();
    // Before 0.9.10: doesn't know it, keeps schema 5.
    let mut as_0_9_8 = stored.clone();
    as_0_9_8
        .as_object_mut()
        .unwrap()
        .remove("forward_typed_keys");
    for (older, written) in [("0.11", as_0_11), ("0.9.8", as_0_9_8)] {
        let file = MemoryFile::holding(written);
        assert!(
            !start(&file).forward_typed_keys,
            "{older}: the person's off stays"
        );
        assert!(
            !start(&file).forward_typed_keys,
            "{older}: the next start too"
        );
    }
}

/// A profile's file and the reset of a profile carry no application
/// setting: neither the value nor the note changes, at once or at the next
/// start.
#[test]
fn a_profile_imported_or_reset_leaves_the_choice_made_here() {
    let file = MemoryFile::holding(store_before(4, None));
    start(&file);
    let mut stored = file.stored().unwrap();
    stored["forward_typed_keys"] = false.into();
    let mut settings: AppSettings = serde_json::from_value(stored).unwrap();

    // A profile exported by a version from before, imported here.
    let mut before = get_default_settings();
    before.forward_typed_keys = true;
    crate::profiles::ensure_profiles(&mut before);
    let text =
        crate::profile_transfer::export_text(&before, crate::profiles::DEFAULT_PROFILE_ID, None)
            .expect("export");
    let (profile, key) = crate::profile_transfer::read_import(&text, None).expect("import");
    let imported = crate::profile_transfer::apply_import(
        &mut settings,
        profile,
        key,
        crate::profile_transfer::KeyConflictChoice::Keep,
        "Default",
        1_795_300_000_000,
    );
    let id = imported.profile.expect("a profile came in").id;
    assert!(!settings.forward_typed_keys, "import");

    crate::profile_layers::reset_profile(&mut settings, &id).expect("reset");
    assert!(!settings.forward_typed_keys, "reset");
    assert_eq!(
        settings.settings_schema_version,
        CURRENT_SETTINGS_SCHEMA_VERSION
    );

    let file = MemoryFile::holding(serde_json::to_value(&settings).unwrap());
    assert!(!start(&file).forward_typed_keys, "the next start");
}

/// Where the setting is greyed out (Windows so far), the update switches
/// the value all the same; it acts once the setting exists there, without
/// a second switch.
#[test]
fn where_it_is_greyed_out_the_value_is_switched_and_acts_once_it_exists() {
    let platform = KeyPlatform::Windows;
    let facts = facts_on(platform);
    let (settings, _) = migrations::loaded_with(&facts, Some(store_before(4, Some(false))));
    assert!(settings.forward_typed_keys, "{platform:?}: switched");
    assert_eq!(
        availability(platform, settings.keyboard_implementation, false),
        Availability::NotYetOnThisSystem
    );
    assert!(!applies(&settings, platform), "{platform:?}: no effect yet");
    // A later version where it exists reads the same store: no second
    // switch, and the value acts.
    let again = serde_json::to_value(&settings).unwrap();
    let (later, changed) = migrations::loaded_with(&facts, Some(again));
    assert!(later.forward_typed_keys);
    assert!(!changed, "{platform:?}: nothing switched again");
}

/// Windows: the update switches it on there too, and it acts once Windows
/// is among the systems it acts on (`typed_keys::ACTS_ON`), with handy-keys;
/// not yet.
#[test]
fn on_windows_the_switched_value_waits_until_it_acts_there() {
    let facts = facts_on(KeyPlatform::Windows);
    let (settings, _) = migrations::loaded_with(&facts, Some(store_before(4, Some(false))));
    assert!(settings.forward_typed_keys, "switched");
    let acts = crate::typed_keys::ACTS_ON.contains(&KeyPlatform::Windows)
        && settings.keyboard_implementation == crate::settings::KeyboardImplementation::HandyKeys;
    assert!(!acts, "not yet on Windows");
    assert_eq!(applies(&settings, KeyPlatform::Windows), acts);
}

/// On Linux it exists with handy-keys: the update switches it, and it acts
/// there as on a Mac.
#[test]
fn on_linux_the_update_switches_it_and_it_acts_with_handy_keys() {
    let facts = facts_on(KeyPlatform::Linux);
    let (mut settings, _) = migrations::loaded_with(&facts, Some(store_before(4, Some(false))));
    assert!(settings.forward_typed_keys);
    settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    assert!(applies(&settings, KeyPlatform::Linux));
    settings.keyboard_implementation = KeyboardImplementation::Tauri;
    assert!(!applies(&settings, KeyPlatform::Linux));
}

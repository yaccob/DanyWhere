//! DanyWhere: each layer's shortcuts when the store is read, as it is at
//! the app's start ([`loaded`]), shown on the cancel shortcut and others of
//! `bindings`.
//!
//! A shortcut is stored in more than one place: the flat values are those
//! of what is in use, and a profile's values hold a copy of every default
//! the profile follows (`profile_layers`). A read that finds two places
//! apart takes it for a change and sends it where the value comes from. So
//! a shortcut written by hand into one place alone moves, or goes back, by
//! what the profiles hold as their own.

use std::collections::HashMap;

use super::super::{loaded, ShortcutBinding};

/// The place of the flat values in a store, for [`write_shortcut`].
const FLAT: &str = "";
/// The place of the defaults.
const DEFAULTS: &str = "/default_values";
/// The places of the two profiles' values.
const PRIVAT: &str = "/profiles/0/values";
const ARBEIT: &str = "/profiles/1/values";

/// A store as the app wrote it: the defaults in use and two profiles,
/// "privat" and "arbeit", that follow them in everything.
fn stored_with_two_profiles() -> serde_json::Value {
    let (mut settings, _) = loaded(None);
    for (id, name) in [("privat", "Privat"), ("arbeit", "Arbeit")] {
        let profile = crate::profiles::profile_for_test(&settings, id, name, |_| {});
        settings.profiles.push(profile);
    }
    serde_json::to_value(&settings).expect("serializes")
}

/// Writes `combination` as shortcut `id` into one place of `stored` by
/// hand, as an editor of the file would.
fn write_shortcut(stored: &mut serde_json::Value, place: &str, id: &str, combination: &str) {
    let pointer = format!("{place}/bindings/{id}/current_binding");
    *stored.pointer_mut(&pointer).expect("a stored shortcut") = serde_json::json!(combination);
}

/// Marks the shortcuts `ids` as the own ones of the profile at `index`.
fn mark_own(stored: &mut serde_json::Value, index: usize, ids: &[&str]) {
    stored["profiles"][index]["own_entries"] =
        serde_json::json!({ "bindings": { "own": ids, "off": [] } });
}

/// The key combination a new installation has for shortcut `id`.
fn factory(stored: &serde_json::Value, id: &str) -> String {
    stored["bindings"][id]["current_binding"]
        .as_str()
        .expect("a combination")
        .to_string()
}

/// The key combination of shortcut `id` in `bindings`.
fn combination<'a>(bindings: &'a HashMap<String, ShortcutBinding>, id: &str) -> &'a str {
    &bindings[id].current_binding
}

/// A profile keeps the shortcuts it holds as its own when the store is
/// read, the cancel shortcut like any other, while the flat values, the
/// defaults and the other profile keep theirs; a second read finds nothing
/// to change.
#[test]
fn a_profiles_own_shortcuts_stay_when_the_store_is_read() {
    let mut stored = stored_with_two_profiles();
    let factory_copy = factory(&stored, "copy_last_transcript");
    write_shortcut(&mut stored, PRIVAT, "cancel", "ctrl+shift+f9");
    write_shortcut(&mut stored, PRIVAT, "copy_last_transcript", "ctrl+shift+f8");
    mark_own(&mut stored, 0, &["cancel", "copy_last_transcript"]);

    let (read, _) = loaded(Some(stored));
    let privat = &read.profiles[0].values.bindings;
    assert_eq!(combination(privat, "cancel"), "ctrl+shift+f9");
    assert_eq!(combination(privat, "copy_last_transcript"), "ctrl+shift+f8");
    let defaults = crate::profiles::default_values(&read);
    for (layer, bindings) in [
        ("the flat values", &read.bindings),
        ("the defaults", &defaults.bindings),
        (
            "the profile that follows",
            &read.profiles[1].values.bindings,
        ),
    ] {
        assert_eq!(combination(bindings, "cancel"), "escape", "{layer}");
        assert_eq!(
            combination(bindings, "copy_last_transcript"),
            factory_copy,
            "{layer}"
        );
    }

    let written = serde_json::to_value(&read).expect("serializes");
    let (again, changed) = loaded(Some(written.clone()));
    assert!(!changed, "a second read");
    assert_eq!(serde_json::to_value(&again).expect("serializes"), written);
}

/// A shortcut every layer follows, written into the flat values alone
/// while the defaults are in use, is a change of the default: the read
/// writes it into the defaults and into every profile that follows them. A
/// profile that holds the shortcut as its own keeps its own.
#[test]
fn a_followed_shortcut_in_the_flat_values_alone_reaches_every_layer_that_follows() {
    let mut stored = stored_with_two_profiles();
    write_shortcut(&mut stored, PRIVAT, "cancel", "ctrl+shift+f9");
    mark_own(&mut stored, 0, &["cancel"]);
    write_shortcut(&mut stored, FLAT, "cancel", "ctrl+shift+f7");
    write_shortcut(&mut stored, FLAT, "paste_last_transcript", "ctrl+shift+f6");

    let (read, changed) = loaded(Some(stored));
    assert!(changed, "the read sends the flat values on");
    let defaults = crate::profiles::default_values(&read);
    for (layer, bindings) in [
        ("the flat values", &read.bindings),
        ("the defaults", &defaults.bindings),
        (
            "the profile that follows",
            &read.profiles[1].values.bindings,
        ),
    ] {
        assert_eq!(combination(bindings, "cancel"), "ctrl+shift+f7", "{layer}");
        assert_eq!(
            combination(bindings, "paste_last_transcript"),
            "ctrl+shift+f6",
            "{layer}"
        );
    }
    let privat = &read.profiles[0].values.bindings;
    assert_eq!(combination(privat, "cancel"), "ctrl+shift+f9", "its own");
    assert_eq!(
        combination(privat, "paste_last_transcript"),
        "ctrl+shift+f6",
        "the one it follows"
    );
}

/// The same while a profile is in use, whose values the flat ones are: a
/// shortcut that profile follows goes to the defaults and on to the other
/// profile, and one it holds as its own stays its own alone.
#[test]
fn with_a_profile_in_use_a_flat_shortcut_goes_where_its_value_comes_from() {
    let mut stored = stored_with_two_profiles();
    let factory_copy = factory(&stored, "copy_last_transcript");
    // "arbeit" in use with a copy shortcut of its own, as the app stores
    // it: in the profile's values and in the flat ones.
    stored["active_profile_id"] = serde_json::json!("arbeit");
    write_shortcut(&mut stored, ARBEIT, "copy_last_transcript", "ctrl+shift+f8");
    write_shortcut(&mut stored, FLAT, "copy_last_transcript", "ctrl+shift+f8");
    mark_own(&mut stored, 1, &["copy_last_transcript"]);
    // Then both written by hand into the flat values alone.
    write_shortcut(&mut stored, FLAT, "cancel", "ctrl+shift+f7");
    write_shortcut(&mut stored, FLAT, "copy_last_transcript", "ctrl+shift+f5");

    let (read, _) = loaded(Some(stored));
    assert_eq!(read.active_profile_id, "arbeit");
    let defaults = crate::profiles::default_values(&read);
    let privat = &read.profiles[0].values.bindings;
    let arbeit = &read.profiles[1].values.bindings;
    for (layer, bindings) in [
        ("the flat values", &read.bindings),
        ("the defaults", &defaults.bindings),
        ("the other profile", privat),
        ("the profile in use", arbeit),
    ] {
        assert_eq!(combination(bindings, "cancel"), "ctrl+shift+f7", "{layer}");
    }
    for (layer, bindings) in [
        ("the flat values", &read.bindings),
        ("the profile in use", arbeit),
    ] {
        assert_eq!(
            combination(bindings, "copy_last_transcript"),
            "ctrl+shift+f5",
            "{layer}"
        );
    }
    for (layer, bindings) in [
        ("the defaults", &defaults.bindings),
        ("the other profile", privat),
    ] {
        assert_eq!(
            combination(bindings, "copy_last_transcript"),
            factory_copy,
            "{layer}"
        );
    }
}

/// A copy written by hand is no change. A shortcut a profile follows,
/// written into that profile's values without the mark that makes it its
/// own, goes back to the default; and one written into the defaults alone
/// while they are in use goes back to the flat value.
#[test]
fn a_shortcut_written_into_a_copy_alone_goes_back_when_the_store_is_read() {
    let mut stored = stored_with_two_profiles();
    write_shortcut(&mut stored, PRIVAT, "cancel", "ctrl+shift+f9");
    let (read, _) = loaded(Some(stored));
    assert_eq!(
        combination(&read.profiles[0].values.bindings, "cancel"),
        "escape",
        "a profile's copy without its mark"
    );

    let mut stored = stored_with_two_profiles();
    write_shortcut(&mut stored, DEFAULTS, "cancel", "ctrl+shift+f4");
    let (read, _) = loaded(Some(stored));
    let defaults = crate::profiles::default_values(&read);
    for (layer, bindings) in [
        ("the flat values", &read.bindings),
        ("the defaults", &defaults.bindings),
        ("a profile", &read.profiles[0].values.bindings),
        ("the other profile", &read.profiles[1].values.bindings),
    ] {
        assert_eq!(combination(bindings, "cancel"), "escape", "{layer}");
    }
}

//! Where "Add to Context" gets its factory combination: only on a
//! system that reads a selection on request
//! (`selection_request::reads_on_request`); elsewhere "Copy Last
//! Transcript" keeps it. Each case for macOS, Windows and Linux with the
//! answer yes and no.

use super::*;

/// Every system with either answer.
const SYSTEMS: [(KeyPlatform, bool); 6] = [
    (KeyPlatform::Macos, true),
    (KeyPlatform::Macos, false),
    (KeyPlatform::Windows, true),
    (KeyPlatform::Windows, false),
    (KeyPlatform::Linux, true),
    (KeyPlatform::Linux, false),
];

fn facts(platform: KeyPlatform, reads: bool) -> SystemFacts {
    SystemFacts {
        platform: Some(platform),
        selection_on_request: Some(reads),
        ..SystemFacts::default()
    }
}

/// The settings a start with `stored` reads where `facts` hold.
fn started(facts: &SystemFacts, stored: serde_json::Value) -> AppSettings {
    crate::settings::loaded_for(facts, stored)
}

fn copy_last_to(keys: &str) -> impl FnOnce(&mut ProfileValues) + '_ {
    move |values| {
        values
            .bindings
            .get_mut(COPY_LAST_BINDING)
            .unwrap()
            .current_binding = keys.to_string()
    }
}

/// The keys of "Copy Last Transcript", "Add to Context" and "Remove
/// Last Piece" in `s`.
fn three(s: &AppSettings) -> [String; 3] {
    [COPY_LAST_BINDING, ADD_BINDING, REMOVE_NEWEST_BINDING].map(|id| keys_in(s, id))
}

/// What the three have where nothing was changed by hand: the factory
/// combination with "Add to Context" where the system reads a
/// selection, else with "Copy Last Transcript", and "Remove Last Piece"
/// none either.
fn factory_three(platform: KeyPlatform, reads: bool) -> [String; 3] {
    let add = factory_add_keys(platform);
    if reads {
        [String::new(), add, factory_remove_newest_keys(platform)]
    } else {
        [add, String::new(), String::new()]
    }
}

#[test]
fn a_new_installation_gives_the_combination_to_add_only_where_a_selection_can_be_read() {
    for (platform, reads) in SYSTEMS {
        let at = format!("{platform:?} reads={reads}");
        let mut s = get_default_settings_for(&facts(platform, reads));
        crate::profiles::ensure_profiles(&mut s);
        let copy_name = &s.bindings[COPY_LAST_BINDING].name;
        assert_eq!(copy_name, "End Without Inserting", "{at}");
        let [copy, add, newest] = factory_three(platform, reads);
        for (id, keys) in [
            (COPY_LAST_BINDING, copy),
            (ADD_BINDING, add),
            (REMOVE_NEWEST_BINDING, newest),
            (REMOVE_ALL_BINDING, String::new()),
        ] {
            assert_eq!(s.bindings[id].current_binding, keys, "{at} {id}");
            assert_eq!(s.bindings[id].default_binding, keys, "{at} {id}");
        }
        // And the factory combinations collide with nothing.
        let values = crate::app_keys::values_to_check(&s);
        for id in [COPY_LAST_BINDING, ADD_BINDING, REMOVE_NEWEST_BINDING] {
            let keys = values.bindings[id].current_binding.clone();
            assert!(
                keys.is_empty() || free_in(&keys, &values, &[id]),
                "{at}: {id} {keys} collides"
            );
        }
    }
}

#[test]
fn an_update_with_the_factory_combination_keeps_it_where_no_selection_can_be_read() {
    for (platform, reads) in SYSTEMS {
        let at = format!("{platform:?} reads={reads}");
        let facts = facts(platform, reads);
        let s = started(&facts, old_store_on(&facts, |_| {}, |_| {}));
        assert_eq!(three(&s), factory_three(platform, reads), "{at}");
        assert_eq!(keys_in(&s, REMOVE_ALL_BINDING), "", "{at}");
        // The factory buttons give what a new installation has.
        let [copy, add, _] = factory_three(platform, reads);
        assert_eq!(s.bindings[COPY_LAST_BINDING].default_binding, copy, "{at}");
        assert_eq!(s.bindings[ADD_BINDING].default_binding, add, "{at}");
    }
}

#[test]
fn an_update_with_a_changed_combination_keeps_it_and_add_gets_the_factory_one_only_where_it_reads()
{
    for (platform, reads) in SYSTEMS {
        let at = format!("{platform:?} reads={reads}");
        let facts = facts(platform, reads);
        let s = started(&facts, old_store_on(&facts, copy_last_to("f13"), |_| {}));
        let add = if reads {
            factory_add_keys(platform)
        } else {
            String::new()
        };
        assert_eq!(keys_in(&s, COPY_LAST_BINDING), "f13", "{at}");
        assert_eq!(keys_in(&s, ADD_BINDING), add, "{at}");
    }
}

#[test]
fn an_update_with_a_removed_combination_keeps_it_removed_and_add_gets_the_factory_one_only_where_it_reads(
) {
    for (platform, reads) in SYSTEMS {
        let at = format!("{platform:?} reads={reads}");
        let facts = facts(platform, reads);
        let s = started(&facts, old_store_on(&facts, copy_last_to(""), |_| {}));
        let add = if reads {
            factory_add_keys(platform)
        } else {
            String::new()
        };
        assert_eq!(keys_in(&s, COPY_LAST_BINDING), "", "{at}");
        assert_eq!(keys_in(&s, ADD_BINDING), add, "{at}");
    }
}

#[test]
fn an_update_with_a_profile_that_differs_follows_the_defaults_for_the_whole_app() {
    for (platform, reads) in SYSTEMS {
        let at = format!("{platform:?} reads={reads}");
        let facts = facts(platform, reads);
        let s = started(
            &facts,
            old_store_on(&facts, |_| {}, copy_last_to("alt+f12")),
        );
        // The defaults' keys count for the whole app (`app_keys`); where
        // they have none, the profile's own.
        let mut expected = factory_three(platform, reads);
        if expected[0].is_empty() {
            expected[0] = "alt+f12".to_string();
        }
        assert_eq!(three(&s), expected, "{at}");
        let profile = s.profiles.iter().find(|p| p.id == PROFILE).unwrap();
        assert!(
            profile
                .own_entries
                .get("bindings")
                .is_none_or(|own| !own.own.iter().any(|id| id == COPY_LAST_BINDING)),
            "{at}"
        );
    }
}

#[test]
fn an_imported_profile_from_before_leaves_the_combination_where_it_is() {
    use crate::profile_transfer::{
        apply_import, export_text, prepare_import_values, read_import, KeyConflictChoice,
    };
    for (platform, reads) in SYSTEMS {
        let at = format!("{platform:?} reads={reads}");
        let facts = facts(platform, reads);
        let into = started(&facts, old_store_on(&facts, |_| {}, |_| {}));
        let yaml = export_text(&into, PROFILE, None).expect("export");
        // A file from before: "Copy Last Transcript" on its factory
        // combination among the profile's shortcuts, none for pieces.
        let mut file: serde_json::Value = serde_saphyr::from_str(&yaml).expect("reads");
        let mut copy = serde_json::to_value(&into.bindings[COPY_LAST_BINDING]).unwrap();
        copy["current_binding"] = factory_add_keys(platform).into();
        copy["default_binding"] = factory_add_keys(platform).into();
        file["profile"]["values"]["bindings"][COPY_LAST_BINDING] = copy;
        let older = serde_saphyr::to_string(&file).expect("writes");

        let (mut profile, key) = read_import(&older, None).expect("import");
        let mut after = into.clone();
        prepare_import_values(&older, &mut profile.values, &after);
        let imported = apply_import(
            &mut after,
            profile,
            key,
            KeyConflictChoice::Keep,
            "Standard",
            1_795_300_000_002,
        )
        .profile
        .expect("a profile");
        for id in [COPY_LAST_BINDING, ADD_BINDING, REMOVE_NEWEST_BINDING] {
            assert!(!imported.values.bindings.contains_key(id), "{at} {id}");
        }
        assert_eq!(
            [COPY_LAST_BINDING, ADD_BINDING, REMOVE_NEWEST_BINDING]
                .map(|id| after.bindings[id].current_binding.clone()),
            factory_three(platform, reads),
            "{at}"
        );
    }
}

#[test]
fn a_second_start_changes_nothing_with_either_answer() {
    for (platform, reads) in SYSTEMS {
        let at = format!("{platform:?} reads={reads}");
        let facts = facts(platform, reads);
        let first = started(&facts, old_store_on(&facts, |_| {}, |_| {}));
        let stored = serde_json::to_value(&first).unwrap();
        let (_, changed) = crate::settings::loaded_with_change(&facts, stored.clone());
        assert!(!changed, "{at}");
    }
}

// --- A later version that reads a selection --------------------------------

/// A store a start on `platform` without reading wrote, changed by
/// `meanwhile`, then started by a version that reads a selection there.
fn later(
    platform: KeyPlatform,
    old: impl FnOnce(&mut ProfileValues),
    meanwhile: impl FnOnce(&mut serde_json::Value),
) -> AppSettings {
    let without = facts(platform, false);
    let first = started(&without, old_store_on(&without, old, |_| {}));
    let mut stored = serde_json::to_value(&first).unwrap();
    meanwhile(&mut stored);
    started(&facts(platform, true), stored)
}

#[test]
fn a_later_version_that_reads_gives_add_the_factory_combination_once() {
    for platform in PLATFORMS {
        let at = format!("{platform:?}");
        let s = later(platform, |_| {}, |_| {});
        assert_eq!(three(&s), factory_three(platform, true), "{at}");
        assert_eq!(s.bindings[COPY_LAST_BINDING].default_binding, "", "{at}");
        assert_eq!(
            s.bindings[ADD_BINDING].default_binding,
            factory_add_keys(platform),
            "{at}"
        );
        // Once: given back to "Copy Last Transcript" by hand, it stays.
        let mut stored = serde_json::to_value(&s).unwrap();
        stored["bindings"][ADD_BINDING]["current_binding"] = "".into();
        stored["bindings"][COPY_LAST_BINDING]["current_binding"] =
            factory_add_keys(platform).into();
        let (again, changed) = crate::settings::loaded_with_change(&facts(platform, true), stored);
        assert!(!changed, "{at}");
        assert_eq!(
            again.bindings[COPY_LAST_BINDING].current_binding,
            factory_add_keys(platform),
            "{at}"
        );
    }
}

#[test]
fn a_later_version_leaves_a_changed_copy_last_and_keys_given_to_add_by_hand() {
    for platform in PLATFORMS {
        let at = format!("{platform:?}");
        // "Copy Last Transcript" on keys of the person's own.
        let s = later(platform, copy_last_to("f13"), |_| {});
        assert_eq!(keys_in(&s, COPY_LAST_BINDING), "f13", "{at}");
        assert_eq!(keys_in(&s, ADD_BINDING), factory_add_keys(platform), "{at}");
        // "Add to Context" given keys by hand meanwhile: both keep theirs.
        let s = later(
            platform,
            |_| {},
            |stored| stored["bindings"][ADD_BINDING]["current_binding"] = "f14".into(),
        );
        assert_eq!(
            keys_in(&s, COPY_LAST_BINDING),
            factory_add_keys(platform),
            "{at}"
        );
        assert_eq!(keys_in(&s, ADD_BINDING), "f14", "{at}");
    }
}

#[test]
fn a_later_version_leaves_copy_last_recorded_again_with_a_side_and_add_without_keys() {
    // Windows and Linux store the side of Alt: "Copy Last Transcript"
    // recorded again with the left Alt is the person's own key, the same
    // press as the factory one but not the factory one.
    for platform in [KeyPlatform::Windows, KeyPlatform::Linux] {
        for own in ["alt_left+shift+c", "shift+alt_right+c"] {
            let at = format!("{platform:?} {own}");
            let s = later(platform, copy_last_to(own), |_| {});
            assert_eq!(keys_in(&s, COPY_LAST_BINDING), own, "{at}");
            assert_eq!(keys_in(&s, ADD_BINDING), "", "{at}: one press, one action");
            assert_eq!(
                keys_in(&s, REMOVE_NEWEST_BINDING),
                factory_remove_newest_keys(platform),
                "{at}"
            );
        }
    }
    // The factory combination written another way is still the factory
    // one: it moves.
    let s = later(KeyPlatform::Windows, copy_last_to("shift+alt+c"), |_| {});
    assert_eq!(keys_in(&s, COPY_LAST_BINDING), "", "written another way");
    assert_eq!(keys_in(&s, ADD_BINDING), "alt+shift+c");
}

#[test]
fn a_later_version_gives_no_key_a_profiles_own_cancel_has() {
    // A profile's own shortcut of its bindings (here the cancel) on the
    // factory keys of a new one keeps them from it, as its lists do.
    for platform in PLATFORMS {
        for (id, keys) in [
            (ADD_TEXT_BINDING, factory_add_text_keys(platform)),
            (REMOVE_NEWEST_BINDING, factory_remove_newest_keys(platform)),
        ] {
            let at = format!("{platform:?} {id}");
            let without = facts(platform, false);
            let mut first = started(&without, old_store_on(&without, |_| {}, |_| {}));
            let defaults = first.default_values.clone().expect("defaults");
            let profile = &mut first.profiles[0];
            profile
                .values
                .bindings
                .get_mut("cancel")
                .expect("a cancel")
                .current_binding = keys.clone();
            crate::profile_layers::own_where_different(profile, &defaults, "bindings");
            let stored = serde_json::to_value(&first).unwrap();
            let s = started(&facts(platform, true), stored);
            assert_eq!(keys_in(&s, id), "", "{at}: one press, one action");
            assert_eq!(
                s.profiles[0].values.bindings["cancel"].current_binding, keys,
                "{at}"
            );
        }
    }
}

#[test]
fn a_later_version_gives_no_key_a_profiles_shortcut_has() {
    // The whole app's shortcuts live in the flat values alone; a profile's
    // end on their factory keys keeps them from the new shortcut.
    for platform in PLATFORMS {
        for (id, keys) in [
            (ADD_TEXT_BINDING, factory_add_text_keys(platform)),
            (REMOVE_NEWEST_BINDING, factory_remove_newest_keys(platform)),
        ] {
            let at = format!("{platform:?} {id}");
            let without = facts(platform, false);
            let mut first = started(&without, old_store_on(&without, |_| {}, |_| {}));
            let defaults = first.default_values.clone().expect("defaults");
            let profile = &mut first.profiles[0];
            profile.values.end_keys[0].shortcut = keys.clone();
            crate::profile_layers::own_where_different(profile, &defaults, "end_keys");
            let stored = serde_json::to_value(&first).unwrap();
            let s = started(&facts(platform, true), stored);
            assert_eq!(keys_in(&s, id), "", "{at}: one press, one action");
            assert_eq!(s.profiles[0].values.end_keys[0].shortcut, keys, "{at}");
        }
    }
}

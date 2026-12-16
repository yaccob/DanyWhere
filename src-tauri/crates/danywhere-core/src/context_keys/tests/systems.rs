//! Where "Add Selected Text" gets its factory combination: only on a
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

/// The keys of "Copy Last Transcript", "Add Selected Text" and "Remove
/// Last Piece" in `s`, the same in the flat values, the defaults and the
/// profile.
fn three(s: &AppSettings) -> [String; 3] {
    [COPY_LAST_BINDING, ADD_BINDING, REMOVE_NEWEST_BINDING].map(|id| one(s, id))
}

/// The keys of binding `id` in `s`, which every layer has alike.
fn one(s: &AppSettings, id: &str) -> String {
    let [flat, defaults, profile] = keys_in(s, id);
    assert_eq!([&defaults, &profile], [&flat, &flat], "{id} in the layers");
    flat
}

/// What the three have where nothing was changed by hand: the factory
/// combination with "Add Selected Text" where the system reads a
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
        let mut values = crate::profiles::default_values(&s);
        values.bindings = s.bindings.clone();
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
        assert_eq!(one(&s, REMOVE_ALL_BINDING), "", "{at}");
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
        assert_eq!(one(&s, COPY_LAST_BINDING), "f13", "{at}");
        assert_eq!(one(&s, ADD_BINDING), add, "{at}");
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
        assert_eq!(one(&s, COPY_LAST_BINDING), "", "{at}");
        assert_eq!(one(&s, ADD_BINDING), add, "{at}");
    }
}

#[test]
fn an_update_with_a_profile_that_differs_keeps_its_own_copy_last() {
    for (platform, reads) in SYSTEMS {
        let at = format!("{platform:?} reads={reads}");
        let facts = facts(platform, reads);
        let s = started(
            &facts,
            old_store_on(&facts, |_| {}, copy_last_to("alt+f12")),
        );
        let [copy, add, newest] = factory_three(platform, reads);
        assert_eq!(
            keys_in(&s, COPY_LAST_BINDING),
            [copy.clone(), copy, "alt+f12".into()],
            "{at}"
        );
        assert_eq!(
            keys_in(&s, ADD_BINDING),
            [add.clone(), add.clone(), add],
            "{at}"
        );
        assert_eq!(
            keys_in(&s, REMOVE_NEWEST_BINDING),
            [newest.clone(), newest.clone(), newest],
            "{at}"
        );
        let profile = s.profiles.iter().find(|p| p.id == PROFILE).unwrap();
        assert!(
            profile.own_entries["bindings"]
                .own
                .contains(COPY_LAST_BINDING),
            "{at}"
        );
    }
}

#[test]
fn an_imported_profile_from_before_gets_what_a_stored_one_gets() {
    for (platform, reads) in SYSTEMS {
        let at = format!("{platform:?} reads={reads}");
        let facts = facts(platform, reads);
        let mut s = get_default_settings_for(&facts);
        crate::profiles::ensure_profiles(&mut s);
        let mut values = crate::profiles::default_values(&s);
        rewind_on(&mut values, platform);
        prepare_import(&mut values, platform, reads);
        assert_eq!(
            [COPY_LAST_BINDING, ADD_BINDING, REMOVE_NEWEST_BINDING]
                .map(|id| values.bindings[id].current_binding.clone()),
            factory_three(platform, reads),
            "{at}"
        );
        // A file a version without reading wrote, read by one that reads.
        if !reads {
            prepare_import(&mut values, platform, true);
            assert_eq!(
                [COPY_LAST_BINDING, ADD_BINDING, REMOVE_NEWEST_BINDING]
                    .map(|id| values.bindings[id].current_binding.clone()),
                factory_three(platform, true),
                "{at}"
            );
        }
    }
}

/// A profile's values as a Mac's file has them, changed by `change`.
fn from_a_mac(change: impl FnOnce(&mut ProfileValues)) -> ProfileValues {
    let mut s = get_default_settings_for(&facts(KeyPlatform::Macos, true));
    crate::profiles::ensure_profiles(&mut s);
    let mut values = crate::profiles::default_values(&s);
    change(&mut values);
    values
}

fn set(values: &mut ProfileValues, id: &str, keys: &str) {
    values.bindings.get_mut(id).unwrap().current_binding = keys.to_string();
}

fn keys_of(values: &ProfileValues) -> [String; 4] {
    [
        COPY_LAST_BINDING,
        ADD_BINDING,
        REMOVE_NEWEST_BINDING,
        REMOVE_ALL_BINDING,
    ]
    .map(|id| values.bindings[id].current_binding.clone())
}

#[test]
fn a_profile_from_a_mac_brings_no_key_for_pieces_where_no_selection_can_be_read() {
    for platform in [KeyPlatform::Windows, KeyPlatform::Linux] {
        let mut values = from_a_mac(|values| {
            set(values, ADD_BINDING, "f13");
            set(values, REMOVE_ALL_BINDING, "f14");
        });
        prepare_import(&mut values, platform, false);
        let none = String::new;
        assert_eq!(
            keys_of(&values),
            [factory_add_keys(platform), none(), none(), none()],
            "{platform:?}"
        );
        // A version that reads one here later still finds its turn due.
        assert_eq!(
            values.bindings[ADD_BINDING].default_binding, "",
            "{platform:?}"
        );
        assert_eq!(
            values.bindings[COPY_LAST_BINDING].default_binding,
            factory_add_keys(platform),
            "{platform:?}"
        );
        let once = values.clone();
        prepare_import(&mut values, platform, false);
        assert_eq!(keys_of(&values), keys_of(&once), "{platform:?}");
    }
}

#[test]
fn a_profile_from_a_mac_keeps_its_own_key_for_copy_last_and_takes_none_in_use() {
    for platform in [KeyPlatform::Windows, KeyPlatform::Linux] {
        let mut own = from_a_mac(|values| set(values, COPY_LAST_BINDING, "f15"));
        prepare_import(&mut own, platform, false);
        assert_eq!(keys_of(&own)[0], "f15", "{platform:?}");

        let mut taken = from_a_mac(|values| {
            let mut end = values.end_keys[0].clone();
            end.id = "taken".to_string();
            end.shortcut = factory_add_keys(platform);
            values.end_keys.push(end);
        });
        prepare_import(&mut taken, platform, false);
        assert_eq!(keys_of(&taken)[0], "", "{platform:?}");
    }
}

#[test]
fn a_profile_from_here_keeps_copy_last_without_a_key() {
    for platform in [KeyPlatform::Windows, KeyPlatform::Linux] {
        let mut s = get_default_settings_for(&facts(platform, false));
        crate::profiles::ensure_profiles(&mut s);
        let mut values = crate::profiles::default_values(&s);
        set(&mut values, COPY_LAST_BINDING, "");
        prepare_import(&mut values, platform, false);
        assert_eq!(keys_of(&values)[0], "", "{platform:?}");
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

/// Sets the keys of binding `id` in every layer of `stored`, as a change by
/// hand in the defaults does where the profile follows them.
fn set_everywhere(stored: &mut serde_json::Value, id: &str, keys: &str) {
    stored["bindings"][id]["current_binding"] = keys.into();
    stored["default_values"]["bindings"][id]["current_binding"] = keys.into();
    for profile in stored["profiles"].as_array_mut().unwrap() {
        profile["values"]["bindings"][id]["current_binding"] = keys.into();
    }
}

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
        set_everywhere(&mut stored, ADD_BINDING, "");
        set_everywhere(&mut stored, COPY_LAST_BINDING, &factory_add_keys(platform));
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
        assert_eq!(one(&s, COPY_LAST_BINDING), "f13", "{at}");
        assert_eq!(one(&s, ADD_BINDING), factory_add_keys(platform), "{at}");
        // "Add Selected Text" given keys by hand meanwhile: both keep theirs.
        let s = later(
            platform,
            |_| {},
            |stored| set_everywhere(stored, ADD_BINDING, "f14"),
        );
        assert_eq!(
            one(&s, COPY_LAST_BINDING),
            factory_add_keys(platform),
            "{at}"
        );
        assert_eq!(one(&s, ADD_BINDING), "f14", "{at}");
    }
}

/// A new installation on each system, with its own answer.
#[test]
fn add_selected_text_has_the_shortcut_copy_last_had_where_a_selection_can_be_read() {
    // User, 2026-11-14: ⌃⇧V pastes and ⌃⇧C copies; ⌃⇧C adds the selection
    // to the pieces where one can be read, else "End Without Inserting"
    // keeps it.
    for (platform, keys, reads) in [
        (KeyPlatform::Macos, "ctrl+shift+c", true),
        (KeyPlatform::Windows, "alt+shift+c", false),
        (KeyPlatform::Linux, "alt+shift+c", false),
    ] {
        let at = format!("{platform:?}");
        assert_eq!(crate::selection_request::reads_on_request(platform), reads);
        let defaults = get_default_settings_for(&SystemFacts {
            platform: Some(platform),
            ..SystemFacts::default()
        });
        let (has, without) = if reads {
            (crate::context_keys::ADD_BINDING, "copy_last_transcript")
        } else {
            ("copy_last_transcript", crate::context_keys::ADD_BINDING)
        };
        for (id, expected) in [(has, keys), (without, "")] {
            assert_eq!(defaults.bindings[id].default_binding, expected, "{at} {id}");
            assert_eq!(defaults.bindings[id].current_binding, expected, "{at} {id}");
        }
        let others = defaults
            .bindings
            .values()
            .filter(|b| b.id != has && b.default_binding == keys)
            .count();
        assert_eq!(others, 0, "{at}: {keys} is taken");
    }
}

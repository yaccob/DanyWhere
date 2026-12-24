//! Tests of `end_keys`, moved out of `end_keys.rs` when it had grown past
//! 2000 lines (rule 7 of AGENTS.md).

use super::*;
use crate::settings::get_default_settings;
use crate::start_keys::{KeyList, StartKey, HOLD_DIRECT_ID, HOLD_POST_ID};

#[test]
fn storing_end_keys_refuses_to_leave_none_and_keeps_the_old_list() {
    // The macOS ends of variant b on every system: a new installation has
    // a single factory end.
    let mut settings = crate::settings::get_default_settings_for(&crate::settings::SystemFacts {
        platform: Some(KeyPlatform::Macos),
        ..crate::settings::SystemFacts::default()
    });
    settings.end_keys = variant_b_end_keys_on(KeyPlatform::Macos, &FactoryEndNames::default());
    settings.hold_keys = crate::start_keys::variant_b_hold_keys_on(KeyPlatform::Macos);
    let before = settings.end_keys.clone();
    assert!(before.len() > 1, "{before:?}");
    assert_eq!(
        set_end_keys(&mut settings, Vec::new(), KeyPlatform::Macos),
        Err("end-key-last".to_string())
    );
    assert_eq!(settings.end_keys, before);
    let mut fewer = before.clone();
    fewer.truncate(fewer.len() - 1);
    assert_eq!(
        set_end_keys(&mut settings, fewer.clone(), KeyPlatform::Macos),
        Ok(())
    );
    assert_eq!(settings.end_keys, fewer);
}

fn end(id: &str, name: &str, shortcut: &str, append: &str, ctx: bool) -> EndKey {
    EndKey {
        id: id.to_string(),
        name: name.to_string(),
        shortcut: shortcut.to_string(),
        append_text: append.to_string(),
        send_context: ctx,
        post_processes: false,
        prompt_id: String::new(),
        send_collected_context: true,
    }
}

/// This system's factory combinations: the start one and the one that
/// holds with post-processing.
fn start_keys() -> (String, String) {
    let (first, second) = factory_keys();
    (first.to_string(), second.to_string())
}

/// Values with `end_keys` and nothing else of their own.
fn values_with(end_keys: Vec<EndKey>) -> ProfileValues {
    ProfileValues {
        end_keys,
        ..Default::default()
    }
}

// ---- Out of the box --------------------------------------------------

/// The names a list of ends carries, in its order.
fn names_of(ends: &[EndKey]) -> Vec<&str> {
    ends.iter().map(|end| end.name.as_str()).collect()
}

/// The macOS factory ends named in `locale`.
fn macos_ends_in(locale: &str) -> Vec<EndKey> {
    variant_b_end_keys_on(KeyPlatform::Macos, &FactoryEndNames::for_locale(locale))
}

#[test]
fn a_new_installation_gets_this_systems_factory_ends() {
    let settings = get_default_settings();
    assert_eq!(
        settings.end_keys,
        factory_end_keys_on(KeyPlatform::current())
    );
}

/// Since 2026-12-16 a new installation's one end is unnamed on every
/// system: it follows its combination. Variante 2 (user, 2026-11-24) named
/// variant b's macOS ends once, in the installation's language
/// ([`macos_ends_in`]).
#[test]
fn a_new_installations_one_end_is_unnamed() {
    let settings = get_default_settings();
    assert_eq!(names_of(&settings.end_keys), [""]);
}

/// A regional locale (the system's, e.g. `de-AT`) takes its language's
/// names, as the tray does.
#[test]
fn a_regional_locale_takes_its_languages_names() {
    let german = FactoryEndNames::for_locale("de");
    assert_eq!(german.space, "Leerzeichen");
    assert_eq!(FactoryEndNames::for_locale("de-AT"), german);
    assert_eq!(FactoryEndNames::for_locale("de_CH"), german);
}

#[test]
fn an_unsupported_locale_takes_the_english_names() {
    let english = FactoryEndNames::for_locale("en");
    assert_eq!(english.no_space, "No space");
    assert_eq!(FactoryEndNames::for_locale("xx-YY"), english);
}

/// The first two macOS ends of variant b are what a second press of the
/// factory start and hold combinations does, so a recording started with
/// ⌃Space ends with it; a new installation's one end post-processes.
#[test]
fn on_macos_the_factory_combinations_end_without_post_processing() {
    let mut settings = get_default_settings();
    let (start, post) = start_keys();
    let values = ProfileValues::from_settings(&settings);
    let now = end_with_combination(&values, &start).expect("the end on the start keys");
    assert_eq!((now.id.as_str(), now.post_processes), (PRESS_ID, true));
    assert_eq!(end_with_combination(&values, &post), None);
    if crate::settings::system_platform() != KeyPlatform::Macos {
        return;
    }
    settings.end_keys = macos_ends_in("en");
    let values = ProfileValues::from_settings(&settings);
    assert_eq!(
        end_with_combination(&values, &start).map(|end| end.id.as_str()),
        Some("direct_space")
    );
    assert_eq!(
        end_with_combination(&values, &post).map(|end| end.id.as_str()),
        Some("direct_no_space")
    );
}

#[test]
fn every_factory_end_is_a_valid_one() {
    let english = FactoryEndNames::for_locale("en");
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let ends = variant_b_end_keys_on(platform, &english);
        assert_eq!(validate(&ends), Ok(()), "{platform:?}");
    }
    // This system's factory ends against its factory shortcuts; the
    // backend that takes them with Accessibility checks them in
    // `shortcut` (`every_factory_end_shortcut_is_valid_for_handy_keys`).
    let values = ProfileValues::from_settings(&get_default_settings());
    for end in &values.end_keys {
        assert_eq!(
            crate::start_keys::check_combination(&end.shortcut, KeyList::End, &values),
            Ok(()),
            "{}",
            end.shortcut
        );
    }
}

#[test]
fn the_built_in_ones_carry_the_append_text_and_the_context_switch() {
    let (_, post_keys) = start_keys();
    assert_eq!(
        builtin_for_keys(("f13", &post_keys), r"\n\n", true),
        vec![
            end(PLAIN_ID, "", "f13", r"\n\n", true),
            end(POST_PROCESS_ID, "", &post_keys, r"\n\n", true),
        ]
    );
}

// ---- Which end a recording takes ---------------------------------------

#[test]
fn an_end_shortcut_ends_with_its_own_values() {
    let mut keys = builtin("", false);
    keys.push(end("line", "Line", "shift+enter", r"\n", false));
    let values = values_with(keys);
    let chosen = resolve(
        &values,
        &EndChoice::Key("line".to_string()),
        "start_key:start",
    );
    assert_eq!(chosen, end("line", "Line", "shift+enter", r"\n", false));
}

#[test]
fn an_end_has_a_combination_only_when_it_is_exactly_the_same() {
    let mut values = values_with(builtin("", false));
    let (plain_keys, _) = start_keys();
    assert_eq!(
        end_with_combination(&values, &plain_keys).map(|end| end.id.as_str()),
        Some(PLAIN_ID)
    );
    values.end_keys[0].shortcut = plain_keys.to_uppercase();
    assert_eq!(
        end_with_combination(&values, &plain_keys).map(|end| end.id.as_str()),
        Some(PLAIN_ID),
        "written in capitals, still the same press"
    );
    values.end_keys[0].shortcut = "ctrl_left+return".to_string();
    assert!(
        end_with_combination(&values, "ctrl+return").is_none(),
        "one side only is another combination: it fires on fewer presses"
    );
    assert!(end_with_combination(&values, "").is_none());
}

#[test]
fn an_end_is_found_by_its_id() {
    let values = values_with(builtin("", false));
    assert_eq!(
        find_end(&values, PLAIN_ID).map(|end| end.id),
        Some(PLAIN_ID.to_string())
    );
    assert!(find_end(&values, "gone").is_none());
}

// ---- Registering -------------------------------------------------------

#[test]
fn an_end_shortcut_is_registered_under_its_own_binding_id() {
    let id = binding_id("send");
    assert_eq!(id, "end_key:send");
    assert_eq!(end_id_of(&id), Some("send"));
    assert_eq!(end_id_of("start_key:start"), None);
}

#[test]
fn only_end_shortcuts_with_a_key_combination_are_registered() {
    let keys = vec![
        end("send", "Send", "ctrl+enter", "{Enter}", false),
        end("blank", "Blank", "  ", "", false),
    ];
    let bindings = bindings_to_register(&keys);
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0].id, "end_key:send");
    assert_eq!(bindings[0].current_binding, "ctrl+enter");
}

// ---- Checking a list ---------------------------------------------------

#[test]
fn every_end_shortcut_needs_a_key_combination() {
    let mut keys = builtin("", false);
    keys.push(end("x", "X", "  ", "", false));
    assert_eq!(validate(&keys).unwrap_err(), "end-key-needs-shortcut:x");
}

#[test]
fn a_list_needs_unique_ids_and_combinations_but_no_names() {
    let mut keys = builtin("", false);
    assert!(validate(&keys).is_ok());
    keys.push(end("send", "", "ctrl+enter", "", false));
    assert!(validate(&keys).is_ok(), "a name of its own is optional");

    let mut twice = keys.clone();
    twice.push(end("send", "Other", "f14", "", false));
    assert!(validate(&twice).is_err(), "id twice");

    let mut no_id = keys.clone();
    no_id.push(end("", "Named", "f14", "", false));
    assert!(validate(&no_id).is_err(), "no id");

    let mut same_keys = keys.clone();
    same_keys.push(end("y", "Y", "ctrl+enter", "", false));
    assert_eq!(
        validate(&same_keys).unwrap_err(),
        "end-key-shortcut-twice:ctrl+enter"
    );
}

#[test]
fn a_combination_counts_twice_when_one_press_fires_both() {
    let mut keys = builtin("", false);
    keys.push(end("send", "Send", "ctrl+return", "", false));
    keys.push(end("left", "Left", "ctrl_left+return", "", false));
    assert_eq!(
        validate(&keys).unwrap_err(),
        "end-key-shortcut-twice:ctrl_left+return"
    );
    let mut apart = builtin("", false);
    apart.push(end("left", "Left", "ctrl_left+return", "", false));
    apart.push(end("right", "Right", "ctrl_right+return", "", false));
    assert!(validate(&apart).is_ok(), "the left and the right Ctrl");
}

#[test]
fn the_list_is_never_empty() {
    assert_eq!(validate(&[]).unwrap_err(), "end-key-last");
}

/// The factory start shortcut and a hold shortcut on F13.
fn with_start_and_hold() -> ProfileValues {
    let (start, _) = start_keys();
    ProfileValues {
        start_keys: vec![StartKey {
            id: "start".to_string(),
            shortcut: start,
        }],
        hold_keys: vec![end("hold", "", "f13", "", false)],
        ..values_with(builtin("", false))
    }
}

#[test]
fn an_end_may_have_a_start_or_hold_shortcuts_combination() {
    let values = with_start_and_hold();
    let (start, _) = start_keys();
    for keys in [start.as_str(), "f13"] {
        assert_eq!(
            crate::start_keys::check_combination(keys, KeyList::End, &values),
            Ok(()),
            "{keys}"
        );
    }
}

#[test]
fn but_not_one_that_shares_only_some_presses_with_it() {
    let mut values = with_start_and_hold();
    values.start_keys[0].shortcut = "ctrl+space".to_string();
    assert_eq!(
        crate::start_keys::check_combination("ctrl_left+space", KeyList::End, &values),
        Err("conflict:start_key:start".to_string())
    );
    values.start_keys[0].shortcut = "ctrl_right+x".to_string();
    assert!(crate::start_keys::check_combination("ctrl_left+x", KeyList::End, &values).is_ok());
}

#[test]
fn another_shortcuts_combination_is_refused() {
    let mut values = with_start_and_hold();
    // With the whole app's shortcuts beside the profile's (`app_keys`).
    values.bindings = crate::settings::get_default_settings().bindings;
    for id in ["cancel", "paste_last_transcript", "cycle_profile"] {
        let taken = values.bindings[id].current_binding.clone();
        assert_eq!(
            crate::start_keys::check_combination(&taken, KeyList::End, &values),
            Err(format!("conflict:{id}"))
        );
    }
    assert!(crate::start_keys::check_combination("ctrl+shift+f9", KeyList::End, &values).is_ok());
}

// ---- There is always a way to end ----------------------------------------

#[test]
fn a_layer_that_could_end_must_still_end_after_a_change() {
    let before = values_with(builtin("", false));
    let mut emptied = before.clone();
    emptied.end_keys.clear();
    assert_eq!(still_ends(&before, &emptied).unwrap_err(), "end-key-last");
    assert!(still_ends(&before, &before).is_ok());
    let mut moved = before.clone();
    moved.end_keys[0].shortcut = "f14".to_string();
    assert!(
        still_ends(&before, &moved).is_ok(),
        "its own combinations end it"
    );
    // A layer that couldn't end before isn't blocked by it.
    assert!(still_ends(&emptied, &emptied).is_ok());
}

// ---- Migration ---------------------------------------------------------

/// A binding of the old start shortcuts, as a store held it.
fn legacy_binding(id: &str, keys: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id, "name": "", "description": "",
        "default_binding": keys, "current_binding": keys
    })
}

/// A store from 0.2.5: the Append text and Send Context per profile.
fn store_0_2_5() -> serde_json::Value {
    let mut stored = serde_json::to_value(get_default_settings()).unwrap();
    let map = stored.as_object_mut().unwrap();
    for key in [
        "end_keys",
        "default_ends",
        "hold_ends",
        "start_keys",
        "hold_keys",
    ] {
        map.remove(key);
    }
    map.insert("append_text".into(), serde_json::json!(r"\n\n"));
    map.insert("send_context".into(), serde_json::json!(true));
    map.insert("active_profile_id".into(), serde_json::json!("work"));
    let (_, post_keys) = start_keys();
    let mut bindings = map["bindings"].clone();
    bindings[LEGACY_START_BINDINGS[0]] = legacy_binding(LEGACY_START_BINDINGS[0], "f13");
    bindings[LEGACY_START_BINDINGS[1]] = legacy_binding(LEGACY_START_BINDINGS[1], &post_keys);
    bindings["toggle_send_context"] = serde_json::json!({
        "id": "toggle_send_context", "name": "Send Context", "description": "",
        "default_binding": "ctrl+shift+x", "current_binding": "ctrl+shift+x"
    });
    map.insert("bindings".into(), bindings);
    map.insert(
        "profiles".into(),
        serde_json::json!([
            { "id": "default", "name": "", "apps": [],
              "values": { "selected_language": "de", "append_text": r"\s", "send_context": false } },
            { "id": "work", "name": "Arbeit", "apps": ["com.microsoft.VSCode"],
              "values": { "selected_language": "en", "append_text": r"\n\n", "send_context": true } }
        ]),
    );
    stored
}

fn read(stored: &serde_json::Value) -> AppSettings {
    serde_json::from_value(stored.clone()).expect("the store loads")
}

#[test]
fn from_0_2_5_every_layer_ends_with_its_start_shortcuts_and_holds_as_before() {
    let stored = store_0_2_5();
    let mut s = read(&stored);
    assert!(migrate_on(&mut s, &stored, KeyPlatform::Macos));
    let (_, post_keys) = start_keys();
    assert_eq!(
        s.end_keys,
        vec![
            end(PLAIN_ID, "", "f13", r"\n\n", true),
            end(POST_PROCESS_ID, "", &post_keys, r"\n\n", true),
        ]
    );
    // Handy's "Auto" (no activation stored): it holds with both.
    assert_eq!(
        s.hold_keys,
        vec![
            end(HOLD_DIRECT_ID, "", "f13", r"\n\n", true),
            end(HOLD_POST_ID, "", &post_keys, r"\n\n", true),
        ]
    );
    assert_eq!(s.start_keys[0].shortcut, "f13");
    // The profiles used the flat shortcuts (f13).
    assert_eq!(
        s.profiles[0].values.end_keys,
        vec![
            end(PLAIN_ID, "", "f13", r"\s", false),
            end(POST_PROCESS_ID, "", &post_keys, r"\s", false),
        ]
    );
    // Their start and hold shortcuts follow the flat ones.
    for profile in &s.profiles {
        assert_eq!(profile.values.hold_keys, s.hold_keys, "{}", profile.id);
        assert_eq!(profile.values.start_keys, s.start_keys, "{}", profile.id);
    }
}

#[test]
fn a_profile_without_shortcuts_ends_with_those_it_used() {
    let stored = store_0_2_5();
    let mut s = read(&stored);
    migrate_on(&mut s, &stored, KeyPlatform::Macos);
    for profile in &s.profiles {
        assert_eq!(profile.values.end_keys[0].shortcut, "f13", "{}", profile.id);
        assert!(!profile
            .values
            .bindings
            .contains_key(LEGACY_START_BINDINGS[0]));
    }
}

#[test]
fn the_send_context_shortcut_goes_everywhere() {
    let stored = store_0_2_5();
    let mut s = read(&stored);
    migrate_on(&mut s, &stored, KeyPlatform::Macos);
    assert!(!s.bindings.contains_key("toggle_send_context"));
    assert!(!s
        .bindings
        .contains_key(crate::send_context::RETIRED_BINDING));
    for profile in &s.profiles {
        assert!(!profile.values.bindings.contains_key("toggle_send_context"));
    }
    assert!(!get_default_settings()
        .bindings
        .contains_key("toggle_send_context"));
}

#[test]
fn a_store_from_before_the_append_field_takes_the_trailing_space() {
    let mut stored = store_0_2_5();
    let map = stored.as_object_mut().unwrap();
    map.remove("append_text");
    map.insert("append_trailing_space".into(), serde_json::json!(true));
    map["profiles"][0]["values"]
        .as_object_mut()
        .unwrap()
        .remove("append_text");
    map["profiles"][0]["values"]["append_trailing_space"] = serde_json::json!(true);
    let mut s = read(&stored);
    assert!(migrate_on(&mut s, &stored, KeyPlatform::Macos));
    assert_eq!(s.end_keys[0].append_text, r"\s");
    assert_eq!(s.profiles[0].values.end_keys[0].append_text, r"\s");
    assert_eq!(s.hold_keys[0].append_text, r"\s");
}

/// Profile values from Dev (2026-11-19 to 2026-11-22): end shortcuts
/// without a combination of their own, ended by their start shortcut as
/// its default end, a "send" with ⌃↩ and a "spare" that ended nothing.
fn dev_values() -> serde_json::Value {
    let mut values = serde_json::to_value(ProfileValues::default()).unwrap();
    let map = values.as_object_mut().unwrap();
    map.remove("start_keys");
    map.remove("hold_keys");
    let old = vec![
        end(PLAIN_ID, "", "", r"\n", true),
        end(POST_PROCESS_ID, "", "", r"\s", false),
        end("send", "Senden", "ctrl+return", "{Enter}", false),
        end("spare", "Reserve", "", "", false),
    ];
    map.insert("end_keys".into(), serde_json::json!(old));
    map.insert(
        "default_ends".into(),
        serde_json::json!({ "transcribe": "plain", "transcribe_with_post_process": "post_process" }),
    );
    values
}

/// A store from Dev with [`dev_values`] as its flat values.
fn store_dev() -> serde_json::Value {
    let mut stored = serde_json::to_value(get_default_settings()).unwrap();
    let map = stored.as_object_mut().unwrap();
    if let serde_json::Value::Object(values) = dev_values() {
        map.extend(values);
    }
    let map = stored.as_object_mut().unwrap();
    map.remove("start_keys");
    map.remove("hold_keys");
    stored
}

#[test]
fn from_dev_the_built_in_ends_take_the_start_combinations_and_become_the_holds() {
    let stored = store_dev();
    let mut s = read(&stored);
    assert!(migrate_on(&mut s, &stored, KeyPlatform::Macos));
    let (plain_keys, post_keys) = start_keys();
    assert_eq!(
        s.end_keys,
        vec![
            end(PLAIN_ID, "", &plain_keys, r"\n", true),
            end(POST_PROCESS_ID, "", &post_keys, r"\s", false),
            end("send", "Senden", "ctrl+return", "{Enter}", false),
        ],
        "an end without a combination that ended nothing goes"
    );
    assert_eq!(
        s.hold_keys,
        vec![
            end(HOLD_DIRECT_ID, "", &plain_keys, r"\n", true),
            end(HOLD_POST_ID, "", &post_keys, r"\s", false),
        ]
    );
}

#[test]
fn from_dev_another_default_end_takes_the_start_combination_and_is_the_hold() {
    let mut stored = store_dev();
    stored["default_ends"]["transcribe"] = serde_json::json!("spare");
    let mut s = read(&stored);
    migrate_on(&mut s, &stored, KeyPlatform::Macos);
    let (plain_keys, _) = start_keys();
    let ids: Vec<(&str, &str)> = s
        .end_keys
        .iter()
        .map(|end| (end.id.as_str(), end.shortcut.as_str()))
        .collect();
    assert!(ids.contains(&("spare", plain_keys.as_str())), "{ids:?}");
    assert!(
        !ids.iter().any(|(id, _)| *id == PLAIN_ID),
        "plain lost its combination to the default end: {ids:?}"
    );
    assert_eq!(
        s.hold_keys[0],
        end(HOLD_DIRECT_ID, "", &plain_keys, "", false)
    );
}

#[test]
fn from_dev_a_profiles_entry_that_now_differs_from_the_defaults_is_its_own() {
    let mut stored = store_dev();
    let defaults = dev_values();
    let mut profile_values = dev_values();
    profile_values["bindings"][LEGACY_START_BINDINGS[0]] =
        legacy_binding(LEGACY_START_BINDINGS[0], "f13");
    let map = stored.as_object_mut().unwrap();
    map.insert("default_values".into(), defaults);
    map.insert("active_profile_id".into(), serde_json::json!("work"));
    map.insert(
        "profiles".into(),
        serde_json::json!([{
            "id": "work", "name": "Arbeit", "apps": [],
            "values": profile_values,
            "own": [],
            "own_entries": { "bindings": { "own": ["transcribe"], "off": [] } }
        }]),
    );
    let mut s = read(&stored);
    migrate_on(&mut s, &stored, KeyPlatform::Macos);
    let work = &s.profiles[0];
    assert_eq!(work.values.end_keys[0].shortcut, "f13");
    assert!(
        work.own_entries["end_keys"].own.contains(PLAIN_ID),
        "{:?}",
        work.own_entries
    );
    let mut after = s.clone();
    crate::profile_layers::propagate(&mut after);
    assert_eq!(after.profiles[0].values.end_keys[0].shortcut, "f13");
}

#[test]
fn the_migration_runs_once() {
    for stored in [store_0_2_5(), store_dev()] {
        let mut s = read(&stored);
        assert!(migrate_on(&mut s, &stored, KeyPlatform::Macos));
        let written = serde_json::to_value(&s).unwrap();
        let mut again = read(&written);
        assert!(!migrate_on(&mut again, &written, KeyPlatform::Macos));
        assert_eq!(again.end_keys, s.end_keys);
        assert_eq!(again.hold_keys, s.hold_keys);
        assert_eq!(again.start_keys, s.start_keys);
        assert_eq!(again.profiles, s.profiles);
    }
}

#[test]
fn a_current_store_with_nothing_to_carry_over_is_not_written() {
    let stored = serde_json::to_value(get_default_settings()).unwrap();
    let mut s = read(&stored);
    assert!(!migrate_on(&mut s, &stored, KeyPlatform::Macos));
}

#[test]
fn key_names_from_another_system_are_localized_on_every_read() {
    // Two ends and two hold shortcuts on every system (Linux has one
    // factory end since 2026-11-28).
    let mut s = with_builtin_ends(get_default_settings());
    s.end_keys[1].append_text = "{Win+Enter}".to_string();
    s.hold_keys[1].append_text = "{Win+Enter}".to_string();
    let stored = serde_json::to_value(&s).unwrap();
    let mut s = read(&stored);
    assert!(migrate_on(&mut s, &stored, KeyPlatform::Macos));
    assert_eq!(s.end_keys[1].append_text, "{Cmd+Enter}");
    assert_eq!(s.hold_keys[1].append_text, "{Cmd+Enter}");
}

#[test]
fn instruction_keys_take_this_systems_key_names_on_every_read() {
    // Review finding 9 (2026-11-26): in the settings, the defaults and
    // every profile.
    let mut s = get_default_settings();
    s.instruction_keys = vec![end("tab", "", "tab", "{Win+Enter}", true)];
    let values = ProfileValues::from_settings(&s);
    s.default_values = Some(values.clone());
    s.profiles = vec![crate::profiles::Profile::new("work", "Arbeit", values)];
    let stored = serde_json::to_value(&s).unwrap();
    let mut s = read(&stored);
    assert!(migrate_on(&mut s, &stored, KeyPlatform::Macos));
    assert_eq!(s.instruction_keys[0].append_text, "{Cmd+Enter}");
    assert_eq!(
        s.default_values.as_ref().unwrap().instruction_keys[0].append_text,
        "{Cmd+Enter}"
    );
    assert_eq!(
        s.profiles[0].values.instruction_keys[0].append_text,
        "{Cmd+Enter}"
    );
}

// ---- Import --------------------------------------------------------------

#[test]
fn an_import_from_before_end_shortcuts_gets_them_from_its_fields() {
    let file = "version: 1\nprofile:\n  id: work\n  name: Arbeit\n  values:\n    selected_language: en\n    append_text: '\\n\\n'\n    send_context: true\n";
    let mut values = ProfileValues::default();
    prepare_import_on(file, &mut values, KeyPlatform::Macos);
    assert_eq!(values.end_keys, builtin(r"\n\n", true));
    assert!(
        values.bindings.is_empty(),
        "takes the importing installation's shortcuts"
    );
}

#[test]
fn an_import_from_dev_gives_its_ends_the_start_combinations() {
    let dev = values_with(vec![
        end(PLAIN_ID, "", "", r"\s", false),
        end(POST_PROCESS_ID, "", "", "{Enter}", true),
    ]);
    let mut file_values = serde_json::to_value(&dev).unwrap();
    let map = file_values.as_object_mut().unwrap();
    map.remove("start_keys");
    map.remove("hold_keys");
    map.insert(
        "default_ends".into(),
        serde_json::json!({ "transcribe": "plain", "transcribe_with_post_process": "post_process" }),
    );
    let file = serde_saphyr::to_string(&serde_json::json!({
        "version": 1,
        "profile": { "id": "w", "name": "W", "values": file_values }
    }))
    .unwrap();
    let mut imported = dev.clone();
    prepare_import_on(&file, &mut imported, KeyPlatform::Macos);
    let (plain_keys, post_keys) = start_keys();
    assert_eq!(imported.end_keys[0].shortcut, plain_keys);
    assert_eq!(imported.end_keys[1].shortcut, post_keys);
}

#[test]
fn an_import_with_end_shortcuts_keeps_them() {
    let values = ProfileValues {
        end_keys: vec![end("send", "Send", "ctrl+enter", "{Win+Enter}", true)],
        ..Default::default()
    };
    let file = serde_saphyr::to_string(&serde_json::json!({
        "version": 1,
        "profile": { "id": "w", "name": "W", "values": values.clone() }
    }))
    .unwrap();
    let mut imported = values.clone();
    prepare_import_on(&file, &mut imported, KeyPlatform::Macos);
    assert_eq!(imported.end_keys[0].id, "send");
    assert_eq!(imported.end_keys[0].append_text, "{Cmd+Enter}");
    assert_eq!(imported.bindings, values.bindings);
    assert_eq!(imported.start_keys, values.start_keys);
    assert_eq!(imported.hold_keys, values.hold_keys);
}

#[test]
fn an_imported_instruction_key_takes_this_systems_key_names() {
    // Review finding 9 (2026-11-26): a profile from Windows whose ⇥,
    // held, sends with Win+Enter and Ctrl+Enter, imported on the Mac.
    // Ctrl is the Mac's name too, so only Win changes.
    let values = ProfileValues {
        instruction_keys: vec![end("tab", "", "tab", "{Win+Enter}{Ctrl+Enter}", true)],
        ..Default::default()
    };
    let file = serde_saphyr::to_string(&serde_json::json!({
        "version": 1,
        "profile": { "id": "w", "name": "W", "values": values.clone() }
    }))
    .unwrap();
    let mut imported = values.clone();
    prepare_import_on(&file, &mut imported, KeyPlatform::Macos);
    assert_eq!(
        imported.instruction_keys[0].append_text,
        "{Cmd+Enter}{Ctrl+Enter}"
    );
}

// ---- Variant b (user, 2026-11-26): no "Post-process" box ------------------

/// An end without the box: what an end of variant b is.
fn plain(id: &str, name: &str, shortcut: &str, append: &str, ctx: bool) -> EndKey {
    end(id, name, shortcut, append, ctx)
}

/// The six ends of macOS out of the box, named in German.
fn six_in_german() -> Vec<EndKey> {
    [
        ("direct_space", "Leerzeichen", "ctrl+space", " "),
        (
            "direct_no_space",
            "Ohne Leerzeichen",
            "ctrl+shift+space",
            "",
        ),
        ("direct_paragraph", "Absatz", "option+return", r"\n\n"),
        ("direct_line", "Zeile", "option+shift+return", r"\n"),
        ("direct_enter", "Enter senden", "return", "{Enter}"),
        (
            "direct_shift_enter",
            "Shift-Enter senden",
            "shift+return",
            "{Shift+Enter}",
        ),
    ]
    .into_iter()
    .map(|(id, name, shortcut, append)| plain(id, name, shortcut, append, true))
    .collect()
}

#[test]
fn on_macos_six_ends_named_only_by_what_they_do_all_with_context() {
    assert_eq!(macos_ends_in("de"), six_in_german());
    assert_eq!(
        names_of(&macos_ends_in("en")),
        [
            "Space",
            "No space",
            "Paragraph",
            "Line",
            "Send Enter",
            "Send Shift+Enter"
        ]
    );
}

/// The user's decision of 2026-11-26, 22:35: ↩ and ⇧↩ send at once,
/// without ⌥; with ⌥ they append a paragraph or a line and send nothing.
#[test]
fn on_macos_return_sends_at_once_and_option_return_does_not() {
    let ends = macos_ends_in("en");
    let table: Vec<(&str, &str, &str)> = ends
        .iter()
        .map(|end| {
            (
                end.shortcut.as_str(),
                end.name.as_str(),
                end.append_text.as_str(),
            )
        })
        .collect();
    assert_eq!(
        table,
        [
            ("ctrl+space", "Space", " "),
            ("ctrl+shift+space", "No space", ""),
            ("option+return", "Paragraph", r"\n\n"),
            ("option+shift+return", "Line", r"\n"),
            ("return", "Send Enter", "{Enter}"),
            ("shift+return", "Send Shift+Enter", "{Shift+Enter}"),
        ]
    );
    for end in &ends {
        let sends = !crate::append_text::for_value(&end.append_text)
            .keys
            .is_empty();
        assert_eq!(
            sends,
            !end.shortcut.contains("option") && end.shortcut.contains("return"),
            "{}: ↩ without ⌥ sends, with ⌥ it doesn't",
            end.shortcut
        );
    }
}

/// What 0.5.0's stores hold stays what the step to variant b looks for,
/// whatever the factory ends are now.
#[test]
fn the_old_twelve_are_what_a_store_of_0_5_0_holds() {
    let stored: Vec<EndKey> = serde_json::from_value(twelve_stored()).unwrap();
    let unnamed: Vec<EndKey> = stored
        .into_iter()
        .map(|end| EndKey {
            name: String::new(),
            ..end
        })
        .collect();
    assert_eq!(unnamed, old_macos_twelve());
}

#[test]
fn every_language_names_the_six_apart() {
    for locale in crate::tray_i18n::TRANSLATIONS.keys() {
        let ends = macos_ends_in(locale);
        assert_eq!(ends.len(), 6, "{locale}");
        let names = names_of(&ends);
        assert!(
            names
                .iter()
                .all(|name| !name.trim().is_empty() && !name.contains("{{")),
            "{locale}: {names:?}"
        );
        let apart: std::collections::HashSet<_> = names.iter().collect();
        assert_eq!(apart.len(), 6, "{locale}: {names:?}");
    }
}

#[test]
fn on_windows_the_two_ends_stay() {
    let platform = KeyPlatform::Windows;
    let (first, second) = crate::start_keys::factory_combinations_on(platform);
    assert_eq!(
        variant_b_end_keys_on(platform, &FactoryEndNames::for_locale("de")),
        vec![
            plain(PLAIN_ID, "", first, "", false),
            plain(POST_PROCESS_ID, "", second, "", false),
        ]
    );
}

/// Linux (user, 2026-11-28): the second factory combination is the
/// instruction shortcut there, which an end may not share; the end on
/// it did what the first does since variant b, so it went.
#[test]
fn on_linux_one_end_has_the_start_combination() {
    let platform = KeyPlatform::Linux;
    let (first, _) = crate::start_keys::factory_combinations_on(platform);
    assert_eq!(
        variant_b_end_keys_on(platform, &FactoryEndNames::for_locale("de")),
        vec![plain(PLAIN_ID, "", first, "", false)]
    );
}

// ---- Linux' instruction shortcut (user, 2026-11-28) ------------------------
//
// Sidecar note `2026-11-28_1405_auftrag-anweisungstaste-linux`: a store
// from before (0.5.1 had no instruction shortcuts, Dev builds of main
// stored none on Linux) gets the factory instruction shortcut on the
// second factory combination; the end on it goes where it did what the
// first end does; an end of one's own there keeps it, and that layer gets
// no factory instruction shortcut.

const LINUX: KeyPlatform = KeyPlatform::Linux;

fn linux_first() -> &'static str {
    crate::start_keys::factory_combinations_on(LINUX).0
}

fn linux_second() -> &'static str {
    crate::start_keys::factory_combinations_on(LINUX).1
}

/// Linux' two factory ends of before, with `append` and `ctx`.
fn linux_pair(append: &str, ctx: bool) -> Vec<EndKey> {
    vec![
        plain(PLAIN_ID, "", linux_first(), append, ctx),
        plain(POST_PROCESS_ID, "", linux_second(), append, ctx),
    ]
}

/// A Linux store with `ends` in the settings, the defaults and a profile
/// "work" that follows them, its instruction shortcuts `instruction_keys`
/// (`None`: the field isn't stored, as in 0.5.1).
fn linux_store(ends: Vec<EndKey>, instruction_keys: Option<Vec<EndKey>>) -> serde_json::Value {
    let mut s = get_default_settings();
    s.start_keys = crate::start_keys::factory_start_keys_on(LINUX);
    s.hold_keys = crate::start_keys::variant_b_hold_keys_on(LINUX);
    s.end_keys = ends;
    s.instruction_keys = instruction_keys.clone().unwrap_or_default();
    let values = ProfileValues::from_settings(&s);
    s.default_values = Some(values.clone());
    s.profiles = vec![crate::profiles::Profile::new("work", "Arbeit", values)];
    let mut stored = serde_json::to_value(&s).unwrap();
    if instruction_keys.is_none() {
        let unstored = |layer: &mut serde_json::Value| {
            layer.as_object_mut().unwrap().remove("instruction_keys");
        };
        unstored(&mut stored);
        unstored(&mut stored["default_values"]);
        unstored(&mut stored["profiles"][0]["values"]);
    }
    stored
}

/// Every layer's (end shortcuts, instruction shortcuts).
fn layers(s: &AppSettings) -> Vec<(Vec<EndKey>, Vec<EndKey>)> {
    let defaults = s.default_values.as_ref().unwrap();
    vec![
        (s.end_keys.clone(), s.instruction_keys.clone()),
        (defaults.end_keys.clone(), defaults.instruction_keys.clone()),
        (
            s.profiles[0].values.end_keys.clone(),
            s.profiles[0].values.instruction_keys.clone(),
        ),
    ]
}

fn linux_instruction() -> Vec<EndKey> {
    crate::instruction_keys::factory_instruction_keys_on(LINUX)
}

/// Migrates `stored` on Linux; a second read changes nothing.
fn migrated_on_linux(stored: &serde_json::Value) -> AppSettings {
    let mut s = read(stored);
    assert!(migrate_on(&mut s, stored, LINUX));
    let written = serde_json::to_value(&s).unwrap();
    let mut again = read(&written);
    assert!(!migrate_on(&mut again, &written, LINUX), "once only");
    assert_eq!(layers(&again), layers(&s));
    s
}

#[test]
fn a_linux_store_of_0_5_1_gets_the_instruction_key_and_loses_the_second_end() {
    let s = migrated_on_linux(&linux_store(linux_pair("", false), None));
    for (ends, instructions) in layers(&s) {
        assert_eq!(ends, vec![plain(PLAIN_ID, "", linux_first(), "", false)]);
        assert_eq!(instructions, linux_instruction());
    }
}

#[test]
fn a_linux_dev_store_without_instruction_keys_gets_the_factory_one_once() {
    let s = migrated_on_linux(&linux_store(linux_pair("", false), Some(Vec::new())));
    for (ends, instructions) in layers(&s) {
        assert_eq!(ends.len(), 1);
        assert_eq!(instructions, linux_instruction());
    }
    // Deleted later: it stays deleted.
    let mut deleted = s.clone();
    deleted.instruction_keys.clear();
    if let Some(defaults) = deleted.default_values.as_mut() {
        defaults.instruction_keys.clear();
    }
    deleted.profiles[0].values.instruction_keys.clear();
    let stored = serde_json::to_value(&deleted).unwrap();
    let mut again = read(&stored);
    assert!(!migrate_on(&mut again, &stored, LINUX));
    assert!(layers(&again).iter().all(|(_, keys)| keys.is_empty()));
}

#[test]
fn a_linux_pair_carried_over_with_the_same_values_loses_its_second_end_too() {
    let s = migrated_on_linux(&linux_store(linux_pair(" ", true), None));
    for (ends, instructions) in layers(&s) {
        assert_eq!(ends, vec![plain(PLAIN_ID, "", linux_first(), " ", true)]);
        assert_eq!(instructions, linux_instruction());
    }
}

#[test]
fn a_linux_end_of_ones_own_on_the_second_combination_keeps_it() {
    let mut own = linux_pair("", false);
    own[1].append_text = r"\n".to_string();
    let s = migrated_on_linux(&linux_store(own.clone(), None));
    for (ends, instructions) in layers(&s) {
        assert_eq!(ends, own);
        assert!(instructions.is_empty(), "{instructions:?}");
    }
}

#[test]
fn a_linux_profile_whose_own_end_has_the_second_combination_switches_the_instruction_key_off() {
    let mut stored = linux_store(linux_pair("", false), None);
    // The profile's second end is its own, with a line break.
    let mut own = linux_pair("", false);
    own[1].append_text = r"\n".to_string();
    stored["profiles"][0]["values"]["end_keys"] = serde_json::to_value(&own).unwrap();
    stored["profiles"][0]["own_entries"] =
        serde_json::json!({ "end_keys": { "own": [POST_PROCESS_ID], "off": [] } });
    let s = migrated_on_linux(&stored);
    let defaults = s.default_values.as_ref().unwrap();
    assert_eq!(defaults.instruction_keys, linux_instruction());
    let work = &s.profiles[0];
    assert_eq!(work.values.end_keys, own);
    assert!(work.values.instruction_keys.is_empty());
    assert!(
        work.own_entries["instruction_keys"]
            .off
            .contains(crate::instruction_keys::LINUX_FACTORY_ID),
        "{:?}",
        work.own_entries
    );
    // The defaults don't bring it back.
    let mut after = s.clone();
    crate::profile_layers::propagate(&mut after);
    assert!(after.profiles[0].values.instruction_keys.is_empty());
    assert_eq!(after.profiles[0].values.end_keys, own);
}

/// A profile file of 0.5.1 from Linux, with the old pair of ends and no
/// instruction shortcuts, imports as the store reads: one end and the
/// factory instruction shortcut, so its ends can be changed afterwards.
#[test]
fn a_linux_import_of_0_5_1_gets_the_instruction_key_as_the_store_does() {
    let old = ProfileValues {
        start_keys: crate::start_keys::factory_start_keys_on(LINUX),
        hold_keys: crate::start_keys::variant_b_hold_keys_on(LINUX),
        end_keys: linux_pair("", false),
        ..ProfileValues::default()
    };
    let mut file_values = serde_json::to_value(&old).unwrap();
    file_values
        .as_object_mut()
        .unwrap()
        .remove("instruction_keys");
    let file = serde_saphyr::to_string(&serde_json::json!({
        "version": 1,
        "profile": { "id": "w", "name": "W", "values": file_values }
    }))
    .unwrap();
    let mut imported = old.clone();
    prepare_import_on(&file, &mut imported, LINUX);
    assert_eq!(
        imported.end_keys,
        vec![plain(PLAIN_ID, "", linux_first(), "", false)]
    );
    assert_eq!(imported.instruction_keys, linux_instruction());
}

#[test]
fn the_linux_step_leaves_other_systems_alone() {
    let (first, second) = crate::start_keys::factory_combinations_on(KeyPlatform::Windows);
    let mut s = get_default_settings();
    s.end_keys = vec![
        plain(PLAIN_ID, "", first, "", false),
        plain(POST_PROCESS_ID, "", second, "", false),
    ];
    s.instruction_keys = Vec::new();
    let stored = serde_json::to_value(&s).unwrap();
    let mut again = read(&stored);
    migrate_on(&mut again, &stored, KeyPlatform::Windows);
    assert_eq!(again.end_keys.len(), 2);
    assert!(again.instruction_keys.is_empty());
}

// ---- How it ends after an instruction key ----------------------------------

fn with_instruction_key() -> ProfileValues {
    let mut values = values_with(builtin("", false));
    values.instruction_keys = vec![plain("tab", "", "tab", " ", true)];
    values
}

#[test]
fn a_held_instruction_key_ends_with_its_values() {
    let values = with_instruction_key();
    assert_eq!(
        resolve(
            &values,
            &EndChoice::Instruction("tab".to_string()),
            "start_key:start"
        ),
        plain("instruction:tab", "", "tab", " ", true)
    );
    assert_eq!(
        find_end(&values, "instruction:tab"),
        Some(plain("instruction:tab", "", "tab", " ", true)),
        "a redo finds it by its History id"
    );
}

#[test]
fn an_end_after_an_instruction_key_is_the_inner_end() {
    let values = with_instruction_key();
    let inner = EndChoice::Key(POST_PROCESS_ID.to_string());
    assert_eq!(
        resolve(
            &values,
            &EndChoice::AfterInstructionKey(Box::new(inner.clone())),
            "start_key:start"
        ),
        resolve(&values, &inner, "start_key:start")
    );
}

#[test]
fn an_end_knows_whether_an_instruction_key_came_before_it() {
    let key = EndChoice::Key("x".to_string());
    assert!(!key.after_instruction_key());
    assert!(!EndChoice::Start("s".to_string()).after_instruction_key());
    assert!(!EndChoice::Held("h".to_string()).after_instruction_key());
    assert!(EndChoice::Instruction("tab".to_string()).after_instruction_key());
    let after = key.clone().with_instruction_key();
    assert_eq!(after, EndChoice::AfterInstructionKey(Box::new(key)));
    assert!(after.after_instruction_key());
    assert_eq!(after.clone().with_instruction_key(), after, "not twice");
    let held = EndChoice::Instruction("tab".to_string());
    assert_eq!(held.clone().with_instruction_key(), held);
}

#[test]
fn an_end_by_holding_from_before_hold_shortcuts_is_the_hold_key_in_its_place() {
    let mut values = values_with(builtin("", false));
    values.hold_keys = vec![
        plain("first", "", "f13", "a", false),
        plain("second", "", "f14", "b", false),
    ];
    assert_eq!(
        find_end(&values, "held:transcribe").map(|end| end.id),
        Some("hold:first".to_string())
    );
    assert_eq!(
        find_end(&values, "held:transcribe_with_post_process").map(|end| end.id),
        Some("hold:second".to_string())
    );
}

// ---- The step to variant b ------------------------------------------------

/// A current store whose ends and hold shortcuts are the factory ones of
/// before variant b.
fn store_before_variant_b() -> serde_json::Value {
    let mut stored = serde_json::to_value(get_default_settings()).unwrap();
    stored["end_keys"] = twelve_stored();
    stored["hold_keys"] = r_holds_stored();
    stored["app_language"] = serde_json::json!("de");
    stored
}

#[test]
fn the_twelve_factory_ends_become_the_six_named_by_what_they_do() {
    let stored = store_before_variant_b();
    let mut s = read(&stored);
    assert!(migrate_on(&mut s, &stored, KeyPlatform::Macos));
    assert_eq!(s.end_keys, six_in_german());
}

/// The names don't count, as they were written in the language of the
/// first start; the six take the new ones (migration may stay cheap).
#[test]
fn a_factory_list_with_names_of_its_own_takes_the_new_names() {
    let mut stored = store_before_variant_b();
    stored["end_keys"][0]["name"] = serde_json::json!("Mein Leerzeichen");
    let mut s = read(&stored);
    migrate_on(&mut s, &stored, KeyPlatform::Macos);
    assert_eq!(s.end_keys, six_in_german());
}

#[test]
fn a_list_of_ones_own_keeps_its_ends_without_the_box() {
    let mut stored = store_before_variant_b();
    stored["end_keys"][3]["append_text"] = serde_json::json!(r"\n\n\n");
    let mut s = read(&stored);
    migrate_on(&mut s, &stored, KeyPlatform::Macos);
    assert_eq!(s.end_keys.len(), 12);
    assert_eq!(s.end_keys[3].append_text, r"\n\n\n");
    assert_eq!(s.end_keys[6].id, "post_space");
}

/// The box of before variant b (`post_process`, set on the ⌥ ends and
/// the second hold shortcut) stays dead: the box of 2026-12-06 has a
/// name of its own (sidecar qa 2026-12-06_0545, section 3), and a
/// rewritten store drops the old one.
#[test]
fn the_old_box_does_not_come_back_as_the_new_one() {
    let mut stored = store_before_variant_b();
    assert_eq!(stored["end_keys"][6]["post_process"], true, "the input");
    assert_eq!(stored["hold_keys"][1]["post_process"], true, "the input");
    // Lists of one's own, which keep their ends.
    stored["end_keys"][3]["append_text"] = serde_json::json!(r"\n\n\n");
    stored["hold_keys"][1]["append_text"] = serde_json::json!(r"\n");
    let mut s = read(&stored);
    migrate_on(&mut s, &stored, KeyPlatform::Macos);
    assert_eq!(s.end_keys.len(), 12);
    assert!(s
        .end_keys
        .iter()
        .chain(s.hold_keys.iter())
        .all(|end| !end.post_processes));
    let mut written = serde_json::to_value(&s).unwrap();
    assert!(written["end_keys"][6].get("post_process").is_none());
    assert!(written["hold_keys"][1].get("post_process").is_none());
    // The new box is kept.
    written["end_keys"][6]["post_processes"] = serde_json::json!(true);
    let again = read(&written);
    assert!(again.end_keys[6].post_processes);
}

/// Until 2026-12-16 no factory end or hold shortcut had the box, on any
/// system (the user's decision of 2026-12-06: factory lists unchanged);
/// since then a new installation's one end has it, and no hold shortcut.
#[test]
fn only_the_new_installations_end_has_the_box() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let ends = variant_b_end_keys_on(platform, &FactoryEndNames::default());
        let holds = crate::start_keys::variant_b_hold_keys_on(platform);
        assert!(
            ends.iter()
                .chain(holds.iter())
                .all(|end| !end.post_processes),
            "{platform:?}"
        );
        assert!(factory_end_keys_on(platform)
            .iter()
            .all(|end| end.post_processes));
        assert!(crate::start_keys::factory_hold_keys_on(platform)
            .iter()
            .all(|hold| !hold.post_processes));
    }
}

#[test]
fn the_factory_hold_shortcuts_of_before_become_the_new_ones() {
    let stored = store_before_variant_b();
    let mut s = read(&stored);
    migrate_on(&mut s, &stored, KeyPlatform::Macos);
    assert_eq!(
        s.hold_keys,
        crate::start_keys::variant_b_hold_keys_on(KeyPlatform::Macos)
    );
    let mut own = store_before_variant_b();
    own["hold_keys"][1]["append_text"] = serde_json::json!(r"\n");
    let mut s = read(&own);
    migrate_on(&mut s, &own, KeyPlatform::Macos);
    assert_eq!(
        s.hold_keys
            .iter()
            .map(|hold| (hold.id.as_str(), hold.append_text.as_str()))
            .collect::<Vec<_>>(),
        vec![("hold_direct", " "), ("hold_post", r"\n")],
        "a list of one's own stays"
    );
}

#[test]
fn every_layer_takes_the_step_and_a_second_read_writes_nothing() {
    let mut stored = store_before_variant_b();
    let mut defaults = serde_json::to_value(ProfileValues::default()).unwrap();
    defaults["end_keys"] = twelve_stored();
    defaults["hold_keys"] = r_holds_stored();
    let mut work = defaults.clone();
    work["selected_language"] = serde_json::json!("en");
    stored["default_values"] = defaults;
    stored["active_profile_id"] = serde_json::json!("default");
    stored["profiles"] = serde_json::json!([{
        "id": "work", "name": "Arbeit", "apps": [], "values": work,
        "own": ["selected_language"], "own_entries": {}
    }]);
    let mut s = read(&stored);
    assert!(migrate_on(&mut s, &stored, KeyPlatform::Macos));
    let defaults = s.default_values.clone().unwrap();
    assert_eq!(defaults.end_keys, six_in_german());
    assert_eq!(s.profiles[0].values.end_keys, six_in_german());
    assert_eq!(
        s.profiles[0].values.hold_keys,
        crate::start_keys::variant_b_hold_keys_on(KeyPlatform::Macos)
    );
    let written = serde_json::to_value(&s).unwrap();
    let mut again = read(&written);
    assert!(!migrate_on(&mut again, &written, KeyPlatform::Macos));
    assert_eq!(again.end_keys, s.end_keys);
    assert_eq!(again.profiles, s.profiles);
}

// ---- Real stores (review finding 22) ---------------------------------------

/// Every end and hold shortcut of every layer of `settings`: the values in
/// use, the defaults and each profile.
fn every_end_and_hold(settings: &AppSettings) -> Vec<&EndKey> {
    let mut all: Vec<&EndKey> = settings
        .end_keys
        .iter()
        .chain(settings.hold_keys.iter())
        .collect();
    if let Some(defaults) = &settings.default_values {
        all.extend(defaults.end_keys.iter().chain(defaults.hold_keys.iter()));
    }
    for profile in &settings.profiles {
        all.extend(
            profile
                .values
                .end_keys
                .iter()
                .chain(profile.values.hold_keys.iter()),
        );
    }
    all
}

/// The entries of end and hold lists anywhere in `value` that hold the old
/// box `post_process` set.
fn old_boxes_set(value: &serde_json::Value) -> usize {
    match value {
        serde_json::Value::Object(map) => map
            .iter()
            .map(|(key, inner)| match (key.as_str(), inner) {
                ("end_keys" | "hold_keys", serde_json::Value::Array(list)) => list
                    .iter()
                    .filter(|entry| entry["post_process"] == serde_json::json!(true))
                    .count(),
                _ => old_boxes_set(inner),
            })
            .sum(),
        serde_json::Value::Array(list) => list.iter().map(old_boxes_set).sum(),
        _ => 0,
    }
}

/// Copies of real stores written by earlier versions (review finding 22 of
/// sidecar reviews/architektur/001_review_2026-12-05_0400): every one loads
/// and migrates as the app does (`settings::load`), no end or hold shortcut
/// comes out with the box "Post-process" of 2026-12-06 set, even where the
/// store held the old box `post_process` set, the written store holds the
/// old box no more, and a second load writes nothing. The stores hold API
/// keys, so they stay outside the repository: `DANYWHERE_REAL_STORES` names
/// a folder of them, each the settings alone (without the store's wrapper
/// "settings"). Prints only counts. Run by hand:
///
/// `DANYWHERE_REAL_STORES=<folder> cargo test --workspace --lib
/// real_stores -- --ignored --nocapture`
#[test]
#[ignore = "needs DANYWHERE_REAL_STORES"]
fn real_stores_keep_no_box_alive() {
    let Some(folder) = std::env::var_os("DANYWHERE_REAL_STORES") else {
        panic!("DANYWHERE_REAL_STORES names no folder");
    };
    let mut paths: Vec<_> = std::fs::read_dir(&folder)
        .expect("the folder")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no stores in the folder");
    let mut with_old_box = 0;
    for path in &paths {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let stored: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).expect("JSON");
        let old = old_boxes_set(&stored);
        with_old_box += usize::from(old > 0);
        let file = crate::settings::testing::MemoryFile::holding(stored);
        let settings = crate::settings::load(&file);
        let entries = every_end_and_hold(&settings);
        let set = entries.iter().filter(|end| end.post_processes).count();
        assert_eq!(set, 0, "{name}: the box came out set");
        let written = file.stored().expect("a store");
        assert_eq!(old_boxes_set(&written), 0, "{name}: the old box stayed");
        let writes = file.writes();
        let again = crate::settings::load(&file);
        assert_eq!(file.writes(), writes, "{name}: a second load wrote");
        assert_eq!(
            serde_json::to_value(&again).unwrap(),
            serde_json::to_value(&settings).unwrap(),
            "{name}: a second load changed it"
        );
        println!(
            "{name}: {} layers, {} end and hold shortcuts, old box set on {old}, writes {writes}",
            1 + usize::from(settings.default_values.is_some()) + settings.profiles.len(),
            entries.len(),
        );
    }
    println!(
        "{} stores, {with_old_box} with the old box set: none comes back",
        paths.len()
    );
}

// ---- The collected context's box --------------------------------------

/// The profile with an end shortcut of its own the tests of the box use.
const MAIL: &str = "profile_1795300000001";
/// That end shortcut.
const MAIL_END: &str = "end_1795307930035";

/// Every shortcut of `values` a dictation can end with: its end, hold and
/// instruction shortcuts.
fn every_shortcut(values: &ProfileValues) -> Vec<&EndKey> {
    values
        .end_keys
        .iter()
        .chain(&values.hold_keys)
        .chain(&values.instruction_keys)
        .collect()
}

/// `value` without the field `send_collected_context` anywhere, as a store
/// or a profile's file from before it holds it.
fn from_before_the_box(value: &mut serde_json::Value) -> usize {
    match value {
        serde_json::Value::Object(map) => {
            let here = usize::from(map.remove("send_collected_context").is_some());
            here + map.values_mut().map(from_before_the_box).sum::<usize>()
        }
        serde_json::Value::Array(items) => items.iter_mut().map(from_before_the_box).sum(),
        _ => 0,
    }
}

/// A new installation's settings with the profile [`MAIL`], whose end
/// shortcut [`MAIL_END`] is its own.
fn with_mail_profile() -> AppSettings {
    let mut settings = get_default_settings();
    crate::profiles::ensure_profiles(&mut settings);
    let mail = crate::profiles::profile_for_test(&settings, MAIL, "Mail", |values| {
        values.end_keys.push(EndKey {
            send_collected_context: true,
            ..end(MAIL_END, "Senden", "ctrl+shift+f9", "{Enter}", true)
        });
    });
    settings.profiles.push(mail);
    settings
}

/// Each layer's values with its name: the flat ones, the defaults' and
/// every profile's.
fn value_layers(settings: &AppSettings) -> Vec<(String, ProfileValues)> {
    let mut layers = vec![
        ("flat".to_string(), ProfileValues::from_settings(settings)),
        (
            "defaults".to_string(),
            crate::profiles::default_values(settings),
        ),
    ];
    for profile in &settings.profiles {
        layers.push((profile.id.clone(), profile.values.clone()));
    }
    layers
}

/// What each profile holds as its own.
fn owned(settings: &AppSettings) -> Vec<String> {
    settings
        .profiles
        .iter()
        .map(|profile| {
            format!(
                "{}: {:?} {:?}",
                profile.id, profile.own, profile.own_entries
            )
        })
        .collect()
}

#[test]
fn every_new_shortcut_sends_the_collected_context() {
    assert!(EndKey::default().send_collected_context);
    let settings = with_mail_profile();
    for (layer, values) in value_layers(&settings) {
        let shortcuts = every_shortcut(&values);
        assert!(!shortcuts.is_empty(), "{layer}");
        for shortcut in shortcuts {
            assert!(shortcut.send_collected_context, "{layer}: {shortcut:?}");
        }
    }
}

#[test]
fn a_store_from_before_the_box_sends_the_collected_context_with_every_shortcut() {
    use crate::settings::testing::MemoryFile;
    let settings = with_mail_profile();
    let stored = serde_json::to_value(&settings).unwrap();
    let current = MemoryFile::holding(stored.clone());
    let as_stored = crate::settings::load(&current);

    let mut older = stored;
    assert!(from_before_the_box(&mut older) > 5, "{older}");
    let file = MemoryFile::holding(older);
    let read = crate::settings::load(&file);
    for (layer, values) in value_layers(&read) {
        for shortcut in every_shortcut(&values) {
            assert!(shortcut.send_collected_context, "{layer}: {shortcut:?}");
        }
    }
    // The profile's own entry is still its own, and nothing else became so.
    assert_eq!(owned(&read), owned(&as_stored));
    assert_eq!(
        serde_json::to_value(&read).unwrap(),
        serde_json::to_value(&as_stored).unwrap()
    );
    // The field alone writes nothing, and a second load changes nothing.
    assert_eq!(file.writes(), current.writes());
    let writes = file.writes();
    let again = crate::settings::load(&file);
    assert_eq!(file.writes(), writes);
    assert_eq!(
        serde_json::to_value(&again).unwrap(),
        serde_json::to_value(&read).unwrap()
    );
}

#[test]
fn a_profile_file_from_before_the_box_sends_the_collected_context_and_couples() {
    use crate::profile_transfer::{
        apply_import, export_text, prepare_import_values, read_import, KeyConflictChoice,
    };
    let settings = with_mail_profile();
    let yaml = export_text(&settings, MAIL, None).expect("export");
    let mut file: serde_json::Value = serde_saphyr::from_str(&yaml).expect("reads");
    assert!(from_before_the_box(&mut file) > 0, "{yaml}");
    let older = serde_saphyr::to_string(&file).expect("writes");

    let import = |text: &str| {
        let (mut profile, key) = read_import(text, None).expect("import");
        let mut into = settings.clone();
        prepare_import_values(text, &mut profile.values, &into);
        let imported = apply_import(
            &mut into,
            profile,
            key,
            KeyConflictChoice::Keep,
            "Standard",
            1_795_300_000_002,
        )
        .profile
        .expect("a profile");
        (imported.own, imported.own_entries, imported.values)
    };
    let (own, own_entries, values) = import(&older);
    for shortcut in every_shortcut(&values) {
        assert!(shortcut.send_collected_context, "{shortcut:?}");
    }
    let (own_now, own_entries_now, _) = import(&yaml);
    assert_eq!((own, own_entries), (own_now, own_entries_now));
}

#[test]
fn a_profile_that_keeps_the_collected_context_home_keeps_that_when_the_defaults_change() {
    use crate::profile_layers::{set_entry, set_value, Scope};
    let mut settings = with_mail_profile();
    // Mail keeps it home with the first end of the defaults.
    let first = crate::profiles::default_values(&settings).end_keys[0].clone();
    let home = EndKey {
        send_collected_context: false,
        ..first.clone()
    };
    set_entry(
        &mut settings,
        &Scope::Profile {
            id: MAIL.to_string(),
        },
        "end_keys",
        &first.id,
        serde_json::to_value(&home).unwrap(),
    )
    .expect("set in the profile");
    // The defaults change that end and the context's box of every end.
    let mut ends = crate::profiles::default_values(&settings).end_keys;
    for end in &mut ends {
        end.append_text = r"\n".to_string();
        end.send_collected_context = true;
    }
    set_value(
        &mut settings,
        &Scope::Defaults,
        "end_keys",
        serde_json::to_value(&ends).unwrap(),
    )
    .expect("set in the defaults");
    let mail = crate::profiles::values_of(&settings, MAIL).expect("mail");
    let kept = mail
        .end_keys
        .iter()
        .find(|end| end.id == first.id)
        .expect("the first end");
    assert!(!kept.send_collected_context);
    // Its own end stays as it was too, and the defaults have it on.
    assert!(mail
        .end_keys
        .iter()
        .find(|end| end.id == MAIL_END)
        .is_some_and(|end| end.send_collected_context));
    assert!(crate::profiles::default_values(&settings)
        .end_keys
        .iter()
        .all(|end| end.send_collected_context));
}

mod beginner;

// --- without Accessibility, the factory ends that press a key follow
// DanyWhere's input source (its input method lets their own key through,
// `input_method_catch`) ---

fn macos_factory(names: &FactoryEndNames) -> Vec<EndKey> {
    variant_b_end_keys_on(KeyPlatform::Macos, names)
}

fn presses_no_key(ends: &[EndKey]) -> Vec<EndKey> {
    ends.iter()
        .filter(|end| {
            crate::append_text::for_value(&end.append_text)
                .keys
                .is_empty()
        })
        .cloned()
        .collect()
}

#[test]
fn without_the_input_source_the_factory_ends_that_press_a_key_go() {
    let names = FactoryEndNames::for_locale("de");
    let mut ends = macos_factory(&names);
    assert!(follow_input_method_on(
        KeyPlatform::Macos,
        &mut ends,
        false,
        &names
    ));
    assert_eq!(ends, presses_no_key(&macos_factory(&names)));
    assert_eq!(ends.len(), 4);
    // Gone already: nothing changes.
    assert!(!follow_input_method_on(
        KeyPlatform::Macos,
        &mut ends,
        false,
        &names
    ));
}

#[test]
fn with_the_input_source_the_factory_ends_stay() {
    let names = FactoryEndNames::for_locale("de");
    let mut ends = macos_factory(&names);
    assert!(!follow_input_method_on(
        KeyPlatform::Macos,
        &mut ends,
        true,
        &names
    ));
    assert_eq!(ends, macos_factory(&names));
}

#[test]
fn the_input_source_added_later_brings_them_back_in_their_place() {
    let names = FactoryEndNames::for_locale("de");
    let mut ends = presses_no_key(&macos_factory(&names));
    // The four that stayed keep the names they have, typed or not.
    ends[2].name = "Absatz, meiner".into();
    assert!(follow_input_method_on(
        KeyPlatform::Macos,
        &mut ends,
        true,
        &names
    ));
    let mut expected = macos_factory(&names);
    expected[2].name = "Absatz, meiner".into();
    assert_eq!(ends, expected);
    assert_eq!(
        ends.iter().map(|end| end.id.as_str()).collect::<Vec<_>>(),
        [
            "direct_space",
            "direct_no_space",
            "direct_paragraph",
            "direct_line",
            "direct_enter",
            "direct_shift_enter",
        ]
    );
    // And removed again, they go again.
    assert!(follow_input_method_on(
        KeyPlatform::Macos,
        &mut ends,
        false,
        &names
    ));
    assert_eq!(ends.len(), 4);
    assert_eq!(ends[2].name, "Absatz, meiner");
}

#[test]
fn a_users_own_list_and_a_new_installations_never_follow() {
    let names = FactoryEndNames::for_locale("en");
    let mut own = presses_no_key(&macos_factory(&names));
    own[0].append_text = "  ".into();
    let before = own.clone();
    assert!(!follow_input_method_on(
        KeyPlatform::Macos,
        &mut own,
        true,
        &names
    ));
    assert_eq!(own, before);
    let mut fewer = presses_no_key(&macos_factory(&names));
    fewer.pop();
    let before = fewer.clone();
    assert!(!follow_input_method_on(
        KeyPlatform::Macos,
        &mut fewer,
        true,
        &names
    ));
    assert_eq!(fewer, before);
    for added in [false, true] {
        let mut new = factory_end_keys_on(KeyPlatform::Macos);
        assert!(!follow_input_method_on(
            KeyPlatform::Macos,
            &mut new,
            added,
            &names
        ));
        assert_eq!(new, factory_end_keys_on(KeyPlatform::Macos));
    }
}

#[test]
fn elsewhere_no_factory_end_presses_a_key_and_nothing_follows() {
    let names = FactoryEndNames::default();
    for platform in [KeyPlatform::Windows, KeyPlatform::Linux] {
        for added in [false, true] {
            let mut ends = variant_b_end_keys_on(platform, &names);
            assert!(!follow_input_method_on(platform, &mut ends, added, &names));
            assert_eq!(ends, variant_b_end_keys_on(platform, &names));
        }
    }
}

#[test]
fn the_ends_dont_follow_while_a_persons_changed_workflow_applies() {
    use crate::workflow::{edit::Edit, stored};
    let platform = crate::settings::system_platform();
    let mut settings = crate::accessibility_choice::testing::settings_without_accessibility();
    settings.end_keys = macos_factory(&FactoryEndNames::for_locale(&settings.app_language));
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    let _ = stored::settle(&mut settings, platform, None);
    // The lists' own workflow: they follow.
    let four = following_input_method(&settings, false, KeyPlatform::Macos).unwrap();
    assert_eq!(four.len(), 4);
    assert_eq!(
        following_input_method(&settings, true, KeyPlatform::Macos),
        None
    );
    let hold_ms = settings.hold_threshold_ms + 100;
    stored::edit_layer(
        &mut settings,
        crate::profiles::DEFAULT_PROFILE_ID,
        &Edit::SetHoldMs { ms: hold_ms },
        platform,
    )
    .unwrap();
    let _ = stored::settle(&mut settings, platform, None);
    assert!(!stored::lossless(settings.workflow.as_ref().unwrap()));
    for added in [false, true] {
        assert_eq!(
            following_input_method(&settings, added, KeyPlatform::Macos),
            None,
            "{added}"
        );
    }
}

#[test]
fn the_ends_dont_follow_where_that_would_replace_another_profiles_changed_workflow() {
    use crate::workflow::{edit::Edit, stored};
    let platform = crate::settings::system_platform();
    let mut settings = crate::accessibility_choice::testing::settings_without_accessibility();
    settings.end_keys = macos_factory(&FactoryEndNames::for_locale(&settings.app_language));
    let defaults = ProfileValues::from_settings(&settings);
    settings.default_values = Some(defaults.clone());
    let (in_use, changed) = ("profile_1795300000001", "profile_1795300000002");
    settings.profiles = vec![
        crate::profiles::Profile::new(in_use, "In use", defaults.clone()),
        crate::profiles::Profile::new(changed, "Changed", defaults),
    ];
    settings.active_profile_id = in_use.to_string();
    let _ = stored::settle(&mut settings, platform, None);
    // Every workflow is the lists': they follow.
    assert!(following_input_method(&settings, false, KeyPlatform::Macos).is_some());
    let hold_ms = settings.hold_threshold_ms + 100;
    stored::edit_layer(
        &mut settings,
        changed,
        &Edit::SetHoldMs { ms: hold_ms },
        platform,
    )
    .unwrap();
    let _ = stored::settle(&mut settings, platform, None);
    let theirs = stored::of_layer(&settings, changed).cloned().unwrap();
    assert!(!stored::lossless(&theirs));
    assert!(stored::lossless(settings.workflow.as_ref().unwrap()));
    for added in [false, true] {
        let mut settings = settings.clone();
        if added {
            settings.end_keys = presses_no_key(&settings.end_keys);
        }
        // Stored as every change of the flat values is.
        if let Some(ends) = following_input_method(&settings, added, KeyPlatform::Macos) {
            settings.end_keys = ends;
            let _ = crate::profile_layers::route_flat(&mut settings);
            let _ = stored::settle_after_change(&mut settings, platform, None);
        }
        assert_eq!(
            stored::of_layer(&settings, changed),
            Some(&theirs),
            "added: {added}"
        );
    }
}

/// A box a person drew on another key has a binding of its own, which still
/// says whose end or instruction it is.
#[test]
fn the_binding_of_a_box_names_its_entry() {
    use crate::instruction_keys;
    let key = |id: &str| EndChoice::Key(id.to_string());
    let of_box = binding_id_of_box(&key("return"), "x7");
    assert_eq!(of_box, "end_key:return#box:x7");
    assert_ne!(of_box, binding_id_of_box(&key("return"), "x8"));
    assert_eq!(end_id_of(&of_box), Some("return"));
    assert_eq!(end_id_of("end_key:return"), Some("return"));
    let released = EndChoice::Held("x".to_string());
    assert_eq!(end_id_of(&binding_id_of_box(&released, "x7")), Some(""));
    let of_box = instruction_keys::binding_id_of_box("tab", "x7");
    assert_eq!(instruction_keys::instruction_id_of(&of_box), Some("tab"));
    assert_eq!(end_id_of(&of_box), None);
}

/// A recording of a start key a person added on the page that a service
/// ends ("Copy Last Transcript" during a recording) ends as the first start
/// key's does, which is what its signs say from its start on too.
#[test]
fn a_start_added_on_the_page_ended_by_no_key_ends_as_the_first_start_key_does() {
    let mut values = values_with(vec![
        end("polish", "", "space", "", true),
        end("plain", "", "ctrl+space", "", true),
    ]);
    values.end_keys[0].post_processes = true;
    values.start_keys = vec![StartKey {
        id: "first".to_string(),
        shortcut: "ctrl+space".to_string(),
    }];
    let added = crate::workflow::decide::binding_of_exit("w1");
    let by_no_key = |id: &str| EndChoice::Start(id.to_string()).by_no_key();
    let first = resolve(&values, &by_no_key("first"), "start_key:first");
    assert_eq!(first.id, "plain");
    assert_eq!(expected_end(&values, &added).id, first.id);
    assert_eq!(resolve(&values, &by_no_key(&added), &added).id, first.id);
}

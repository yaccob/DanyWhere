//! A fault in what is in use: the flat fields hold the values of the
//! profile in use, so each of them stands in the store twice, and a fault
//! in either copy must not reach the person's defaults or another profile.

use super::*;
use crate::profile_layers::LIST_FIELDS;
use crate::profiles::ProfileValues;

/// Where a test puts the fault: in the profile in use, in its flat copy,
/// or in both.
#[derive(Debug, Clone, Copy)]
enum Copies {
    Profile,
    Flat,
    Both,
}

const ALL_COPIES: [Copies; 3] = [Copies::Profile, Copies::Flat, Copies::Both];

/// `store` with `field` of the second profile changed by `fault` where
/// `copies` say.
fn broken_in(store: &Value, field: &str, copies: Copies, fault: impl Fn(&mut Value)) -> Value {
    let mut broken = store.clone();
    if matches!(copies, Copies::Profile | Copies::Both) {
        fault(&mut second_values(&mut broken)[field]);
    }
    if matches!(copies, Copies::Flat | Copies::Both) {
        fault(flat_mut(&mut broken, field));
    }
    broken
}

/// What a fault in the profile in use may change: nothing of the defaults
/// and of the first and third profile; the flat fields equal the values of
/// the profile in use; a second load changes nothing. The loaded settings,
/// or what went wrong.
fn only_the_second_may_change(base: &Value, broken: &Value) -> Result<AppSettings, String> {
    if serde_json::from_value::<AppSettings>(broken.clone()).is_ok() {
        return Err("the fault reads".into());
    }
    let (once, _) = loaded_with(&facts(), Some(broken.clone()));
    let json = as_json(&once);
    let mut wrong = Vec::new();
    if json["default_values"] != base["default_values"] {
        wrong.push("default_values".to_string());
    }
    for index in [0, 2] {
        if json["profiles"][index] != base["profiles"][index] {
            wrong.push(format!("profiles[{index}]"));
        }
    }
    if once.active_profile_id != SECOND {
        wrong.push("the profile in use".into());
    }
    // The flat copy of the workflow is the one that applies: a profile that
    // follows the defaults' holds none of its own.
    let in_use_values = profiles::active_profile(&once).map(|in_use| {
        let mut values = in_use.values.clone();
        values.workflow = crate::workflow::stored::of_layer(&once, &in_use.id).cloned();
        values
    });
    match in_use_values {
        Some(values) if values == ProfileValues::from_settings(&once) => {}
        _ => wrong.push("the flat fields".into()),
    }
    let (twice, changed) = loaded_with(&facts(), Some(json.clone()));
    if changed || as_json(&twice) != json {
        wrong.push("a second load".into());
    }
    if wrong.is_empty() {
        Ok(once)
    } else {
        Err(wrong.join(", "))
    }
}

// ---- Every value, in each copy ---------------------------------------------

/// Values of kinds a field may not read: each field is tried with those it
/// can't.
fn unreadable_shapes() -> [Value; 4] {
    [
        unreadable_object(),
        json!("from-the-future-4711"),
        unreadable(),
        json!(-47.11),
    ]
}

#[test]
fn every_value_unreadable_in_either_copy_reaches_neither_the_defaults_nor_other_profiles() {
    let base = in_use_store();
    let expected = as_json(&load(&base));
    let mut failed = Vec::new();
    let mut tried = 0;
    for field in profiles::value_names() {
        for copies in ALL_COPIES {
            for shape in unreadable_shapes() {
                let broken = broken_in(&base, field, copies, |value| {
                    *value = shape.clone();
                });
                if serde_json::from_value::<AppSettings>(broken.clone()).is_ok() {
                    // A shape the field reads.
                    continue;
                }
                tried += 1;
                match only_the_second_may_change(&base, &broken) {
                    Err(wrong) => failed.push(format!("{field} {copies:?} {shape}: {wrong}")),
                    Ok(loaded) => {
                        let second = &loaded.profiles[1];
                        let fine = match copies {
                            // The other copy is read: nothing is lost.
                            Copies::Profile => as_json(&loaded) == expected,
                            // Only the whole app's shortcuts have no other
                            // copy than the flat one.
                            Copies::Flat if field == "bindings" => {
                                let mut expected = expected.clone();
                                super::with_factory_app_keys(
                                    &mut expected,
                                    &as_json(&get_default_settings_for(&super::facts())),
                                );
                                as_json(&loaded) == as_json(&load(&expected))
                            }
                            Copies::Flat => as_json(&loaded) == expected,
                            // Neither: it follows the person's defaults again.
                            Copies::Both => {
                                let values = serde_json::to_value(&second.values).expect("values");
                                values[field] == base["default_values"][field]
                                    && !second.own.contains(field)
                                    && !second.own_entries.contains_key(field)
                            }
                        };
                        if !fine {
                            failed.push(format!("{field} {copies:?} {shape}: the second profile"));
                        }
                    }
                }
            }
        }
    }
    assert!(tried > 500, "only {tried} tried");
    assert!(failed.is_empty(), "{} faults: {failed:#?}", failed.len());
}

#[test]
fn a_bad_entry_in_either_copy_of_a_list_costs_that_entry_only() {
    let base = in_use_store();
    let expected = as_json(&load(&base));
    let mut failed = Vec::new();
    let mut tried = 0;
    for name in LISTS {
        if !profiles::value_names().iter().any(|field| field == name) {
            continue;
        }
        for copies in ALL_COPIES {
            tried += 1;
            let broken = broken_in(&base, name, copies, |list| with_bad_entry(list, name));
            match only_the_second_may_change(&base, &broken) {
                Err(wrong) => failed.push(format!("{name} {copies:?}: {wrong}")),
                Ok(loaded) if as_json(&loaded) != expected => {
                    failed.push(format!("{name} {copies:?}: the second profile"))
                }
                Ok(_) => {}
            }
        }
    }
    assert!(tried >= 36, "only {tried} tried");
    assert!(failed.is_empty(), "{} faults: {failed:#?}", failed.len());
}

/// `entry` unreadable while its id stays readable: a field beside the id
/// (or, in a map, the entry's value) of a kind it can't read.
fn break_beside_the_id(entry: &mut Value) {
    match entry {
        Value::Object(fields) if fields.contains_key("id") => {
            let beside = fields
                .keys()
                .find(|key| *key != "id")
                .cloned()
                .expect("a field beside the id");
            fields.insert(beside, unreadable_object());
        }
        other => *other = unreadable_object(),
    }
}

#[test]
fn every_entry_unreadable_with_its_id_in_either_copy_reaches_no_other_place() {
    let base = in_use_store();
    let expected = as_json(&load(&base));
    let mut failed = Vec::new();
    let mut tried = 0;
    for list in LIST_FIELDS {
        let field = list.field;
        let entries: Vec<String> = match &base["profiles"][1]["values"][field] {
            Value::Array(items) => (0..items.len()).map(|i| i.to_string()).collect(),
            Value::Object(map) => map.keys().cloned().collect(),
            _ => panic!("{field} is no list"),
        };
        for entry in &entries {
            for copies in ALL_COPIES {
                tried += 1;
                let broken = broken_in(&base, field, copies, |value| {
                    let slot = match value {
                        Value::Array(items) => {
                            &mut items[entry.parse::<usize>().expect("a position")]
                        }
                        Value::Object(map) => map.get_mut(entry).expect("the entry"),
                        _ => panic!("{field} is no list"),
                    };
                    break_beside_the_id(slot);
                });
                let place = format!("{field}[{entry}] {copies:?}");
                match only_the_second_may_change(&base, &broken) {
                    Err(wrong) => failed.push(format!("{place}: {wrong}")),
                    // The other copy is read: nothing is lost.
                    Ok(loaded)
                        if !matches!(copies, Copies::Both) && as_json(&loaded) != expected =>
                    {
                        failed.push(format!("{place}: the second profile"))
                    }
                    Ok(_) => {}
                }
            }
        }
    }
    assert!(tried > 60, "only {tried} tried");
    assert!(failed.is_empty(), "{} faults: {failed:#?}", failed.len());
}

// ---- The cases written out -------------------------------------------------

fn theme_of_second(store: &mut Value, copies: Copies) {
    let broken = broken_in(store, "sound_theme", copies, |value| {
        *value = json!("theremin-4711");
    });
    *store = broken;
}

#[test]
fn both_copies_unreadable_follow_the_persons_defaults_and_leave_them_as_they_are() {
    let base = in_use_store();
    let mut broken = base.clone();
    theme_of_second(&mut broken, Copies::Both);
    let loaded = only_the_second_may_change(&base, &broken).expect("only the second changed");
    assert_eq!(
        loaded.default_values.as_ref().map(|d| d.sound_theme),
        Some(PERSONS_THEME)
    );
    assert_eq!(loaded.profiles[1].values.sound_theme, PERSONS_THEME);
    assert!(!loaded.profiles[1].own.contains("sound_theme"));
    assert_eq!(loaded.sound_theme, PERSONS_THEME);
}

#[test]
fn the_profiles_copy_unreadable_takes_the_flat_one_and_stays_its_own() {
    let base = in_use_store();
    let mut broken = base.clone();
    theme_of_second(&mut broken, Copies::Profile);
    let loaded = only_the_second_may_change(&base, &broken).expect("only the second changed");
    assert_eq!(
        loaded.default_values.as_ref().map(|d| d.sound_theme),
        Some(PERSONS_THEME)
    );
    assert_eq!(loaded.profiles[1].values.sound_theme, PROFILES_THEME);
    assert!(loaded.profiles[1].own.contains("sound_theme"));
    assert_eq!(loaded.sound_theme, PROFILES_THEME);
}

#[test]
fn the_flat_copy_unreadable_takes_the_profiles() {
    let base = in_use_store();
    let mut broken = base.clone();
    theme_of_second(&mut broken, Copies::Flat);
    let loaded = only_the_second_may_change(&base, &broken).expect("only the second changed");
    assert_eq!(
        loaded.default_values.as_ref().map(|d| d.sound_theme),
        Some(PERSONS_THEME)
    );
    assert_eq!(loaded.profiles[1].values.sound_theme, PROFILES_THEME);
    assert!(loaded.profiles[1].own.contains("sound_theme"));
    assert_eq!(loaded.sound_theme, PROFILES_THEME);
}

#[test]
fn a_whole_list_unreadable_in_the_flat_field_removes_nothing_from_the_defaults() {
    let base = in_use_store();
    let expected = as_json(&load(&base));
    for field in ["word_lists", "post_process_api_keys", "end_keys"] {
        let mut broken = base.clone();
        broken[field] = json!("a-list-from-the-future-4711");
        let loaded = only_the_second_may_change(&base, &broken)
            .unwrap_or_else(|wrong| panic!("{field}: {wrong}"));
        assert_eq!(as_json(&loaded), expected, "{field}");
    }
}

#[test]
fn an_entry_unreadable_in_the_flat_field_alone_stays_everywhere() {
    let base = in_use_store();
    let mut broken = base.clone();
    broken["word_lists"][0]["name"] = json!({ "first": "Birds" });
    let loaded = only_the_second_may_change(&base, &broken).expect("only the second changed");
    assert_eq!(as_json(&loaded), as_json(&load(&base)));
    assert_eq!(loaded.word_lists[0].id, "list_1795300000101");
    assert_eq!(loaded.word_lists[0].name, "Birds");
}

#[test]
fn a_change_on_its_way_still_arrives_beside_an_unreadable_value() {
    let base = in_use_store();
    assert_eq!(base["profiles"][1]["values"]["selected_language"], "it");
    let mut broken = base.clone();
    broken["selected_language"] = json!("es");
    theme_of_second(&mut broken, Copies::Flat);
    let loaded = load(&broken);
    // The second profile holds the language as its own: it goes there.
    assert_eq!(loaded.profiles[1].values.selected_language, "es");
    assert_eq!(loaded.selected_language, "es");
    assert_eq!(loaded.profiles[1].values.sound_theme, PROFILES_THEME);
    let json = as_json(&loaded);
    assert_eq!(json["default_values"], base["default_values"]);
    assert_eq!(json["profiles"][0], base["profiles"][0]);
    assert_eq!(json["profiles"][2], base["profiles"][2]);
}

#[test]
fn a_fault_in_a_profile_not_in_use_costs_that_profiles_value_only() {
    let base = in_use_store();
    let mut broken = base.clone();
    broken["profiles"][2]["values"]["clipboard_notice_ms"] = json!("long-4711");
    let loaded = as_json(&load(&broken));
    assert_eq!(loaded["default_values"], base["default_values"]);
    assert_eq!(loaded["profiles"][0], base["profiles"][0]);
    assert_eq!(loaded["profiles"][1], base["profiles"][1]);
    assert_eq!(
        loaded["profiles"][2]["values"]["clipboard_notice_ms"],
        base["default_values"]["clipboard_notice_ms"]
    );
    assert_eq!(
        loaded["clipboard_notice_ms"],
        base["profiles"][1]["values"]["clipboard_notice_ms"]
    );
    let (_, changed) = loaded_with(&facts(), Some(loaded));
    assert!(!changed);
}

#[test]
fn the_whole_dictation_context_unreadable_takes_what_is_in_use() {
    let base = in_use_store();
    let mut broken = base.clone();
    broken["dictation_context"] = json!("context-from-the-future-4711");
    let loaded = only_the_second_may_change(&base, &broken).expect("only the second changed");
    assert_eq!(
        loaded.dictation_context.excluded_apps,
        words(&[
            "com.example.vault",
            "com.example.diary",
            "com.example.ledger"
        ])
    );
    assert_eq!(as_json(&loaded), as_json(&load(&base)));
}

/// The whole app's shortcuts stand in the flat bindings alone: a fault in
/// one of the profile's shortcuts, in either copy, leaves them as the
/// person set them.
#[test]
fn a_fault_in_a_profiles_shortcut_keeps_the_whole_apps_shortcuts() {
    for copies in [Copies::Profile, Copies::Flat] {
        let base = in_use_store();
        assert_eq!(
            base["bindings"]["cycle_profile"]["current_binding"],
            "ctrl+alt+shift+f9"
        );
        let broken = broken_in(&base, "bindings", copies, |bindings| {
            bindings["cancel"] = json!([["from-the-future-4711"]]);
        });
        let loaded = load(&broken);
        assert_eq!(
            loaded.bindings["cycle_profile"].current_binding, "ctrl+alt+shift+f9",
            "{copies:?}"
        );
        for id in crate::app_keys::APP_BINDINGS {
            assert!(loaded.bindings.contains_key(id), "{copies:?}: {id}");
            for profile in &loaded.profiles {
                assert!(
                    !profile.values.bindings.contains_key(id),
                    "{copies:?}: {id}"
                );
            }
        }
        assert_eq!(as_json(&loaded), as_json(&load(&base)), "{copies:?}");
    }
}

/// One of the whole app's shortcuts that can't be read takes the factory's
/// and costs no other.
#[test]
fn a_fault_in_one_of_the_whole_apps_shortcuts_costs_that_one_only() {
    let base = in_use_store();
    let mut broken = base.clone();
    broken["bindings"]["paste_last_transcript"] = json!([["from-the-future-4711"]]);
    let loaded = load(&broken);
    let factory = get_default_settings_for(&facts());
    assert_eq!(
        loaded.bindings["paste_last_transcript"].current_binding,
        factory.bindings["paste_last_transcript"].current_binding
    );
    assert_eq!(
        loaded.bindings["cycle_profile"].current_binding,
        "ctrl+alt+shift+f9"
    );
    assert_eq!(
        serde_json::to_value(&loaded.profiles).expect("profiles"),
        serde_json::to_value(&load(&base).profiles).expect("profiles")
    );
}

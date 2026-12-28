use super::super::*;
use super::salvage;
use crate::end_keys::EndKey;
use crate::json_conversion::{JsonConversion, Serde};
use crate::profile_layers::{self, Scope};
use crate::profiles::{self, Profile, DEFAULT_PROFILE_ID};
use crate::word_lists::WordList;
use serde_json::{json, Value};

/// A value no field and no entry of the settings can read.
fn unreadable() -> Value {
    json!([["from-the-future-4711"]])
}

/// An object of a kind no field can read.
fn unreadable_object() -> Value {
    json!({ "from_the_future_4711": [[]] })
}

fn facts() -> SystemFacts {
    SystemFacts {
        platform: Some(KeyPlatform::Linux),
        ..SystemFacts::default()
    }
}

fn load(stored: &Value) -> AppSettings {
    loaded_with(&facts(), Some(stored.clone())).0
}

fn as_json(settings: &AppSettings) -> Value {
    serde_json::to_value(settings).expect("settings serialize")
}

/// `store` with the whole app's shortcuts as the factory has them: they
/// stand in the flat bindings alone (`app_keys`), so where that copy can't
/// be read, nothing else holds them.
pub(super) fn with_factory_app_keys(store: &mut Value, factory: &Value) {
    for id in crate::app_keys::APP_BINDINGS {
        store["bindings"][id] = factory["bindings"][id].clone();
    }
}

fn factory() -> Value {
    as_json(&get_default_settings_for(&facts()))
}

/// The sound theme the person chose for the defaults, and the one the
/// second profile holds as its own: neither is the factory's.
const PERSONS_THEME: SoundTheme = SoundTheme::Pop;
const PROFILES_THEME: SoundTheme = SoundTheme::Custom;

fn theme_json(theme: SoundTheme) -> Value {
    serde_json::to_value(theme).expect("a theme serializes")
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| word.to_string()).collect()
}

/// A store as this version writes it: the defaults in use, with values of
/// the person's own and at least two entries in every list, and three
/// profiles; the second holds values, entries and applications of its own.
fn person_store() -> Value {
    let f = facts();
    let mut s = get_default_settings_for(&f);
    s.onboarding_completed = true;
    s.selected_model = "model-lark-4".into();
    s.sound_theme = PERSONS_THEME;
    s.custom_words = words(&["Quokka", "Wombat", "Numbat"]);
    s.spoken_languages = words(&["de", "fr", "it"]);
    s.word_lists = vec![
        WordList {
            id: "list_1795300000101".into(),
            name: "Birds".into(),
            words: words(&["Kestrel", "Merlin", "Hobby"]),
        },
        WordList {
            id: "list_1795300000102".into(),
            name: "Trees".into(),
            words: words(&["Rowan", "Alder"]),
        },
    ];
    s.post_process_models
        .insert("openai".into(), "model-heron-1".into());
    s.post_process_models
        .insert("anthropic".into(), "model-egret-2".into());
    s.post_process_efforts.insert("openai".into(), "low".into());
    s.post_process_efforts
        .insert("anthropic".into(), "high".into());
    s.post_process_api_keys
        .insert("openai".into(), "key-alpha-0001".into());
    s.post_process_api_keys
        .insert("anthropic".into(), "key-beta-0002".into());
    s.dictation_context.excluded_apps = words(&["com.example.vault", "com.example.diary"]);
    s.post_process_prompts.push(LLMPrompt {
        id: "prompt_1795300000201".into(),
        name: "Tidy".into(),
        prompt: "Tidy this up.".into(),
    });
    // Every list differs from the factory's, so that a list that fell back
    // shows.
    let own_end = |id: &str, shortcut: &str| EndKey {
        id: id.into(),
        shortcut: shortcut.into(),
        ..EndKey::default()
    };
    s.end_keys.push(own_end("end_1795307930036", "ctrl+alt+f5"));
    s.hold_keys
        .push(own_end("hold_1795307930037", "ctrl+alt+f6"));
    s.instruction_keys
        .push(own_end("instruction_1795307930038", "ctrl+alt+f7"));
    s.start_keys.push(crate::start_keys::StartKey {
        id: "start_1795307930039".into(),
        shortcut: "ctrl+alt+f8".into(),
    });
    s.post_process_providers.reverse();
    if let Some(binding) = s.bindings.get_mut("cycle_profile") {
        binding.current_binding = "ctrl+alt+shift+f9".into();
    }
    let (mut s, _) = loaded_with(&f, Some(as_json(&s)));
    s.post_process_prompt_order.reverse();
    let first = profiles::profile_for_test(&s, "profile_1795300000001", "Lark", |v| {
        v.selected_language = "fr".into();
    });
    let mut second = profiles::profile_for_test(&s, "profile_1795300000002", "Heron", |v| {
        v.sound_theme = PROFILES_THEME;
        v.selected_language = "it".into();
        v.custom_words = words(&["Bilby"]);
        v.word_lists.push(WordList {
            id: "list_1795300000103".into(),
            name: "Rivers".into(),
            words: words(&["Tay", "Spey"]),
        });
        v.end_keys.push(EndKey {
            id: "end_1795307930035".into(),
            shortcut: "ctrl+alt+k".into(),
            ..EndKey::default()
        });
        v.context_excluded_apps.push("com.example.ledger".into());
    });
    second.apps = words(&["com.example.lark"]);
    let third = profiles::profile_for_test(&s, "profile_1795300000003", "Egret", |v| {
        v.clipboard_notice_ms += 1;
    });
    s.profiles = vec![first, second, third];
    let (s, _) = loaded_with(&f, Some(as_json(&s)));
    as_json(&s)
}

const SECOND: &str = "profile_1795300000002";

/// [`person_store`] with its second profile in use: the flat fields hold
/// that profile's values, so each of them stands in the store twice.
fn in_use_store() -> Value {
    let mut s: AppSettings =
        serde_json::from_value(person_store()).expect("the person store reads");
    profiles::switch_to(&mut s, SECOND, false).expect("the second profile exists");
    let (s, _) = loaded_with(&facts(), Some(as_json(&s)));
    as_json(&s)
}

/// The store with the defaults in use and the one with the second profile
/// in use: every test that breaks a value runs on both.
fn both_stores() -> [(bool, Value); 2] {
    [(false, person_store()), (true, in_use_store())]
}

fn second_values(store: &mut Value) -> &mut Value {
    &mut store["profiles"][1]["values"]
}

/// The flat copy of profile value `field`: the settings' field of that
/// name, or for `context_…` the field of `dictation_context`.
fn flat_mut<'a>(store: &'a mut Value, field: &str) -> &'a mut Value {
    if store.get(field).is_some() {
        return &mut store[field];
    }
    let inner = field
        .strip_prefix("context_")
        .unwrap_or_else(|| panic!("{field} has no flat copy"));
    assert!(store["dictation_context"].get(inner).is_some(), "{field}");
    &mut store["dictation_context"][inner]
}

/// The top-level keys that hold a flat copy of a profile value.
fn mirrored_keys() -> Vec<String> {
    let base = person_store();
    profiles::value_names()
        .iter()
        .map(|field| match base.get(field) {
            Some(_) => field.clone(),
            None => "dictation_context".to_string(),
        })
        .collect()
}

#[test]
fn the_person_store_is_readable_and_stable() {
    for (second_in_use, base) in both_stores() {
        let (settings, changed) = loaded_with(&facts(), Some(base.clone()));
        assert!(!changed);
        assert_eq!(as_json(&settings), base);
        assert_eq!(settings.profiles.len(), 3);
        assert!(settings.profiles[1].own.contains("sound_theme"));
        assert!(settings.profiles[1].own_entries.contains_key("word_lists"));
        let theme = if second_in_use {
            PROFILES_THEME
        } else {
            PERSONS_THEME
        };
        assert_eq!(settings.sound_theme, theme);
        assert_eq!(settings.active_profile_id == SECOND, second_in_use);
    }
}

// ---- 1, 2: one unknown variant in one profile ---------------------------

#[test]
fn an_unknown_variant_in_one_profile_costs_that_value_only() {
    for (second_in_use, base) in both_stores() {
        let mut broken = base.clone();
        second_values(&mut broken)["sound_theme"] = json!("theremin-4711");
        assert!(serde_json::from_value::<AppSettings>(broken.clone()).is_err());

        let loaded = as_json(&load(&broken));
        let profiles = loaded["profiles"].as_array().expect("profiles");
        assert_eq!(profiles.len(), 3);
        assert_eq!(profiles[0], base["profiles"][0]);
        assert_eq!(profiles[2], base["profiles"][2]);
        assert_eq!(loaded["default_values"], base["default_values"]);

        let mut expected = base["profiles"][1].clone();
        if !second_in_use {
            expected["values"]["sound_theme"] = base["default_values"]["sound_theme"].clone();
            let own = expected["own"].as_array_mut().expect("own");
            own.retain(|name| name != "sound_theme");
        }
        // In use, the flat copy still holds the profile's value.
        assert_eq!(profiles[1], expected, "second in use: {second_in_use}");
    }
}

#[test]
fn an_unreadable_value_follows_the_persons_defaults_again() {
    for (second_in_use, base) in both_stores() {
        assert_eq!(
            base["default_values"]["sound_theme"],
            theme_json(PERSONS_THEME)
        );
        let mut broken = base.clone();
        second_values(&mut broken)["sound_theme"] = json!("theremin-4711");
        if second_in_use {
            // Only when its flat copy can't be read either.
            broken["sound_theme"] = json!("theremin-4711");
        }

        let mut settings = load(&broken);
        let second = &settings.profiles[1];
        assert_eq!(second.values.sound_theme, PERSONS_THEME);
        assert_ne!(second.values.sound_theme, default_sound_theme());
        assert!(!second.own.contains("sound_theme"));
        assert_eq!(settings.sound_theme, PERSONS_THEME);

        profile_layers::set_value(
            &mut settings,
            &Scope::Defaults,
            "sound_theme",
            theme_json(SoundTheme::Marimba),
        )
        .expect("the defaults take a theme");
        assert_eq!(settings.profiles[1].values.sound_theme, SoundTheme::Marimba);
        assert_eq!(settings.sound_theme, SoundTheme::Marimba);
    }
}

// ---- 3, 4: every field ---------------------------------------------------

/// `store` with `field` of profile `index` back on the defaults' value.
fn following_the_defaults(store: &Value, index: usize, field: &str) -> Value {
    let mut expected = store.clone();
    let defaults = store["default_values"][field].clone();
    let profile = &mut expected["profiles"][index];
    profile["values"][field] = defaults;
    if let Some(own) = profile["own"].as_array_mut() {
        own.retain(|name| name != field);
    }
    if let Some(own_entries) = profile["own_entries"].as_object_mut() {
        own_entries.remove(field);
    }
    expected
}

/// The profile values of a type of their own: every one but the workflow,
/// which is kept as whatever JSON it is, so no value is unreadable to the
/// serde read; one that doesn't read as a workflow is made anew from the
/// lists (`workflow::stored`, whose tests hold it).
fn typed_value_names() -> Vec<&'static String> {
    profiles::value_names()
        .iter()
        .filter(|name| name.as_str() != crate::workflow::stored::FIELD)
        .collect()
}

#[test]
fn every_profile_value_that_cant_be_read_costs_only_itself() {
    let mut failed = Vec::new();
    for (second_in_use, base) in both_stores() {
        for field in typed_value_names() {
            let mut broken = base.clone();
            second_values(&mut broken)[field] = unreadable_object();
            assert!(
                serde_json::from_value::<AppSettings>(broken.clone()).is_err(),
                "{field} reads the unreadable object"
            );
            // In use, the flat copy still holds the profile's value.
            let expected = if second_in_use {
                as_json(&load(&base))
            } else {
                as_json(&load(&following_the_defaults(&base, 1, field)))
            };
            if as_json(&load(&broken)) != expected {
                failed.push(format!("{field} (second in use: {second_in_use})"));
            }
        }
    }
    assert!(failed.is_empty(), "more than the value changed: {failed:?}");
}

/// A value of the defaults that can't be read takes the one a profile that
/// follows them holds; or, while they are in use, its flat copy, which holds
/// their latest value. Either way nothing is lost.
#[test]
fn every_default_value_that_cant_be_read_costs_nothing_a_profile_or_the_flat_copy_holds() {
    let mut failed = Vec::new();
    for (second_in_use, base) in both_stores() {
        let expected = as_json(&load(&base));
        for field in typed_value_names() {
            let mut broken = base.clone();
            broken["default_values"][field] = unreadable_object();
            assert!(serde_json::from_value::<AppSettings>(broken.clone()).is_err());
            let salvaged = salvage(Serde, &facts(), &broken).settings;
            let defaults = serde_json::to_value(&salvaged.default_values).expect("defaults");
            let once = as_json(&load(&broken));
            let (twice, changed) = loaded_with(&facts(), Some(once.clone()));
            if defaults != base["default_values"]
                || once != expected
                || changed
                || as_json(&twice) != once
            {
                failed.push(format!("{field} (second in use: {second_in_use})"));
            }
        }
    }
    assert!(failed.is_empty(), "more than the value changed: {failed:?}");
}

/// Where no profile follows the defaults and their flat copy can't be read
/// either, a value of the defaults that can't be read takes the factory's,
/// and the defaults never become `None` for it.
#[test]
fn every_default_value_that_nothing_else_holds_takes_the_factorys() {
    // The factory's with the shortcuts of before (`older_keys`).
    let factory_values = serde_json::to_value(profiles::ProfileValues::from_settings(
        &super::factory_of_before(&facts()),
    ))
    .expect("values serialize");
    let mut base = person_store();
    base["profiles"] = json!([]);
    let base = as_json(&load(&base));
    let mut failed = Vec::new();
    for field in typed_value_names() {
        let mut broken = base.clone();
        broken["default_values"][field] = unreadable_object();
        *flat_mut(&mut broken, field) = unreadable_object();
        let mut expected = base.clone();
        expected["default_values"][field] = factory_values[field].clone();
        *flat_mut(&mut expected, field) = factory_values[field].clone();
        let salvaged = salvage(Serde, &facts(), &broken).settings;
        let defaults = serde_json::to_value(&salvaged.default_values).expect("defaults");
        let once = as_json(&load(&broken));
        let (_, changed) = loaded_with(&facts(), Some(once.clone()));
        // An empty list of spoken languages is filled in at the next load,
        // in a readable store as here.
        let refilled = field == "spoken_languages";
        if defaults != expected["default_values"]
            || once != as_json(&load(&expected))
            || (changed && !refilled)
        {
            failed.push(field.clone());
        }
    }
    assert!(failed.is_empty(), "not the factory's: {failed:?}");
}

/// A top-level value that can't be read takes the value of what is in use
/// where it is the flat copy of a profile value, else the factory's; a limit
/// of History one that deletes nothing (`unread_limits`).
#[test]
fn every_top_level_value_that_cant_be_read_takes_the_factorys() {
    let mut factory = factory();
    crate::settings::delete_nothing_in(&mut factory);
    let mirrored = mirrored_keys();
    let mut failed = Vec::new();
    for (second_in_use, base) in both_stores() {
        let mut tried = 0;
        for key in base.as_object().expect("an object").keys() {
            let mut broken = base.clone();
            broken[key] = unreadable_object();
            if serde_json::from_value::<AppSettings>(broken.clone()).is_ok() {
                // Read as it is (a struct whose fields all have defaults).
                continue;
            }
            tried += 1;
            let mut expected = base.clone();
            if !mirrored.contains(key) {
                expected[key] = factory[key].clone();
            }
            if key == "bindings" {
                // The whole app's shortcuts have this one copy only.
                with_factory_app_keys(&mut expected, &factory);
            }
            let once = as_json(&load(&broken));
            let (_, changed) = loaded_with(&facts(), Some(once.clone()));
            if once != as_json(&load(&expected)) || changed {
                failed.push(format!("{key} (second in use: {second_in_use})"));
            }
        }
        assert!(tried > 50, "only {tried} keys tried");
    }
    assert!(failed.is_empty(), "more than the value changed: {failed:?}");
}

// ---- 5, 6: entries -------------------------------------------------------

const LISTS: [&str; 14] = [
    "word_lists",
    "end_keys",
    "start_keys",
    "hold_keys",
    "instruction_keys",
    "post_process_providers",
    "post_process_prompts",
    "post_process_prompt_order",
    "custom_words",
    "spoken_languages",
    "bindings",
    "post_process_models",
    "post_process_efforts",
    "post_process_api_keys",
];

/// `container` with an unreadable entry among its others.
fn with_bad_entry(container: &mut Value, name: &str) {
    match container {
        Value::Array(items) => {
            assert!(!items.is_empty(), "{name} has no entries to keep");
            items.insert(1.min(items.len()), unreadable());
        }
        Value::Object(map) => {
            assert!(!map.is_empty(), "{name} has no entries to keep");
            map.insert("from_the_future_4711".into(), unreadable());
        }
        _ => panic!("{name} is no container"),
    }
}

#[test]
fn one_bad_entry_at_the_top_level_costs_that_entry_only() {
    let mut failed = Vec::new();
    for (second_in_use, base) in both_stores() {
        let expected = as_json(&load(&base));
        for name in LISTS {
            let mut broken = base.clone();
            with_bad_entry(&mut broken[name], name);
            assert!(serde_json::from_value::<AppSettings>(broken.clone()).is_err());
            let salvaged = as_json(&salvage(Serde, &facts(), &broken).settings);
            if salvaged[name] != base[name] || as_json(&load(&broken)) != expected {
                failed.push(format!("{name} (second in use: {second_in_use})"));
            }
        }
    }
    assert!(failed.is_empty(), "other entries lost: {failed:?}");
}

#[test]
fn one_bad_entry_in_a_profile_costs_that_entry_only() {
    let mut failed = Vec::new();
    for (second_in_use, base) in both_stores() {
        let expected = as_json(&load(&base));
        for name in LISTS {
            if !profiles::value_names().iter().any(|field| field == name) {
                continue;
            }
            let mut broken = base.clone();
            with_bad_entry(&mut second_values(&mut broken)[name], name);
            assert!(serde_json::from_value::<AppSettings>(broken.clone()).is_err());
            if as_json(&load(&broken)) != expected {
                failed.push(format!("{name} (second in use: {second_in_use})"));
            }
        }
    }
    assert!(failed.is_empty(), "other entries lost: {failed:?}");
}

/// A size of a window that no window can have, or none at all, costs no other
/// setting, and every window still shows its page at a size there is.
#[test]
fn a_window_s_size_that_is_none_costs_no_other_setting() {
    use crate::window_zoom::SIZES;
    let mut whole = person_store();
    whole["window_zoom"] = json!({ "last": 100, "windows": {} });
    let mut others = as_json(&load(&whole));
    others
        .as_object_mut()
        .expect("settings")
        .remove("window_zoom");
    for size in [
        json!({ "last": 0, "windows": { "main": 0, "settings": 150 } }),
        json!({ "last": 125, "windows": { "main": -1, "settings": 150 } }),
        json!({ "last": -5, "windows": { "settings": 150 } }),
        json!({ "last": 125, "windows": { "main": 100_000_000, "settings": 1.5 } }),
        json!({ "last": null, "windows": [] }),
        json!({}),
        json!("large"),
        json!(null),
    ] {
        let mut store = whole.clone();
        store["window_zoom"] = size.clone();
        let settings = load(&store);
        for label in ["main", "settings", "manual", "one to come"] {
            let shown = settings.window_zoom.of(label);
            assert!(SIZES.contains(&shown), "{label} at {shown} % of {size}");
        }
        let mut left = as_json(&settings);
        left.as_object_mut()
            .expect("settings")
            .remove("window_zoom");
        assert_eq!(left, others, "{size}");
    }
}

#[test]
fn a_word_that_isnt_text_costs_the_word_only() {
    for (second_in_use, base) in both_stores() {
        let mut broken = base.clone();
        broken["word_lists"][0]["words"]
            .as_array_mut()
            .expect("words")
            .insert(1, json!(4711));
        let break_rivers = |values: &mut Value| {
            values["word_lists"][2]["words"]
                .as_array_mut()
                .expect("words")
                .insert(0, json!({ "word": "Tweed" }));
        };
        break_rivers(second_values(&mut broken));
        if second_in_use {
            // The flat copy too, else the profile takes it whole from there.
            break_rivers(&mut broken);
        }

        let salvaged = salvage(Serde, &facts(), &broken).settings;
        let birds = &salvaged.word_lists[0];
        assert_eq!(birds.id, "list_1795300000101");
        assert_eq!(birds.words, words(&["Kestrel", "Merlin", "Hobby"]));
        let rivers = &salvaged.profiles[1].values.word_lists[2];
        assert_eq!(rivers.id, "list_1795300000103");
        assert_eq!(rivers.words, words(&["Tay", "Spey"]));
        assert_eq!(as_json(&load(&broken)), as_json(&load(&base)));
    }
}

#[test]
fn a_word_list_without_a_readable_id_goes_as_a_whole() {
    let base = person_store();
    let mut broken = base.clone();
    broken["word_lists"][0]["id"] = json!(4711);
    let salvaged = salvage(Serde, &facts(), &broken).settings;
    let ids: Vec<&str> = salvaged.word_lists.iter().map(|l| l.id.as_str()).collect();
    assert_eq!(ids, ["list_1795300000102"]);
}

#[test]
fn an_end_shortcut_read_half_goes_as_a_whole() {
    for (second_in_use, base) in both_stores() {
        let mut broken = base.clone();
        let break_own_end = |values: &mut Value| {
            let ends = values["end_keys"].as_array_mut().expect("end keys");
            let own = ends
                .iter_mut()
                .find(|end| end["id"] == "end_1795307930035")
                .expect("the profile's own end");
            own["post_processes"] = json!("future-step-4711");
        };
        break_own_end(second_values(&mut broken));
        if second_in_use {
            // The flat copy too, else the profile takes it whole from there.
            break_own_end(&mut broken);
        }

        let salvaged = salvage(Serde, &facts(), &broken).settings;
        let base_ids: Vec<Value> = base["profiles"][1]["values"]["end_keys"]
            .as_array()
            .expect("end keys")
            .iter()
            .map(|end| end["id"].clone())
            .filter(|id| id != "end_1795307930035")
            .collect();
        let ids: Vec<Value> = salvaged.profiles[1]
            .values
            .end_keys
            .iter()
            .map(|end| json!(end.id))
            .collect();
        assert_eq!(ids, base_ids);
        assert!(base_ids.len() >= 2);

        // The whole load: the profile has lost its own end, and keeps the
        // defaults' ends it follows.
        let loaded = load(&broken);
        let loaded_ids: Vec<Value> = loaded.profiles[1]
            .values
            .end_keys
            .iter()
            .map(|end| json!(end.id))
            .collect();
        assert_eq!(loaded_ids, base_ids);
        assert_eq!(as_json(&loaded)["default_values"], base["default_values"]);
    }
}

// ---- 7: the applications whose text isn't read ---------------------------

#[test]
fn excluded_apps_survive_a_wrong_type_beside_them() {
    for (second_in_use, base) in both_stores() {
        let mut broken = base.clone();
        broken["dictation_context"]["char_budget"] = json!("lots-4711");
        assert!(serde_json::from_value::<AppSettings>(broken.clone()).is_err());
        let loaded = load(&broken);
        let mut apps = words(&["com.example.vault", "com.example.diary"]);
        if second_in_use {
            apps.push("com.example.ledger".into());
        }
        assert_eq!(loaded.dictation_context.excluded_apps, apps);
        // The budget of what is in use, which the defaults and the second
        // profile share.
        assert_eq!(
            json!(loaded.dictation_context.char_budget),
            base["default_values"]["context_char_budget"]
        );
    }
}

// ---- 8: ids --------------------------------------------------------------

#[test]
fn profiles_without_a_readable_or_with_a_repeated_id_go() {
    for (_, base) in both_stores() {
        let mut broken = base.clone();
        let second = base["profiles"][1].clone();
        let mut twin = base["profiles"][0].clone();
        twin["name"] = json!("Twin");
        let mut numbered = second.clone();
        numbered["id"] = json!(4711);
        let mut empty = second.clone();
        empty["id"] = json!("");
        let mut without = second.clone();
        without.as_object_mut().expect("a profile").remove("id");
        let mut unreadable_second = second.clone();
        unreadable_second["values"]["sound_theme"] = json!("theremin-4711");
        broken["profiles"] = json!([
            numbered,
            base["profiles"][0],
            empty,
            twin,
            without,
            unreadable_second,
            "a-profile-that-is-text",
        ]);
        // The profile in use is one that goes.
        broken["active_profile_id"] = json!("");
        broken["selected_language"] = json!("pt");

        let loaded = load(&broken);
        let ids: Vec<&str> = loaded.profiles.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["profile_1795300000001", "profile_1795300000002"]);
        assert_eq!(loaded.profiles[0].name, "Lark");
        assert_eq!(loaded.active_profile_id, DEFAULT_PROFILE_ID);
        assert_eq!(
            loaded.selected_language,
            base["default_values"]["selected_language"]
        );
        assert_eq!(as_json(&loaded)["default_values"], base["default_values"]);
    }
}

#[test]
fn a_name_that_isnt_text_becomes_the_id_and_values_that_arent_an_object_follow_the_defaults() {
    let base = person_store();
    let mut broken = base.clone();
    broken["profiles"][1]["name"] = json!(4711);
    broken["profiles"][1]["values"] = json!("values-4711");
    let salvaged = salvage(Serde, &facts(), &broken).settings;
    let second: &Profile = &salvaged.profiles[1];
    assert_eq!(second.name, "profile_1795300000002");
    assert!(second.own.is_empty());
    assert!(second.own_entries.is_empty());
    assert_eq!(second.apps, words(&["com.example.lark"]));
    assert_eq!(
        serde_json::to_value(&second.values).expect("values"),
        base["default_values"]
    );
}

// ---- 9: stable -----------------------------------------------------------

#[test]
fn what_the_salvage_wrote_loads_without_a_change() {
    for (_, base) in both_stores() {
        let mut broken = base.clone();
        second_values(&mut broken)["sound_theme"] = json!("theremin-4711");
        broken["word_lists"][1]["words"]
            .as_array_mut()
            .expect("words")
            .push(json!(4711));
        broken["dictation_context"]["char_budget"] = json!("lots-4711");
        broken["post_process_api_keys"]["mistral"] = json!(["key-4711"]);
        let (once, changed) = loaded_with(&facts(), Some(broken));
        assert!(changed);
        let (twice, changed) = loaded_with(&facts(), Some(as_json(&once)));
        assert!(!changed);
        assert_eq!(as_json(&twice), as_json(&once));
    }
}

// ---- 10: the log ---------------------------------------------------------

use crate::log_capture;

#[test]
fn no_line_of_the_log_holds_a_stored_value() {
    log_capture::start();
    let secret = "secret-value-4711";
    for (second_in_use, base) in both_stores() {
        let mut broken = base.clone();
        broken["post_process_api_keys"]["openai"] = json!(secret);
        broken["post_process_api_keys"]["mistral"] = json!([secret]);
        broken["sound_theme"] = json!(secret);
        broken["paste_delay_ms"] = json!(secret);
        broken["custom_words"]
            .as_array_mut()
            .expect("words")
            .push(json!({ "word": secret }));
        second_values(&mut broken)["sound_theme"] = json!(secret);
        second_values(&mut broken)["post_process_api_keys"]["openai"] = json!(secret);
        second_values(&mut broken)["post_process_api_keys"]["groq"] = json!({ "key": secret });
        broken["profiles"][2]["name"] = json!([secret]);

        let loaded = load(&broken);
        if !second_in_use {
            // Changed in the flat copy of the defaults in use: kept.
            assert_eq!(loaded.post_process_api_keys["openai"], secret);
        }

        let lines = log_capture::mine();
        let leaking: Vec<&String> = lines.iter().filter(|line| line.contains(secret)).collect();
        assert!(leaking.is_empty(), "lines with a stored value: {leaking:?}");
        for place in [
            "post_process_api_keys.mistral",
            "sound_theme",
            "paste_delay_ms",
            "profiles[1].values.sound_theme",
            "profiles[1].values.post_process_api_keys.groq",
            "profiles[2].name",
        ] {
            let line = format!("Dropping invalid settings value '{place}'");
            assert!(
                lines.iter().any(|logged| logged.contains(&line)),
                "no line names {place}: {lines:?}"
            );
        }
    }
}

// ---- 11: the migrations --------------------------------------------------

#[test]
fn an_older_store_with_an_unreadable_profile_value_migrates_as_without_it() {
    let mut raw = super::super::tests::stored_before_new_profile_values();
    // Missing beside damage they would be unlimited (`unread_limits`).
    raw["recording_storage_limit"] = json!("gb_1");
    raw["recording_retention_period"] = json!("days3");

    // A value the profile didn't have: as if it had stayed away.
    let mut broken = raw.clone();
    broken["profiles"][1]["values"]["overlay_style"] = json!("hologram-4711");
    assert!(serde_json::from_value::<AppSettings>(broken.clone()).is_err());
    assert_eq!(as_json(&load(&broken)), as_json(&load(&raw)));

    // A value of its own: that one follows the defaults, nothing else
    // changes.
    let mut broken = raw.clone();
    broken["profiles"][1]["values"]["selected_language"] = json!({ "code": 4711 });
    let mut without = raw.clone();
    without["profiles"][1]["values"]
        .as_object_mut()
        .expect("values")
        .remove("selected_language");
    let loaded = load(&broken);
    assert_eq!(as_json(&loaded), as_json(&load(&without)));
    assert_eq!(loaded.profiles.len(), 1);
    assert_eq!(loaded.profiles[0].id, "old");
    // Its own migration still ran: the trailing space it had.
    assert_eq!(loaded.profiles[0].values.end_keys[0].append_text, r"\s");
}

// ---- 12: the work --------------------------------------------------------

/// How often a load converted JSON into each type (`read …`) or back
/// (`write …`), and how many JSON values that took: every number, text,
/// list and object counts one. A type counts whether it was converted
/// whole or, to judge one part of it, with that part alone. Counted are the
/// first read, the salvage, the profiles following the defaults and the
/// workflows; not the migrations of an older store, which convert nothing in
/// a store of this version, nor a workflow's small notes and checksums.
#[derive(Default, Debug, Clone, PartialEq)]
struct Work {
    by_type: std::collections::BTreeMap<String, (usize, usize)>,
}

impl Work {
    fn conversions(&self) -> usize {
        self.by_type.values().map(|(times, _)| times).sum()
    }

    fn values(&self) -> usize {
        self.by_type.values().map(|(_, values)| values).sum()
    }
}

/// How many JSON values `value` holds, itself among them.
fn size(value: &Value) -> usize {
    match value {
        Value::Array(items) => 1 + items.iter().map(size).sum::<usize>(),
        Value::Object(members) => 1 + members.values().map(size).sum::<usize>(),
        _ => 1,
    }
}

/// serde_json, counted.
#[derive(Default)]
struct Counted(std::cell::RefCell<Work>);

impl Counted {
    fn note<T>(&self, way: &str, value: &Value) {
        let name = std::any::type_name::<T>();
        let name = name.rsplit("::").next().unwrap_or(name);
        let mut work = self.0.borrow_mut();
        let entry = work.by_type.entry(format!("{way} {name}")).or_default();
        entry.0 += 1;
        entry.1 += size(value);
    }
}

impl JsonConversion for &Counted {
    fn read<T: serde::de::DeserializeOwned>(self, value: Value) -> serde_json::Result<T> {
        self.note::<T>("read", &value);
        Serde.read(value)
    }

    fn write<T: serde::Serialize>(self, value: &T) -> serde_json::Result<Value> {
        let written = Serde.write(value)?;
        self.note::<T>("write", &written);
        Ok(written)
    }
}

/// Only against a load that never ends: the longest of these takes about
/// 1.5 s in a debug build on a busy computer. No test of this section says
/// how fast a computer is.
const HANGS: std::time::Duration = std::time::Duration::from_secs(120);

/// The work of loading a store of `count` profiles with one unreadable
/// value each, the first `kinds` names of the profile values in turn.
fn work_of_loading(count: usize, kinds: usize) -> Work {
    let mut broken = person_store();
    let template = broken["profiles"][1].clone();
    let fields = profiles::value_names();
    let kinds = kinds.min(fields.len());
    let many: Vec<Value> = (0..count)
        .map(|n| {
            let mut profile = template.clone();
            profile["id"] = json!(format!("profile_17953000001{n:02}"));
            profile["name"] = json!(format!("Profile {n}"));
            profile["values"][&fields[n % kinds]] = unreadable_object();
            profile
        })
        .collect();
    broken["profiles"] = json!(many);

    let (done, result) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let counted = Counted::default();
        let (settings, ..) =
            migrations::loaded_keeping_through(&counted, &facts(), Some(broken), None);
        let _ = done.send((settings.profiles.len(), counted.0.into_inner()));
    });
    let (kept, work) = result
        .recv_timeout(HANGS)
        .expect("the load ends, and without a panic");
    assert_eq!(kept, count);
    println!(
        "{count} profiles: {} conversions, {} values: {work:?}",
        work.conversions(),
        work.values()
    );
    work
}

/// Twenty profiles took 1652 conversions of 244 475 values on 2026-12-23.
/// The room above is for settings still to come (a new profile value adds
/// one conversion and a few values per profile), not for a slower computer:
/// the count is the same on every one. More work than that is a slowdown,
/// also one that grows with the size of what is stored rather than with
/// the profiles: with the stored workflows no longer set aside
/// (`workflow::stored::Aside`), it is 666 345 values.
#[test]
fn twenty_profiles_with_one_unreadable_value_each_are_salvaged_with_little_work() {
    let work = work_of_loading(20, usize::MAX);
    assert!(work.conversions() <= 2_000, "{work:?}");
    assert!(work.values() <= 300_000, "{work:?}");
}

/// Ten more profiles take what the ten before them took: with the same ten
/// values unreadable in each ten, any more is work that grows faster than
/// the profiles.
#[test]
fn the_work_of_a_salvage_grows_no_faster_than_the_profiles() {
    let [ten, twenty, thirty] = [10, 20, 30].map(|count| work_of_loading(count, 10));
    for (what, of) in [
        ("conversions", Work::conversions as fn(&Work) -> usize),
        ("values", Work::values),
    ] {
        let (second, third) = (of(&twenty) - of(&ten), of(&thirty) - of(&twenty));
        assert!(
            third <= second,
            "{what}: {second} for profiles 11 to 20, {third} for 21 to 30"
        );
    }
}

mod in_use;
mod older_keys;

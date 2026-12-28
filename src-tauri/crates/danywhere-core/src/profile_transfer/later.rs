//! An imported profile beside the original while the defaults change: both
//! do the same after each change, on each system's factory settings. What
//! the original held as its own, had switched off or followed, the file
//! says and the import holds alike.

use serde_json::{json, Value};

use super::round_trip::{behavior, changed, computer, differences, settled, with_profile, ID};
use super::*;
use crate::append_text::KeyPlatform::{self, Linux, Macos, Windows};
use crate::profile_layers::taken_back::{take_back, TakenValues};
use crate::profile_layers::{
    adopt_as_default, hold_value, remove_entry, reset_entry, reset_values, set_default_values,
    set_entry, set_value, Scope,
};
use crate::settings::PostProcessMode;
use crate::word_lists::{delete_list, restore_list};
use crate::workflow::edit::Edit;

const SYSTEMS: [KeyPlatform; 3] = [Macos, Windows, Linux];
const END: &str = "end_1795300000077";

fn scope() -> Scope {
    Scope::Profile { id: ID.to_string() }
}

/// A computer with a second end and a word list in its defaults, and
/// a profile that follows them.
fn start(platform: KeyPlatform) -> AppSettings {
    let mut settings = computer(platform);
    let mut end = profiles::default_values(&settings).end_keys[0].clone();
    end.id = END.to_string();
    end.shortcut = "ctrl+f12".to_string();
    let end = serde_json::to_value(&end).unwrap();
    set_entry(&mut settings, &Scope::Defaults, "end_keys", END, end).expect("an end");
    let list = json!({ "id": "list_1", "name": "Names", "words": ["Sharplight"] });
    set_entry(
        &mut settings,
        &Scope::Defaults,
        "word_lists",
        "list_1",
        list,
    )
    .expect("a list");
    with_profile(settled(settings, platform), 0, platform)
}

/// `settings` with its profile exported and imported, all it asks for
/// allowed: the import's id.
fn imported(settings: &mut AppSettings, yaml: &str, platform: KeyPlatform) -> String {
    let (profile, key) = read_import(yaml, None).unwrap();
    let held = profile.held_own.clone().unwrap_or_default();
    let here = profiles::default_values(settings);
    let consent = profile_import_trust::needs_consent(&profile.values, &here, &held);
    let brought = bring_in(settings, yaml, profile, key, &consent, 7, platform).expect("in");
    *settings = settled(settings.clone(), platform);
    brought.result.profile.unwrap().id
}

fn exported(settings: &AppSettings) -> String {
    build_export(settings, ID, "Standard", None).expect("a file")
}

/// `yaml` as a version from before the file named what is the profile's own.
fn without_the_names(yaml: &str) -> String {
    let mut file: Value = serde_saphyr::from_str(yaml).unwrap();
    let removed = file["profile"].as_object_mut().unwrap().remove("held_own");
    assert!(removed.is_some());
    serde_saphyr::to_string(&file).unwrap()
}

/// What the import `twin` does otherwise than the original.
fn otherwise(settings: &AppSettings, twin: &str, platform: KeyPlatform) -> Vec<String> {
    let mut found = Vec::new();
    let of = |id: &str| behavior(settings, id, platform);
    differences(&of(ID), &of(twin), "", &mut found);
    found
}

/// Each default a profile may hold as its own though it says the same, with
/// another value for it.
fn defaults_changed(settings: &AppSettings) -> Vec<(&'static str, Value)> {
    let defaults = profiles::default_values(settings);
    let other_mode = match defaults.post_process_mode {
        PostProcessMode::Never => PostProcessMode::Always,
        _ => PostProcessMode::Never,
    };
    let provider = match defaults.post_process_provider_id.as_str() {
        "anthropic" => "openai",
        _ => "anthropic",
    };
    let mut ends = serde_json::to_value(&defaults.end_keys).unwrap();
    ends[0]["append_text"] = json!("later");
    let mut keys = serde_json::to_value(&defaults.instruction_keys).unwrap();
    for key in keys.as_array_mut().unwrap() {
        key["send_context"] = json!(key["send_context"] != json!(true));
    }
    let mut models = serde_json::to_value(&defaults.post_process_models).unwrap();
    models["openai"] = json!("another-model");
    vec![
        ("selected_language", json!("fr")),
        (
            "post_process_mode",
            serde_json::to_value(other_mode).unwrap(),
        ),
        ("post_process_provider_id", json!(provider)),
        ("word_list_llm_check", json!(!defaults.word_list_llm_check)),
        ("custom_words", json!(["DanyWhere"])),
        ("end_keys", ends),
        ("instruction_keys", keys),
        ("post_process_models", models),
    ]
}

#[test]
fn a_default_that_changes_changes_neither_where_the_original_holds_its_own() {
    let mut found = Vec::new();
    for platform in SYSTEMS {
        for own in [true, false] {
            for (field, value) in defaults_changed(&start(platform)) {
                let mut settings = start(platform);
                if own {
                    hold_value(&mut settings, ID, field).expect(field);
                    settings = settled(settings, platform);
                }
                let yaml = exported(&settings);
                let twin = imported(&mut settings, &yaml, platform);
                assert_eq!(otherwise(&settings, &twin, platform), [] as [&str; 0]);
                let before = behavior(&settings, ID, platform);
                let factory = serde_json::to_value(profiles::default_values(&settings)).unwrap();
                // Changed, and the page reset to what it was.
                for value in [value, factory[field].clone()] {
                    set_value(&mut settings, &Scope::Defaults, field, value).expect(field);
                    settings = settled(settings, platform);
                    for one in otherwise(&settings, &twin, platform) {
                        found.push(format!("{platform:?}, own {own}, {field}: {one}"));
                    }
                }
                assert!(before == behavior(&settings, ID, platform), "{field}");
            }
        }
    }
    let text = found.join("\n");
    assert!(found.is_empty(), "{} found:\n{text}", found.len());
}

#[test]
fn an_end_switched_off_stays_off_in_both_when_the_defaults_change_it() {
    for platform in SYSTEMS {
        let mut settings = start(platform);
        remove_entry(&mut settings, &scope(), "end_keys", END).unwrap();
        settings = settled(settings, platform);
        let yaml = exported(&settings);
        let twin = imported(&mut settings, &yaml, platform);
        let mut ends = profiles::default_values(&settings).end_keys.into_iter();
        let end = ends.find(|end| end.id == END).unwrap();
        let mut entry = serde_json::to_value(end).unwrap();
        entry["append_text"] = json!("later");
        set_entry(&mut settings, &Scope::Defaults, "end_keys", END, entry).unwrap();
        settings = settled(settings, platform);
        assert_eq!(otherwise(&settings, &twin, platform), [] as [&str; 0]);
        let values = profiles::values_of(&settings, &twin).unwrap();
        assert!(!values.end_keys.iter().any(|end| end.id == END));
    }
}

/// A word list switched off in the profile and deleted in the defaults,
/// with the import made before the deletion, after it, or after it from a
/// file of before.
#[test]
fn a_word_list_the_defaults_get_back_stays_off_in_both() {
    for (file_before, import_before) in [(true, true), (true, false), (false, false)] {
        let mut settings = start(Linux);
        remove_entry(&mut settings, &scope(), "word_lists", "list_1").unwrap();
        let mut yaml = exported(&settings);
        let mut twin = import_before.then(|| imported(&mut settings, &yaml, Linux));
        let deleted = delete_list(&mut settings, &Scope::Defaults, "list_1", &[]).unwrap();
        // As stored and read again.
        let stored = serde_json::to_value(&settings).unwrap();
        settings = serde_json::from_value(stored).unwrap();
        if !file_before {
            yaml = exported(&settings);
        }
        let twin = twin
            .take()
            .unwrap_or_else(|| imported(&mut settings, &yaml, Linux));
        restore_list(&mut settings, &deleted).unwrap();
        for id in [ID, twin.as_str()] {
            let lists = profiles::values_of(&settings, id).unwrap().word_lists;
            let case = (file_before, import_before);
            assert!(
                lists.iter().all(|list| list.id != "list_1"),
                "{id}, {case:?}"
            );
        }
    }
}

/// The same where another profile's lists, without that one, took the place
/// of the defaults'.
#[test]
fn a_word_list_that_returns_with_a_replaced_default_stays_off_in_both() {
    let mut settings = start(Linux);
    let other = "profile_1795300000009";
    let values = profiles::default_values(&settings);
    settings.profiles.push(Profile::new(other, "Other", values));
    for id in [ID, other] {
        let scope = Scope::Profile { id: id.to_string() };
        remove_entry(&mut settings, &scope, "word_lists", "list_1").unwrap();
    }
    let before = settled(settings.clone(), Linux);
    adopt_as_default(&mut settings, other, "word_lists").unwrap();
    let mut settings = settled(settings, Linux);
    let taken = TakenValues::between(&before, &settings, &[], Linux);
    let yaml = exported(&settings);
    let twin = imported(&mut settings, &yaml, Linux);
    take_back(&mut settings, &taken, &[], Linux).unwrap();
    let has = |id: &str| {
        let values = match id {
            "default" => profiles::default_values(&settings),
            id => profiles::values_of(&settings, id).unwrap(),
        };
        values.word_lists.iter().any(|list| list.id == "list_1")
    };
    assert_eq!(["default", ID, &twin].map(has), [true, false, false]);
}

#[test]
fn an_entry_that_returns_to_the_defaults_by_no_undo_or_past_a_reset_is_followed() {
    for reset in [0, 1, 2] {
        let mut settings = start(Linux);
        let list =
            serde_json::to_value(&profiles::default_values(&settings).word_lists[0]).unwrap();
        remove_entry(&mut settings, &scope(), "word_lists", "list_1").unwrap();
        let deleted = delete_list(&mut settings, &Scope::Defaults, "list_1", &[]).unwrap();
        let yaml = exported(&settings);
        let twin = imported(&mut settings, &yaml, Linux);
        let fields = ["word_lists".to_string()];
        match reset {
            0 => {
                let defaults = Scope::Defaults;
                set_entry(&mut settings, &defaults, "word_lists", "list_1", list).unwrap();
            }
            1 => {
                reset_values(&mut settings, &twin, &fields).unwrap();
                restore_list(&mut settings, &deleted).unwrap();
            }
            _ => {
                reset_entry(&mut settings, &twin, "word_lists", "list_1").unwrap();
                restore_list(&mut settings, &deleted).unwrap();
            }
        }
        let lists = profiles::values_of(&settings, &twin).unwrap().word_lists;
        assert!(lists.iter().any(|list| list.id == "list_1"), "{reset}");
    }
}

#[test]
fn a_file_from_before_follows_the_defaults_in_what_they_say_too() {
    let mut settings = start(Linux);
    hold_value(&mut settings, ID, "selected_language").unwrap();
    hold_value(&mut settings, ID, "end_keys").unwrap();
    settings = settled(settings, Linux);
    let yaml = without_the_names(&exported(&settings));
    let twin = imported(&mut settings, &yaml, Linux);
    let mut profile = settings
        .profiles
        .iter()
        .filter(|profile| profile.id == twin);
    let profile = profile.next().unwrap();
    assert!(!profile.own.contains("selected_language"));
    assert!(profile.own_entries.is_empty(), "{:?}", profile.own_entries);
    let french = json!("fr");
    set_value(&mut settings, &Scope::Defaults, "selected_language", french).unwrap();
    let language = |id: &str| {
        profiles::values_of(&settings, id)
            .unwrap()
            .selected_language
    };
    assert_eq!(language(&twin), "fr");
    assert_ne!(language(ID), "fr");
}

/// What the version before this read of a file: the fields it knows.
#[test]
fn an_older_app_reads_the_new_file_as_it_read_its_own() {
    #[derive(Deserialize, Serialize, PartialEq, Debug)]
    struct Older {
        #[serde(flatten)]
        profile: Profile,
        #[serde(default)]
        prompts: Vec<LLMPrompt>,
        #[serde(default)]
        own_workflow: Option<bool>,
    }
    let mut settings = start(Linux);
    hold_value(&mut settings, ID, "selected_language").unwrap();
    remove_entry(&mut settings, &scope(), "end_keys", END).unwrap();
    let yaml = exported(&settings);
    assert!(yaml.contains("held_own"));
    let new: ProfileExportFile<Older> = profile_export::from_yaml(&yaml).expect("reads");
    let old: ProfileExportFile<Older> =
        profile_export::from_yaml(&without_the_names(&yaml)).unwrap();
    assert_eq!(new.profile, old.profile);
    assert!(new.profile.profile.own.is_empty() && new.profile.profile.own_entries.is_empty());
}

#[test]
fn a_file_names_no_api_key_but_the_one_it_brings() {
    let mut settings = start(Linux);
    for (provider, key) in [("openai", "sk-test-one"), ("anthropic", "sk-test-two")] {
        set_entry(
            &mut settings,
            &scope(),
            "post_process_api_keys",
            provider,
            json!(key),
        )
        .unwrap();
    }
    set_value(
        &mut settings,
        &scope(),
        "post_process_provider_id",
        json!("openai"),
    )
    .unwrap();
    set_value(
        &mut settings,
        &scope(),
        "post_process_mode",
        json!("always"),
    )
    .unwrap();
    let named = |yaml: &str| {
        let file: Value = serde_saphyr::from_str(yaml).unwrap();
        file["profile"]["held_own"]["entries"]["post_process_api_keys"]["own"].clone()
    };
    let yaml = build_export(&settings, ID, "Standard", Some("a password")).unwrap();
    assert_eq!(named(&yaml), json!(["openai"]));
    set_value(&mut settings, &scope(), "post_process_mode", json!("never")).unwrap();
    assert_eq!(named(&exported(&settings)), Value::Null);
    // The key here is the same: the profile's own where it came along.
    let defaults = Scope::Defaults;
    let same = json!("sk-test-one");
    set_entry(
        &mut settings,
        &defaults,
        "post_process_api_keys",
        "openai",
        same,
    )
    .unwrap();
    for password in [None, Some("a password")] {
        let mut settings = settings.clone();
        let (profile, key) = read_import(&yaml, password).unwrap();
        let consent = ImportConsent::default();
        let brought = bring_in(&mut settings, &yaml, profile, key, &consent, 7, Linux).unwrap();
        let id = brought.result.profile.unwrap().id;
        let other = json!("sk-test-three");
        set_entry(
            &mut settings,
            &defaults,
            "post_process_api_keys",
            "openai",
            other,
        )
        .unwrap();
        let keys = profiles::values_of(&settings, &id)
            .unwrap()
            .post_process_api_keys;
        let expected = password.map_or("sk-test-three", |_| "sk-test-one");
        assert_eq!(keys["openai"], expected);
    }
}

/// Any name in a file does nothing but what it says.
#[test]
fn names_nobody_knows_are_passed_over() {
    let mut settings = start(Linux);
    let mut file: Value = serde_saphyr::from_str(&exported(&settings)).unwrap();
    file["profile"]["held_own"] = json!({
        "values": ["workflow", "end_keys", "nonsense"],
        "entries": {
            "nonsense": { "own": ["x"], "off": ["y"] },
            "selected_language": { "own": ["x"], "off": ["y"] },
            // One it has, though the file says it switched it off.
            "end_keys": { "own": ["nobody"], "off": [END], "more": 1 },
        },
        "more": true,
    });
    let yaml = serde_saphyr::to_string(&file).unwrap();
    let twin = imported(&mut settings, &yaml, Linux);
    let mut profiles = settings.profiles.iter();
    let profile = profiles.find(|profile| profile.id == twin).unwrap();
    assert!(profile.own.is_empty(), "{:?}", profile.own);
    assert!(profile.own_entries.is_empty(), "{:?}", profile.own_entries);
    assert_eq!(otherwise(&settings, &twin, Linux), [] as [&str; 0]);
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % sides
    }
}

/// What the profile holds, chosen at random, then the defaults changed one
/// after another beside its import.
fn sequence(seed: u64, found: &mut Vec<String>) {
    let dice = &mut Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let platform = SYSTEMS[dice.below(3)];
    let mut settings = start(platform);
    let mut log = vec![format!("{platform:?}")];
    let mut change = |settings: &mut AppSettings, scope: &Scope, log: &mut Vec<String>| {
        let mut next = settings.clone();
        let all = defaults_changed(&next);
        let (field, value) = all[dice.below(all.len())].clone();
        let done = match (dice.below(5), scope) {
            (0, Scope::Profile { id }) => {
                log.push(format!("holds {field}"));
                hold_value(&mut next, id, field)
            }
            (1, _) => {
                let ends = match scope {
                    Scope::Defaults => profiles::default_values(&next).end_keys,
                    Scope::Profile { id } => profiles::values_of(&next, id).unwrap().end_keys,
                };
                let end = ends[dice.below(ends.len())].id.clone();
                log.push(format!("removes {end} in {scope:?}"));
                remove_entry(&mut next, scope, "end_keys", &end)
            }
            (2, Scope::Defaults) => {
                log.push("resets the ends".to_string());
                let ends = profiles::default_values(&start(platform)).end_keys;
                let ends = serde_json::to_value(ends).unwrap();
                set_default_values(&mut next, &[("end_keys", ends)])
            }
            (3, _) => {
                let ms = 350 + 50 * dice.below(5) as u64;
                log.push(format!("hold time {ms} in {scope:?}"));
                let layer = match scope {
                    Scope::Defaults => "default",
                    Scope::Profile { id } => id,
                };
                next = changed(next, layer, vec![Edit::SetHoldMs { ms }], platform);
                Ok(())
            }
            _ => {
                log.push(format!("{field} is {value} in {scope:?}"));
                set_value(&mut next, scope, field, value)
            }
        };
        match done {
            Ok(()) => {
                crate::workflow::stored::keep_changed(settings, &mut next, platform);
                *settings = settled(next, platform);
            }
            Err(_) => drop(log.pop()),
        }
    };
    for _ in 0..4 {
        change(&mut settings, &scope(), &mut log);
    }
    let yaml = exported(&settings);
    let twin = imported(&mut settings, &yaml, platform);
    log.push("imported".to_string());
    for _ in 0..6 {
        if let Some(one) = otherwise(&settings, &twin, platform).first() {
            found.push(format!("seed {seed}: {one} after {log:?}"));
            return;
        }
        change(&mut settings, &Scope::Defaults, &mut log);
    }
}

#[test]
fn whatever_the_defaults_become_an_import_does_what_the_original_does() {
    let mut found = Vec::new();
    for seed in 1..=60 {
        sequence(seed, &mut found);
    }
    found.sort_by_key(String::len);
    let shown = found[..found.len().min(5)].join("\n");
    assert!(
        found.is_empty(),
        "{} of 60 sequences:\n{shown}",
        found.len()
    );
}

//! The reset of every setting and its way back, with the settings file of
//! every version since 0.8.0 (`danywhere-storage/settings-files/`, in each
//! of which no value is its default).

use super::testing::MemoryBackup;
use super::*;
use crate::settings::testing::MemoryFile;
use crate::settings::Secret;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The factory's settings as stored.
fn fresh() -> Value {
    stored_value(&loaded_keeping(system_facts(), None, None).0)
}

/// The settings `file` holds, completed, as stored.
fn now_in(file: &dyn SettingsFile) -> Value {
    stored_value(&load(file))
}

fn files_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../danywhere-storage/settings-files")
}

/// Every settings file of an earlier version, by version.
fn old_files() -> Vec<(String, Value)> {
    let mut files: Vec<(String, Value)> = std::fs::read_dir(files_dir())
        .expect("the settings files of earlier versions")
        .filter_map(Result::ok)
        .filter(|entry| entry.path().join("settings_store.json").is_file())
        .map(|entry| {
            let text = std::fs::read_to_string(entry.path().join("settings_store.json")).unwrap();
            let store: Value = serde_json::from_str(&text).unwrap();
            // The file holds the store; the settings are under "settings".
            let settings = store.get("settings").cloned().unwrap_or(store);
            (entry.file_name().to_string_lossy().into_owned(), settings)
        })
        .collect();
    let key = |version: &str| -> Vec<u64> {
        version
            .split('.')
            .filter_map(|part| part.parse().ok())
            .collect()
    };
    files.sort_by_key(|file| key(&file.0));
    assert!(files.len() >= 10, "found {} settings files", files.len());
    files
}

fn keys_of(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

/// Every leaf of `value` by its path.
fn leaves(value: &Value) -> BTreeMap<String, Value> {
    fn walk(value: &Value, path: String, out: &mut BTreeMap<String, Value>) {
        match value {
            Value::Object(map) if !map.is_empty() => {
                for (key, value) in map {
                    walk(value, format!("{path}/{key}"), out);
                }
            }
            Value::Array(list) if !list.is_empty() => {
                for (index, value) in list.iter().enumerate() {
                    walk(value, format!("{path}/[{index}]"), out);
                }
            }
            _ => {
                out.insert(path, value.clone());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(value, String::new(), &mut out);
    out
}

/// The paths where `a` and `b` differ.
fn differences(a: &Value, b: &Value) -> Vec<String> {
    let (a, b) = (leaves(a), leaves(b));
    let paths: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    paths
        .into_iter()
        .filter(|path| a.get(*path) != b.get(*path))
        .cloned()
        .collect()
}

#[test]
fn every_setting_is_in_exactly_one_class() {
    let classes: Vec<&str> = KEPT.iter().chain(MERGED).chain(RESET).copied().collect();
    let listed: BTreeSet<String> = classes.iter().map(|key| key.to_string()).collect();
    assert_eq!(
        listed.len(),
        classes.len(),
        "a setting stands in two classes"
    );
    let stored = keys_of(&fresh());
    let unlisted: Vec<&String> = stored.difference(&listed).collect();
    let gone: Vec<&String> = listed.difference(&stored).collect();
    assert!(unlisted.is_empty(), "settings in no class: {unlisted:?}");
    assert!(
        gone.is_empty(),
        "classes name settings that aren't there: {gone:?}"
    );

    let layer: Vec<&str> = LAYER_MERGED.iter().chain(LAYER_RESET).copied().collect();
    let listed: BTreeSet<String> = layer.iter().map(|key| key.to_string()).collect();
    assert_eq!(
        listed.len(),
        layer.len(),
        "a layer's value stands in two classes"
    );
    let values = keys_of(
        &serde_json::to_value(crate::profiles::default_values(&load(
            &MemoryFile::default(),
        )))
        .unwrap(),
    );
    assert_eq!(values, listed, "a layer's values and their classes differ");
}

#[test]
fn every_secret_and_access_stays() {
    for kept in [
        "server_access_key",
        "sharplight_access_key",
        "server_address",
        "sharplight_address",
        "chatgpt_host_id",
        "openrouter_connection",
    ] {
        assert!(KEPT.contains(&kept), "{kept} doesn't stay");
    }
    assert!(MERGED.contains(&"post_process_api_keys"));
    assert!(LAYER_MERGED.contains(&"post_process_api_keys"));
}

/// The providers whose key only a profile had, with the layer it comes
/// from (the first profile that has one).
fn moved_keys(settings: &Value) -> Vec<(String, usize)> {
    let layers = layers_of(settings);
    let has = |layer: &Value, provider: &str| {
        layer["post_process_api_keys"][provider]
            .as_str()
            .is_some_and(|key| !key.is_empty())
    };
    let mut moved: Vec<(String, usize)> = Vec::new();
    for (index, layer) in layers.iter().enumerate().skip(1) {
        for provider in layer["post_process_api_keys"]
            .as_object()
            .into_iter()
            .flat_map(|keys| keys.keys())
        {
            if has(layer, provider)
                && !has(layers[0], provider)
                && moved.iter().all(|(seen, _)| seen != provider)
            {
                moved.push((provider.clone(), index));
            }
        }
    }
    moved
}

/// One file of an earlier version, reset: what it keeps, gathers and
/// resets, and the restore that brings it back value for value.
fn reset_and_restore(version: &str, stored: &Value) {
    let file = MemoryFile::holding(stored.clone());
    let before = now_in(&file);
    let backup = MemoryBackup::default();
    let done = reset_all(&file, &backup, 1_797_900_000_000, &|_| false).expect("the reset");
    assert!(!done.earlier_backup_kept, "{version}");
    let after = now_in(&file);
    let fresh = fresh();

    for key in KEPT {
        assert_eq!(
            after.get(*key),
            before.get(*key),
            "{version}: {key} didn't stay"
        );
    }
    for key in RESET {
        if *key == "default_values" || *key == "post_process_models" {
            continue;
        }
        if *key == "post_process_prompt_order" {
            same_order_but_own_prompts_off(version, &after[*key], &fresh[*key]);
            continue;
        }
        assert_eq!(
            after.get(*key),
            fresh.get(*key),
            "{version}: {key} isn't the factory's"
        );
    }
    let (after_defaults, fresh_defaults) = (&after["default_values"], &fresh["default_values"]);
    let moved = moved_keys(&before);
    for key in LAYER_RESET {
        if *key == "post_process_models" {
            let mut expected = fresh_defaults[*key].clone();
            for (provider, layer) in &moved {
                if let Some(model) = layers_of(&before)[*layer][*key].get(provider) {
                    expected[provider] = model.clone();
                }
            }
            assert_eq!(after_defaults[*key], expected, "{version}: the models");
            continue;
        }
        if *key == "post_process_prompt_order" {
            same_order_but_own_prompts_off(version, &after_defaults[*key], &fresh_defaults[*key]);
            continue;
        }
        assert_eq!(
            after_defaults.get(*key),
            fresh_defaults.get(*key),
            "{version}: the defaults' {key} isn't the factory's"
        );
    }
    assert_eq!(
        after["onboarding_completed"],
        Value::Bool(false),
        "{version}"
    );
    assert_eq!(after["profiles"], serde_json::json!([]), "{version}");

    // Every API key of any layer is the defaults' now, the defaults' own
    // first.
    let layers = layers_of(&before);
    for layer in &layers {
        for (provider, key) in layer["post_process_api_keys"].as_object().unwrap() {
            if key.as_str().unwrap_or_default().is_empty() {
                continue;
            }
            let now = &after_defaults["post_process_api_keys"][provider];
            assert!(
                !now.as_str().unwrap_or_default().is_empty(),
                "{version}: {provider}'s key went"
            );
        }
    }
    for (provider, key) in layers[0]["post_process_api_keys"].as_object().unwrap() {
        if !key.as_str().unwrap_or_default().is_empty() {
            assert_eq!(
                &after_defaults["post_process_api_keys"][provider], key,
                "{version}"
            );
        }
    }
    assert_eq!(
        after["post_process_api_keys"],
        after_defaults["post_process_api_keys"]
    );
    // Every word list, word and own prompt is there.
    for layer in &layers {
        for list in layer["word_lists"].as_array().into_iter().flatten() {
            assert!(
                after_defaults["word_lists"]
                    .as_array()
                    .unwrap()
                    .contains(list),
                "{version}: a word list went"
            );
        }
        for field in ["custom_words", "profile_words"] {
            for word in layer[field].as_array().into_iter().flatten() {
                assert!(
                    after_defaults[field].as_array().unwrap().contains(word),
                    "{version}: {field}"
                );
            }
        }
    }
    for prompt in before["post_process_prompts"].as_array().unwrap() {
        let factory = fresh["post_process_prompts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|own| own["id"] == prompt["id"]);
        let now = after["post_process_prompts"].as_array().unwrap();
        if factory {
            assert!(now.iter().any(|now| now["id"] == prompt["id"]), "{version}");
        } else {
            assert!(now.contains(prompt), "{version}: an own prompt went");
        }
    }

    restore(&file, &backup, &|_| false).expect("the restore");
    assert_eq!(
        backup.held(),
        None,
        "{version}: the backup stays after its restore"
    );
    let back = now_in(&file);
    assert_eq!(
        differences(&before, &back),
        Vec::<String>::new(),
        "{version}"
    );
}

/// The order of the prompts is the factory's, and every own prompt that
/// stays comes after it, switched off (as every load completes the order).
fn same_order_but_own_prompts_off(version: &str, after: &Value, fresh: &Value) {
    let fresh = fresh.as_array().unwrap();
    let after = after.as_array().unwrap();
    assert_eq!(
        &after[..fresh.len()],
        &fresh[..],
        "{version}: the prompts' order"
    );
    for own in &after[fresh.len()..] {
        assert_eq!(
            own["active"],
            Value::Bool(false),
            "{version}: an own prompt runs"
        );
    }
}

#[test]
fn every_old_file_resets_to_the_factory_but_what_stays_and_comes_back_value_for_value() {
    for (version, stored) in old_files() {
        reset_and_restore(&version, &stored);
    }
}

#[test]
fn a_backup_that_cant_be_written_resets_nothing() {
    let (_, stored) = old_files().pop().unwrap();
    let file = MemoryFile::holding(stored);
    let before = now_in(&file);
    let writes = file.writes();
    let backup = MemoryBackup::refusing("the disk is full");
    let refused = reset_all(&file, &backup, 1, &|_| false);
    assert!(
        matches!(refused, Err(ResetFailure::BackupNotWritten(_))),
        "{refused:?}"
    );
    assert_eq!(file.writes(), writes, "the settings were written");
    assert_eq!(differences(&before, &now_in(&file)), Vec::<String>::new());
    assert_eq!(backup_made_at(&backup), None);
}

#[test]
fn a_second_reset_keeps_the_first_backup_and_a_restore_brings_the_state_before_the_first() {
    let (_, stored) = old_files().pop().unwrap();
    let file = MemoryFile::holding(stored);
    let before = now_in(&file);
    let backup = MemoryBackup::default();
    let first = reset_all(&file, &backup, 1_000, &|_| false).unwrap();
    // The person changes something after the reset, and resets again.
    crate::settings::update(&file, |settings| {
        settings.debug_mode = true;
        settings.custom_words.push("Zwischenstand".into());
        Ok(())
    })
    .unwrap();
    let second = reset_all(&file, &backup, 2_000, &|_| false).unwrap();
    assert_eq!(first.backup_made_at_ms, 1_000);
    assert_eq!(
        second,
        Reset {
            backup_made_at_ms: 1_000,
            earlier_backup_kept: true
        }
    );
    assert_eq!(backup_made_at(&backup), Some(1_000));
    restore(&file, &backup, &|_| false).unwrap();
    // The state before the first reset, with the word added since, which
    // the person wrote themselves.
    let back = now_in(&file);
    assert_eq!(back["debug_mode"], before["debug_mode"]);
    let words = back["default_values"]["custom_words"].as_array().unwrap();
    assert!(words.contains(&Value::String("Zwischenstand".into())));
    let others: Vec<String> = differences(&before, &back)
        .into_iter()
        .filter(|path| {
            !path.starts_with("/custom_words")
                && !path.starts_with("/default_values/custom_words")
                && !after_review::follows_defaults_in(&before, path)
        })
        .collect();
    assert_eq!(others, Vec::<String>::new());
}

#[test]
fn a_workflow_built_after_the_reset_is_previous_once_the_backup_is_back() {
    use crate::settings::system_platform;
    use crate::workflow::stored::{of_layer, previous, same_workflow};
    let built = |file: &MemoryFile, ms: u32| {
        crate::settings::update(file, |settings| {
            let edit = serde_json::json!({ "op": "set_hold_ms", "ms": ms });
            let scope = crate::profile_layers::Scope::Defaults;
            crate::workflow::page::edit(settings, &scope, &edit, system_platform()).map(|_| ())
        })
        .unwrap();
        of_layer(&load(file), "default").unwrap().clone()
    };
    let file = MemoryFile::default();
    let before = built(&file, 700);
    let backup = MemoryBackup::default();
    reset_all(&file, &backup, 1, &|_| false).unwrap();
    let since = built(&file, 900);
    restore(&file, &backup, &|_| false).unwrap();
    let settings = load(&file);
    assert!(same_workflow(
        of_layer(&settings, "default").unwrap(),
        &before
    ));
    let kept = crate::settings::kept_workflows(&file);
    let offered = previous(&settings, kept.as_ref(), "default", system_platform()).unwrap();
    assert!(same_workflow(offered.workflow().unwrap(), &since));
}

/// The file as a process that ended right after the backup left it: the
/// settings never written.
struct EndsAfterBackup<'a>(&'a MemoryFile);

impl SettingsFile for EndsAfterBackup<'_> {
    fn read(&self) -> Option<Value> {
        self.0.read()
    }
    fn write(&self, _value: Value) {}
    fn kept_workflows(&self) -> Option<Value> {
        self.0.kept_workflows()
    }
}

#[test]
fn a_process_ended_between_backup_and_reset_leaves_the_settings_and_a_backup_that_restores_them() {
    let (_, stored) = old_files().pop().unwrap();
    let file = MemoryFile::holding(stored);
    let before = now_in(&file);
    let backup = MemoryBackup::default();
    reset_all(&EndsAfterBackup(&file), &backup, 7, &|_| false).unwrap();
    // The next start reads the old settings, with the backup beside them.
    assert_eq!(differences(&before, &now_in(&file)), Vec::<String>::new());
    assert_eq!(backup_made_at(&backup), Some(7));
    restore(&file, &backup, &|_| false).unwrap();
    assert_eq!(differences(&before, &now_in(&file)), Vec::<String>::new());
}

#[test]
fn a_key_changed_after_the_reset_keeps_its_value_of_today_at_the_restore() {
    let (_, stored) = old_files().pop().unwrap();
    let file = MemoryFile::holding(stored);
    let backup = MemoryBackup::default();
    reset_all(&file, &backup, 1, &|_| false).unwrap();
    crate::settings::update(&file, |settings| {
        settings.server_address = "wss://server.invalid".into();
        settings.server_access_key = Secret::new("dw-made-up-after-reset");
        let defaults = settings.default_values.as_mut().unwrap();
        defaults
            .post_process_api_keys
            .0
            .insert("openai".into(), "sk-made-up-after-reset".into());
        settings
            .post_process_api_keys
            .0
            .insert("openai".into(), "sk-made-up-after-reset".into());
        Ok(())
    })
    .unwrap();
    restore(&file, &backup, &|_| false).unwrap();
    let back = load(&file);
    assert_eq!(back.server_address, "wss://server.invalid");
    assert_eq!(back.server_access_key.expose(), "dw-made-up-after-reset");
    let defaults = back.default_values.unwrap();
    assert_eq!(
        defaults
            .post_process_api_keys
            .0
            .get("openai")
            .map(String::as_str),
        Some("sk-made-up-after-reset")
    );
}

#[test]
fn a_profile_s_key_for_a_provider_without_one_in_the_defaults_becomes_the_defaults() {
    let file = MemoryFile::default();
    crate::settings::update(&file, |settings| {
        let mut values = crate::profiles::default_values(settings);
        values
            .post_process_api_keys
            .0
            .insert("anthropic".into(), "sk-ant-made-up".into());
        let mut profile = crate::profiles::Profile::new("profile_1795300000001", "Mails", values);
        profile.own.insert("post_process_api_keys".into());
        settings.profiles.push(profile);
        Ok(())
    })
    .unwrap();
    let backup = MemoryBackup::default();
    reset_all(&file, &backup, 1, &|_| false).unwrap();
    let after = load(&file);
    assert!(after.profiles.is_empty());
    assert_eq!(
        after
            .default_values
            .unwrap()
            .post_process_api_keys
            .0
            .get("anthropic")
            .map(String::as_str),
        Some("sk-ant-made-up")
    );
}

#[test]
fn nothing_is_restored_without_a_backup() {
    let file = MemoryFile::default();
    assert_eq!(
        restore(&file, &MemoryBackup::default(), &|_| false),
        Err(ResetFailure::NoBackup)
    );
}

/// A gate whose dictation runs for so many looks.
struct BusyFor {
    looks: std::sync::Mutex<u32>,
    held: std::sync::Mutex<bool>,
}

impl BusyFor {
    fn looks(looks: u32) -> Self {
        Self {
            looks: std::sync::Mutex::new(looks),
            held: std::sync::Mutex::new(false),
        }
    }
    fn held(&self) -> bool {
        *self.held.lock().unwrap()
    }
}

impl crate::updates::install::StartsGate for BusyFor {
    fn idle(&self) -> bool {
        *self.looks.lock().unwrap() == 0
    }
    fn hold_if_idle(&self) -> bool {
        let mut looks = self.looks.lock().unwrap();
        if *looks == 0 {
            *self.held.lock().unwrap() = true;
            return true;
        }
        *looks -= 1;
        false
    }
    fn hold(&self) {
        *self.held.lock().unwrap() = true;
    }
    fn release(&self) {
        *self.held.lock().unwrap() = false;
    }
}

#[test]
fn a_reset_waits_for_the_dictation_under_way_and_then_holds_new_starts_for_the_restart() {
    let (_, stored) = old_files().pop().unwrap();
    let file = MemoryFile::holding(stored);
    let gate = BusyFor::looks(5);
    let paused = std::sync::Mutex::new(Vec::new());
    let done = reset_when_idle(
        &gate,
        &file,
        &MemoryBackup::default(),
        || 3,
        &|_| false,
        &|wait| {
            // While the dictation runs, nothing is reset yet.
            assert!(load(&file).onboarding_completed);
            paused.lock().unwrap().push(wait)
        },
    );
    assert!(done.is_ok(), "{done:?}");
    assert_eq!(paused.lock().unwrap().len(), 5);
    assert!(gate.held(), "new starts go before the restart");
    assert!(!load(&file).onboarding_completed);
}

#[test]
fn a_dictation_that_doesnt_end_in_time_keeps_every_setting() {
    let (_, stored) = old_files().pop().unwrap();
    let file = MemoryFile::holding(stored);
    let before = now_in(&file);
    let gate = BusyFor::looks(u32::MAX);
    let done = reset_when_idle(
        &gate,
        &file,
        &MemoryBackup::default(),
        || 3,
        &|_| false,
        &|_| {},
    );
    assert_eq!(done, Err(ResetFailure::Busy));
    assert!(!gate.held());
    assert_eq!(differences(&before, &now_in(&file)), Vec::<String>::new());
}

#[test]
fn a_reset_that_does_nothing_lets_new_starts_go_again() {
    let file = MemoryFile::default();
    let gate = BusyFor::looks(0);
    let done = reset_when_idle(
        &gate,
        &file,
        &MemoryBackup::refusing("read-only"),
        || 3,
        &|_| false,
        &|_| {},
    );
    assert!(matches!(done, Err(ResetFailure::BackupNotWritten(_))));
    assert!(!gate.held());
    let restored = restore_when_idle(&gate, &file, &MemoryBackup::default(), &|_| false, &|_| {});
    assert_eq!(restored, Err(ResetFailure::NoBackup));
    assert!(!gate.held());
}

mod after_review;

use super::testing::MemoryFile;
use super::*;

fn facts_on(platform: KeyPlatform) -> SystemFacts {
    SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    }
}

/// Layer rework S1: the defaults that differ by system come from the
/// facts the app hands over, so every system's are checked here.
#[test]
fn the_platform_defaults_follow_the_facts_on_every_system() {
    for (platform, paste, keyboard, overlay, delay_after, modifier) in [
        (
            KeyPlatform::Macos,
            PasteMethod::CtrlV,
            KeyboardImplementation::HandyKeys,
            OverlayStyle::Live,
            60,
            "ctrl",
        ),
        (
            KeyPlatform::Windows,
            PasteMethod::CtrlV,
            KeyboardImplementation::HandyKeys,
            OverlayStyle::Live,
            60,
            "alt",
        ),
        (
            KeyPlatform::Linux,
            PasteMethod::ShiftInsert,
            KeyboardImplementation::Tauri,
            OverlayStyle::None,
            500,
            "alt",
        ),
    ] {
        let at = format!("{platform:?}");
        let settings = get_default_settings_for(&facts_on(platform));
        assert_eq!(settings.paste_method, paste, "{at}");
        assert_eq!(settings.keyboard_implementation, keyboard, "{at}");
        assert_eq!(settings.overlay_style, overlay, "{at}");
        assert_eq!(settings.paste_delay_after_ms, delay_after, "{at}");
        for (binding, key) in [
            ("paste_last_transcript", "v"),
            ("copy_last_transcript", "c"),
            ("cycle_word_list", "l"),
            (crate::app_profiles::TOGGLE_BINDING, "a"),
        ] {
            let expected = format!("{modifier}+shift+{key}");
            assert_eq!(
                settings.bindings[binding].default_binding, expected,
                "{at} {binding}"
            );
            assert_eq!(
                settings.bindings[binding].current_binding, expected,
                "{at} {binding}"
            );
        }
        assert_eq!(
            settings.start_keys,
            crate::start_keys::factory_start_keys_on(platform),
            "{at}"
        );
        assert_eq!(
            settings.hold_keys,
            crate::start_keys::factory_hold_keys_on(platform),
            "{at}"
        );
        assert_eq!(
            settings.instruction_keys,
            crate::instruction_keys::factory_instruction_keys_on(platform),
            "{at}"
        );
        assert_eq!(
            settings.end_keys,
            crate::end_keys::factory_end_keys_on(
                platform,
                &crate::end_keys::FactoryEndNames::for_locale("en")
            ),
            "{at}"
        );
    }
}

#[test]
fn apple_intelligence_and_the_local_model_are_offered_as_the_facts_say() {
    let offered = SystemFacts {
        apple_intelligence: true,
        local_model: Some("gemma-4-12b".to_string()),
        ..facts_on(KeyPlatform::Macos)
    };
    let settings = get_default_settings_for(&offered);
    let ids: Vec<&str> = settings
        .post_process_providers
        .iter()
        .map(|provider| provider.id.as_str())
        .collect();
    let at = |id: &str| {
        ids.iter()
            .position(|known| *known == id)
            .unwrap_or_else(|| panic!("{id} in {ids:?}"))
    };
    assert!(at(APPLE_INTELLIGENCE_PROVIDER_ID) < at(LOCAL_MODEL_PROVIDER_ID));
    assert!(at(LOCAL_MODEL_PROVIDER_ID) < at("bedrock_mantle"));
    let local = settings
        .post_process_provider(LOCAL_MODEL_PROVIDER_ID)
        .expect("the local model's provider");
    assert_eq!(local.label, "DanyWhere (local)");
    assert_eq!(local.base_url, LOCAL_MODEL_BASE_URL);
    assert!(!local.allow_base_url_edit);
    assert!(local.supports_structured_output);
    assert_eq!(local.api_format, PostProcessApiFormat::OpenAi);
    assert_eq!(
        settings.post_process_models[LOCAL_MODEL_PROVIDER_ID],
        "gemma-4-12b"
    );
    assert_eq!(
        settings.post_process_models[APPLE_INTELLIGENCE_PROVIDER_ID],
        APPLE_INTELLIGENCE_DEFAULT_MODEL_ID
    );
    assert!(settings
        .post_process_api_keys
        .0
        .contains_key(LOCAL_MODEL_PROVIDER_ID));
    assert_eq!(
        default_model_for_provider_with(&offered, LOCAL_MODEL_PROVIDER_ID),
        "gemma-4-12b"
    );

    let without = SystemFacts {
        local_model: None,
        ..facts_on(KeyPlatform::Macos)
    };
    let settings = get_default_settings_for(&without);
    for id in [APPLE_INTELLIGENCE_PROVIDER_ID, LOCAL_MODEL_PROVIDER_ID] {
        assert!(settings.post_process_provider(id).is_none(), "{id}");
        assert!(!settings.post_process_models.contains_key(id), "{id}");
    }
    assert_eq!(
        default_model_for_provider_with(&without, LOCAL_MODEL_PROVIDER_ID),
        ""
    );
    assert_eq!(
        settings.post_process_provider("chatgpt").unwrap().base_url,
        CHATGPT_API_BASE
    );
}

#[test]
fn the_linux_paste_delay_migration_follows_the_platform_facts() {
    let mut stored = default_settings_json();
    stored["settings_schema_version"] = serde_json::json!(2);
    stored["paste_method"] = serde_json::json!("direct");
    stored["paste_delay_after_ms"] = serde_json::json!(60);
    let (linux, _) = loaded_with(&facts_on(KeyPlatform::Linux), Some(stored.clone()));
    assert_eq!(linux.paste_delay_after_ms, 500);
    let (mac, _) = loaded_with(&facts_on(KeyPlatform::Macos), Some(stored));
    assert_eq!(mac.paste_delay_after_ms, 60);
}

#[test]
fn a_new_installation_takes_language_and_version_from_the_facts() {
    let facts = SystemFacts {
        locale: Some("de_AT".to_string()),
        app_version: Some("9.8.7".to_string()),
        ..SystemFacts::default()
    };
    let settings = get_default_settings_for(&facts);
    assert_eq!(settings.app_language, "de-AT");
    assert_eq!(settings.whats_new_last_seen_version, "9.8.7");
    let unset = get_default_settings_for(&SystemFacts::default());
    assert_eq!(unset.app_language, "en");
    assert_eq!(unset.whats_new_last_seen_version, env!("CARGO_PKG_VERSION"));
}

/// DanyWhere: the start shortcuts are a list of their own since
/// 2026-11-26 (`start_keys`), no bindings.
#[test]
fn the_start_shortcuts_are_no_bindings_any_more() {
    let settings = get_default_settings();
    for legacy in crate::start_keys::LEGACY_START_BINDINGS {
        assert!(!settings.bindings.contains_key(legacy), "{legacy}");
    }
    assert!(!settings.start_keys.is_empty());
}

#[test]
fn copy_last_transcript_has_a_shortcut_next_to_paste_last() {
    // User, 2026-11-14: ⌃⇧V pastes and ⌃⇧C copies, with Accessibility
    // or without; Alt+Shift elsewhere, like paste last.
    for (platform, expected) in [
        (KeyPlatform::Macos, "ctrl+shift+c"),
        (KeyPlatform::Windows, "alt+shift+c"),
        (KeyPlatform::Linux, "alt+shift+c"),
    ] {
        let defaults = get_default_settings_for(&facts_on(platform));
        let copy = defaults.bindings.get("copy_last_transcript");
        assert_eq!(copy.map(|b| b.default_binding.as_str()), Some(expected));
        assert_eq!(copy.map(|b| b.current_binding.as_str()), Some(expected));
        assert_eq!(copy.map(|b| b.name.as_str()), Some("Copy Last Transcript"));
        let others = defaults
            .bindings
            .values()
            .filter(|b| b.id != "copy_last_transcript" && b.default_binding == expected)
            .count();
        assert_eq!(others, 0, "{expected} is taken");
    }
}

#[test]
fn stored_binding_returns_the_requested_binding() {
    let settings = get_default_settings();

    let result = get_stored_binding(&settings, "cycle_word_list");

    assert_eq!(result.unwrap().id, "cycle_word_list");
}

#[test]
fn unknown_stored_binding_returns_an_error() {
    let settings = get_default_settings();

    let result = get_stored_binding(&settings, "unknown");

    assert_eq!(result.unwrap_err(), "Binding with id 'unknown' not found");
}

fn default_settings_json() -> serde_json::Value {
    serde_json::to_value(get_default_settings()).unwrap()
}

/// DanyWhere: the input method's guide is unseen on a new install and
/// in settings saved before it existed (those users see it once).
#[test]
fn the_input_method_guide_starts_unseen() {
    assert!(!get_default_settings().input_method_guide_seen);
    let mut stored = default_settings_json();
    stored
        .as_object_mut()
        .unwrap()
        .remove("input_method_guide_seen");
    let settings: AppSettings = serde_json::from_value(stored).expect("old settings parse");
    assert!(!settings.input_method_guide_seen);

    let mut stored = default_settings_json();
    stored["input_method_guide_seen"] = serde_json::json!(true);
    let settings: AppSettings = serde_json::from_value(stored).unwrap();
    assert!(settings.input_method_guide_seen);
}

/// DanyWhere (user, 2026-11-27: "Töne ab Werk an auf alle Fälle"): a new
/// installation plays the sounds, which the introduction video for
/// beginners explains. A stored installation keeps its own choice
/// (`empty_store_parses_with_defaults`: a store without the key stays
/// silent, as Handy's always was).
#[test]
fn a_new_installation_plays_the_sounds() {
    let settings = get_default_settings();
    assert!(settings.audio_feedback);
    assert!(settings.done_sound);
}

/// Every field must survive a partial store: a missing key must never fail
/// the whole-settings parse (#1619). `json!({})` is the extreme case.
#[test]
fn empty_store_parses_with_defaults() {
    let settings: AppSettings = serde_json::from_value(serde_json::json!({}))
        .expect("all AppSettings fields need serde defaults");
    assert_eq!(settings.start_keys, crate::start_keys::default_start_keys());
    assert_eq!(settings.hold_keys, crate::start_keys::default_hold_keys());
    assert_eq!(settings.hold_threshold_ms, default_hold_threshold_ms());
    assert!(!settings.audio_feedback);
    assert!(settings.filler_word_removal_enabled);
    // Bindings default to empty; the load path merges the real defaults in.
    assert!(settings.bindings.is_empty());
}

/// DanyWhere: the word list check costs a request to the provider, so
/// it is off for new installations and for stores from before it.
#[test]
fn the_word_list_check_is_off_until_switched_on() {
    assert!(!get_default_settings().word_list_llm_check);
    let stored: AppSettings = serde_json::from_value(serde_json::json!({}))
        .expect("all AppSettings fields need serde defaults");
    assert!(!stored.word_list_llm_check);
    let on: AppSettings =
        serde_json::from_value(serde_json::json!({ "word_list_llm_check": true })).expect("parses");
    assert!(on.word_list_llm_check);
}

/// DanyWhere: the done sound is on for new installations and for every
/// store written before it existed.
#[test]
fn a_store_without_the_done_sound_turns_it_on() {
    let settings: AppSettings = serde_json::from_value(serde_json::json!({}))
        .expect("all AppSettings fields need serde defaults");
    assert!(settings.done_sound);
    assert!(get_default_settings().done_sound);
}

/// Frozen snapshot of a real v0.9.0-era settings store, as written to
/// disk. This pins backwards compatibility: it must always parse strictly
/// (no salvage). Schema migrations may then rewrite fields whose native
/// meaning changed.
///
/// If a schema change breaks this test, do NOT just update the fixture —
/// it stands in for the stores on users' machines. Add a
/// `#[serde(alias)]`/`#[serde(other)]` or a one-time migration in
/// `apply_settings_migrations` so old values keep loading, and only extend
/// the fixture alongside that.
#[test]
fn frozen_v0_9_store_parses_strictly_then_migrates_device_index() {
    // Note "log_level": 2 — the legacy numeric format, kept deliberately.
    let stored: serde_json::Value = serde_json::from_str(
        r##"{
            "settings_schema_version": 1,
            "bindings": {
                "transcribe": {
                    "id": "transcribe",
                    "name": "Transcribe",
                    "description": "Converts your speech into text.",
                    "default_binding": "option+space",
                    "current_binding": "f13"
                },
                "transcribe_with_post_process": {
                    "id": "transcribe_with_post_process",
                    "name": "Transcribe with Post-Processing",
                    "description": "Converts your speech into text and applies AI post-processing.",
                    "default_binding": "option+shift+space",
                    "current_binding": "option+shift+space"
                },
                "cancel": {
                    "id": "cancel",
                    "name": "Cancel",
                    "description": "Cancels the current recording.",
                    "default_binding": "escape",
                    "current_binding": "escape"
                }
            },
            "push_to_talk": false,
            "audio_feedback": true,
            "audio_feedback_volume": 0.8,
            "sound_theme": "pop",
            "start_hidden": false,
            "autostart_enabled": true,
            "update_checks_enabled": true,
            "show_whats_new_on_update": true,
            "whats_new_last_seen_version": "0.9.0",
            "selected_model": "whisper-large-v3-turbo",
            "onboarding_completed": true,
            "always_on_microphone": false,
            "selected_microphone": "MacBook Pro Microphone",
            "clamshell_microphone": null,
            "selected_output_device": null,
            "translate_to_english": false,
            "selected_language": "en",
            "overlay_position": "bottom",
            "debug_mode": false,
            "log_level": 2,
            "custom_words": ["Handy", "cjpais"],
            "model_unload_timeout": "min5",
            "word_correction_threshold": 0.18,
            "history_limit": 5,
            "recording_retention_period": "preserve_limit",
            "paste_method": "ctrl_v",
            "clipboard_handling": "dont_modify",
            "auto_submit": false,
            "auto_submit_key": "enter",
            "post_process_enabled": false,
            "post_process_provider_id": "openai",
            "post_process_providers": [
                {
                    "id": "openai",
                    "label": "OpenAI",
                    "base_url": "https://api.openai.com/v1",
                    "allow_base_url_edit": false,
                    "models_endpoint": null,
                    "supports_structured_output": true
                }
            ],
            "post_process_api_keys": { "openai": "" },
            "post_process_models": { "openai": "gpt-4o-mini" },
            "post_process_prompts": [
                { "id": "default", "name": "Default", "prompt": "Clean up the transcript." }
            ],
            "post_process_selected_prompt_id": null,
            "mute_while_recording": false,
            "append_trailing_space": false,
            "app_language": "en",
            "experimental_enabled": false,
            "lazy_stream_close": false,
            "keyboard_implementation": "handy_keys",
            "show_tray_icon": true,
            "paste_delay_ms": 60,
            "typing_tool": "auto",
            "external_script_path": null,
            "custom_filler_words": null,
            "transcribe_accelerator": "gpu",
            "ort_accelerator": "auto",
            "transcribe_gpu_device": 0,
            "extra_recording_buffer_ms": 0,
            "vad_enabled": true,
            "overlay_style": "live"
        }"##,
    )
    .expect("fixture is valid JSON");

    let mut settings: AppSettings = serde_json::from_value(stored.clone())
        .expect("a stored v0.9.0 settings object must keep parsing strictly");

    assert_eq!(settings.selected_model, "whisper-large-v3-turbo");
    assert!(!settings.accessibility_skipped);
    // DanyWhere: no effort stored yet = every model's default.
    assert!(settings.post_process_efforts.is_empty());
    assert_eq!(settings.clipboard_notice_ms, 2500);
    assert_eq!(settings.bindings["transcribe"].current_binding, "f13");
    assert_eq!(settings.log_level, LogLevel::Debug);
    assert_eq!(settings.sound_theme, SoundTheme::Pop);
    assert!(settings.filler_word_removal_enabled);
    // No detector stored: the factory's, Earshot since stage 3a.
    assert_eq!(settings.vad_backend, VadBackend::Earshot);
    assert!(
        settings.long_form_chunking,
        "chunking is on for settings saved before it existed"
    );

    // The 0.1 integer device index and the GPU choice are gone: since the
    // user's 358 b "Hardware Acceleration" is Auto or CPU.
    assert!(apply_settings_migrations(&mut settings, &stored));
    assert_eq!(
        settings.settings_schema_version,
        CURRENT_SETTINGS_SCHEMA_VERSION
    );
    assert_eq!(
        settings.transcribe_accelerator,
        TranscribeAcceleratorSetting::Auto
    );
    // The retired push_to_talk bool (false in this fixture) is Handy's
    // "Toggle": start shortcuts only, the first with its own f13
    // (DanyWhere, `start_keys`, 2026-11-26).
    assert_eq!(settings.start_keys[0].shortcut, "f13");
    assert!(settings.hold_keys.is_empty());
    assert!(!settings.bindings.contains_key("transcribe"));
    let written = serde_json::to_value(&settings).unwrap();
    assert!(written.get("transcribe_gpu_device").is_none());
}

/// A store of DanyWhere 0.5.0 on macOS as it came: the twelve ends,
/// "Automatic" with the two start shortcuts and their hold ends, the
/// switch "Post Processing" on in the defaults and off in a profile
/// "work" of its own.
fn store_of_0_5_0() -> serde_json::Value {
    let binding = |id: &str, keys: &str| {
        serde_json::json!({ "id": id, "name": "", "description": "",
                "default_binding": keys, "current_binding": keys })
    };
    let mut values = serde_json::to_value(crate::profiles::ProfileValues::default()).unwrap();
    {
        let map = values.as_object_mut().unwrap();
        for field in [
            "post_process_mode",
            "instruction_keys",
            "start_keys",
            "hold_keys",
        ] {
            map.remove(field);
        }
        map.insert("post_process_enabled".into(), serde_json::json!(true));
        map.insert("end_keys".into(), crate::end_keys::twelve_stored());
        map.insert(
            "shortcut_activation".into(),
            serde_json::json!("hold_or_toggle"),
        );
        map.insert(
                "hold_ends".into(),
                serde_json::json!({
                    "transcribe": { "append_text": " ", "post_process": false, "send_context": false },
                    "transcribe_with_post_process": { "append_text": " ", "post_process": true, "send_context": true }
                }),
            );
        let bindings = map["bindings"].as_object_mut().unwrap();
        bindings.insert("transcribe".into(), binding("transcribe", "ctrl+space"));
        bindings.insert(
            "transcribe_with_post_process".into(),
            binding("transcribe_with_post_process", "ctrl+shift+space"),
        );
    }
    let mut work = values.clone();
    work["post_process_enabled"] = serde_json::json!(false);
    let mut stored = serde_json::to_value(get_default_settings()).unwrap();
    let map = stored.as_object_mut().unwrap();
    if let serde_json::Value::Object(flat) = values.clone() {
        map.extend(flat);
    }
    for field in [
        "post_process_mode",
        "instruction_keys",
        "start_keys",
        "hold_keys",
    ] {
        map.remove(field);
    }
    map.insert("default_values".into(), values);
    map.insert("active_profile_id".into(), serde_json::json!("default"));
    map.insert(
        "profiles".into(),
        serde_json::json!([{
            "id": "work", "name": "Arbeit", "apps": [], "values": work,
            "own": ["post_process_enabled"], "own_entries": {}
        }]),
    );
    stored
}

#[test]
fn a_store_of_0_5_0_takes_variant_b_in_every_layer() {
    // The end shortcuts' migration (`end_keys::migrate`) follows this
    // build's platform; the store is one of macOS.
    if KeyPlatform::current() != KeyPlatform::Macos {
        return;
    }
    let stored = store_of_0_5_0();
    let mut settings: AppSettings = serde_json::from_value(stored.clone()).unwrap();
    assert!(apply_settings_migrations(&mut settings, &stored));
    let mac = crate::append_text::KeyPlatform::Macos;
    let defaults = settings.default_values.clone().unwrap();
    for (layer, values) in [
        (
            "flat",
            crate::profiles::ProfileValues::from_settings(&settings),
        ),
        ("defaults", defaults),
    ] {
        assert_eq!(
            values.post_process_mode,
            PostProcessMode::WithInstructionKey,
            "{layer}"
        );
        assert_eq!(values.end_keys.len(), 6, "{layer}");
        // The six of now (user, 2026-11-26, 22:35): ↩ sends, ⌥↩ doesn't.
        assert_eq!(
            values
                .end_keys
                .iter()
                .map(|end| (end.shortcut.as_str(), end.append_text.as_str()))
                .collect::<Vec<_>>(),
            [
                ("ctrl+space", " "),
                ("ctrl+shift+space", ""),
                ("option+return", r"\n\n"),
                ("option+shift+return", r"\n"),
                ("return", "{Enter}"),
                ("shift+return", "{Shift+Enter}"),
            ],
            "{layer}"
        );
        assert!(
            values.end_keys.iter().all(|end| !end.name.contains('·')),
            "{layer}: {:?}",
            values.end_keys
        );
        assert_eq!(
            values.hold_keys,
            crate::start_keys::factory_hold_keys_on(mac),
            "{layer}"
        );
        assert_eq!(
            values.instruction_keys,
            crate::instruction_keys::factory_instruction_keys_on(mac),
            "{layer}"
        );
    }
    let work = &settings.profiles[0];
    assert_eq!(work.values.post_process_mode, PostProcessMode::Never);
    assert!(work.own.contains("post_process_mode"), "{:?}", work.own);
    assert_eq!(work.values.end_keys.len(), 6);
    // A second read writes nothing.
    let written = serde_json::to_value(&settings).unwrap();
    let mut again: AppSettings = serde_json::from_value(written.clone()).unwrap();
    assert!(!apply_settings_migrations(&mut again, &written));
}

#[test]
fn salvage_preserves_valid_fields_when_one_value_is_invalid() {
    let mut stored = default_settings_json();
    let map = stored.as_object_mut().unwrap();
    map.insert(
        "selected_model".into(),
        serde_json::json!("parakeet-tdt-0.6b-v3"),
    );
    map.insert("onboarding_completed".into(), serde_json::json!(true));
    // An enum variant this build doesn't know, e.g. written by a newer
    // version before a downgrade.
    map.insert("sound_theme".into(), serde_json::json!("theremin"));
    stored["bindings"]["cycle_word_list"]["current_binding"] = serde_json::json!("f13");

    // Precondition: this is exactly the whole-store parse failure from
    // #1619 that used to reset everything to defaults.
    assert!(serde_json::from_value::<AppSettings>(stored.clone()).is_err());

    let salvaged = salvage_settings(&stored);
    assert_eq!(salvaged.selected_model, "parakeet-tdt-0.6b-v3");
    assert!(salvaged.onboarding_completed);
    assert_eq!(salvaged.bindings["cycle_word_list"].current_binding, "f13");
    assert_eq!(salvaged.sound_theme, default_sound_theme());
}

#[test]
fn salvage_drops_only_wrong_typed_fields() {
    let mut stored = default_settings_json();
    let map = stored.as_object_mut().unwrap();
    map.insert("paste_delay_ms".into(), serde_json::json!("sixty"));
    map.insert("sound_theme".into(), serde_json::json!(42));
    map.insert("custom_words".into(), serde_json::json!(["handy"]));

    assert!(serde_json::from_value::<AppSettings>(stored.clone()).is_err());

    let salvaged = salvage_settings(&stored);
    assert_eq!(salvaged.paste_delay_ms, default_paste_delay_ms());
    assert_eq!(salvaged.sound_theme, default_sound_theme());
    assert_eq!(salvaged.custom_words, vec!["handy".to_string()]);
}

#[test]
fn default_shortcuts_do_not_conflict_with_ibus_input_method_switch() {
    let defaults = get_default_settings_for(&facts_on(KeyPlatform::Linux));
    assert_eq!(defaults.start_keys[0].shortcut, "ctrl+alt+space");
    assert_eq!(defaults.hold_keys[1].shortcut, "ctrl+alt+shift+space");
}

#[test]
fn salvage_of_poisoned_bindings_keeps_other_fields() {
    let mut stored = default_settings_json();
    let map = stored.as_object_mut().unwrap();
    // One malformed entry poisons the whole bindings map, but must not
    // take the rest of the settings down with it.
    map.insert(
        "bindings".into(),
        serde_json::json!({ "transcribe": { "id": 42 } }),
    );
    map.insert("selected_model".into(), serde_json::json!("whisper-small"));

    assert!(serde_json::from_value::<AppSettings>(stored.clone()).is_err());

    let salvaged = salvage_settings(&stored);
    assert_eq!(salvaged.selected_model, "whisper-small");
    let defaults = get_default_settings();
    assert_eq!(
        salvaged.bindings["cycle_word_list"].current_binding,
        defaults.bindings["cycle_word_list"].current_binding
    );
}

#[test]
fn salvage_tolerates_unknown_keys() {
    let mut stored = default_settings_json();
    let map = stored.as_object_mut().unwrap();
    map.insert(
        "field_from_the_future".into(),
        serde_json::json!({ "nested": true }),
    );
    map.insert("selected_model".into(), serde_json::json!("kept"));
    map.insert("sound_theme".into(), serde_json::json!("theremin"));

    let salvaged = salvage_settings(&stored);
    assert_eq!(salvaged.selected_model, "kept");
    assert_eq!(salvaged.sound_theme, default_sound_theme());
}

#[test]
fn the_word_correction_threshold_is_no_setting_any_more() {
    // DanyWhere: the fuzzy replacement it tuned no longer runs. An older
    // store's value is read past (see the v0.9 fixture) and not written
    // again.
    assert!(default_settings_json()
        .get("word_correction_threshold")
        .is_none());
}

#[test]
fn salvage_of_non_object_store_falls_back_to_defaults() {
    for stored in [
        serde_json::json!("corrupt"),
        serde_json::json!(null),
        serde_json::json!([1, 2, 3]),
    ] {
        let salvaged = salvage_settings(&stored);
        assert_eq!(
            serde_json::to_value(&salvaged).unwrap(),
            default_settings_json()
        );
    }
}

#[test]
fn default_settings_disable_auto_submit() {
    let settings = get_default_settings();
    assert!(!settings.auto_submit);
    assert_eq!(settings.auto_submit_key, AutoSubmitKey::Enter);
    assert_eq!(
        settings.settings_schema_version,
        CURRENT_SETTINGS_SCHEMA_VERSION
    );
}

#[test]
fn default_overlay_style_is_live_when_overlay_defaults_on() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows] {
        let settings = get_default_settings_for(&facts_on(platform));
        assert_eq!(settings.overlay_style, OverlayStyle::Live, "{platform:?}");
    }
}

/// Linux where the app found the compositor's layer shell at its start, or
/// didn't.
fn linux_facts(layer_shell: bool) -> SystemFacts {
    SystemFacts {
        overlay_layer_shell: layer_shell,
        ..facts_on(KeyPlatform::Linux)
    }
}

/// DanyWhere: on Linux the factory overlay follows what the app found at its
/// start (user, 2026-12-07). Through the layer shell the overlay leaves the
/// keyboard focus where it is, so it is on; as an ordinary window it stays
/// off, as it was on every Linux before.
#[test]
fn the_factory_overlay_on_linux_follows_the_layer_shell() {
    assert_eq!(
        get_default_settings_for(&linux_facts(true)).overlay_style,
        OverlayStyle::Live,
        "with the layer shell"
    );
    assert_eq!(
        get_default_settings_for(&linux_facts(false)).overlay_style,
        OverlayStyle::None,
        "without the layer shell"
    );
    assert_eq!(
        get_default_settings_for(&facts_on(KeyPlatform::Linux)).overlay_style,
        OverlayStyle::None,
        "nothing found counts as no layer shell"
    );
}

#[test]
fn the_layer_shell_changes_no_factory_overlay_on_macos_and_windows() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows] {
        for layer_shell in [false, true] {
            let facts = SystemFacts {
                overlay_layer_shell: layer_shell,
                ..facts_on(platform)
            };
            assert_eq!(
                get_default_settings_for(&facts).overlay_style,
                OverlayStyle::Live,
                "{platform:?}, layer shell {layer_shell}"
            );
        }
    }
}

/// A new installation reads no file: what it writes, the defaults' layer
/// included, has the factory overlay of its system.
#[test]
fn a_new_installation_on_linux_starts_with_the_overlay_its_layer_shell_allows() {
    for (layer_shell, overlay) in [(true, OverlayStyle::Live), (false, OverlayStyle::None)] {
        let (settings, changed) = loaded_with(&linux_facts(layer_shell), None);
        assert!(changed, "written back, layer shell {layer_shell}");
        assert_eq!(settings.overlay_style, overlay, "layer shell {layer_shell}");
        assert_eq!(
            crate::profiles::default_values(&settings).overlay_style,
            overlay,
            "the defaults, layer shell {layer_shell}"
        );
    }
}

/// A stored overlay stays, whatever the app finds later: an installation
/// that has "none" in its file keeps it where the layer shell is found (it
/// can't be told from a choice), and an overlay switched on without the
/// layer shell stays on.
#[test]
fn a_stored_overlay_stays_whatever_the_layer_shell() {
    for (chosen, found) in [
        (OverlayStyle::None, true),
        (OverlayStyle::Minimal, true),
        (OverlayStyle::Live, false),
        (OverlayStyle::Minimal, false),
    ] {
        let at = format!("{chosen:?} stored, layer shell {found}");
        // The file as the installation wrote it where the opposite held,
        // with the overlay stored as a change of the setting stores it.
        let (mut written, _) = loaded_with(&linux_facts(!found), None);
        written.overlay_style = chosen;
        let _ = crate::profile_layers::route_flat(&mut written);
        let stored = serde_json::to_value(&written).unwrap();

        let (read, _) = loaded_with(&linux_facts(found), Some(stored));
        assert_eq!(read.overlay_style, chosen, "{at}");
        assert_eq!(
            crate::profiles::default_values(&read).overlay_style,
            chosen,
            "the defaults, {at}"
        );
    }
}

#[test]
fn overlay_migration_keeps_disabled_overlay_off() {
    let mut settings = get_default_settings();

    // Legacy store: overlay was hidden via the retired position "none".
    let raw = serde_json::json!({
        "selected_model": "",
        "overlay_position": "none"
    });

    assert!(apply_settings_migrations(&mut settings, &raw));
    assert_eq!(settings.overlay_style, OverlayStyle::None);
}

/// DanyWhere: the trailing space and auto submit become the end
/// shortcuts' "Append" text when the store is read (`end_keys::migrate`).
#[test]
fn append_migration_runs_when_the_store_is_read() {
    let raw = serde_json::json!({
        "append_trailing_space": true,
        "auto_submit": true,
        "auto_submit_key": "ctrl_enter"
    });
    let mut settings: AppSettings = serde_json::from_value(raw.clone()).expect("parses");
    assert!(apply_settings_migrations(&mut settings, &raw));
    assert_eq!(settings.end_keys[0].append_text, r"\s{Ctrl+Enter}");
    // The defaults are made from the migrated flat values: every end
    // (on Linux one, whose second end did the same, 2026-11-28).
    crate::profiles::ensure_profiles(&mut settings);
    let defaults = crate::profiles::default_values(&settings);
    assert!(!defaults.end_keys.is_empty());
    for end in &defaults.end_keys {
        assert_eq!(end.append_text, r"\s{Ctrl+Enter}", "{}", end.id);
    }
}

/// DanyWhere: a combination recorded with one side (`ctrl_left+space`)
/// loses it when the store is read, in the flat values, the defaults and
/// every profile (`key_sides::migrate_on`); modifiers alone keep theirs, and
/// the defaults and the profiles stay coupled.
#[test]
fn reading_the_store_takes_the_sides_off_key_combinations() {
    let mut settings = get_default_settings();
    settings.start_keys[0].shortcut = "ctrl_left+space".to_string();
    settings.hold_keys[0].shortcut = "ctrl_left+space".to_string();
    settings
        .bindings
        .get_mut("copy_last_transcript")
        .unwrap()
        .current_binding = "option_right".to_string();
    // The ends with the start and hold combinations, as 0.2.5's got them.
    let (_, post) =
        crate::start_keys::factory_combinations_on(crate::append_text::KeyPlatform::current());
    settings.end_keys = crate::end_keys::builtin_for_keys(("ctrl_left+space", post), "", false);
    crate::profiles::ensure_profiles(&mut settings);
    let work = crate::profiles::profile_for_test(&settings, "work", "Work", |_| {});
    settings.profiles.push(work);
    let raw = serde_json::to_value(&settings).expect("serializes");
    let mut settings: AppSettings = serde_json::from_value(raw.clone()).expect("parses");
    assert!(apply_settings_migrations(&mut settings, &raw));
    let defaults = settings.default_values.clone().expect("defaults");
    for bindings in [
        &settings.bindings,
        &defaults.bindings,
        &settings.profiles[0].values.bindings,
    ] {
        assert_eq!(
            bindings["copy_last_transcript"].current_binding,
            "option_right"
        );
    }
    for starts in [
        &settings.start_keys,
        &defaults.start_keys,
        &settings.profiles[0].values.start_keys,
    ] {
        assert_eq!(starts[0].shortcut, "ctrl+space");
    }
    for ends in [
        &settings.end_keys,
        &defaults.end_keys,
        &settings.profiles[0].values.end_keys,
    ] {
        assert_eq!(ends[0].shortcut, "ctrl+space", "with its start shortcut");
    }
    assert!(
        !crate::profiles::ensure_profiles(&mut settings),
        "nothing to route"
    );
    let raw = serde_json::to_value(&settings).expect("serializes");
    assert!(!apply_settings_migrations(&mut settings, &raw), "once");
}

/// DanyWhere: a store written on another system (or by hand) gets this
/// system's key names in "Append" when it is read, in the flat value and
/// in every profile, so none of them turns invalid by moving.
#[test]
fn reading_the_store_gives_append_the_systems_key_names() {
    use crate::append_text::{localize, parse, Append, AppendKey, KeyPlatform};
    // Every system's name of the key, so at least two are foreign here.
    let written = "{Cmd+Enter}{Win+Enter}{Super+Enter}{Return}";
    let mut settings = get_default_settings();
    settings.end_keys[0].append_text = written.to_string();
    crate::profiles::ensure_profiles(&mut settings);
    let work = crate::profiles::profile_for_test(&settings, "work", "Work", |_| {});
    settings.profiles.push(work);
    let raw = serde_json::to_value(&settings).expect("serializes");
    let mut settings: AppSettings = serde_json::from_value(raw.clone()).expect("parses");
    assert!(apply_settings_migrations(&mut settings, &raw));
    let defaults = settings.default_values.clone().expect("defaults");
    for value in [
        &settings.end_keys[0].append_text,
        &settings.profiles[0].values.end_keys[0].append_text,
        &defaults.end_keys[0].append_text,
    ] {
        // Only this system's names are left.
        assert_eq!(&localize(value, KeyPlatform::current()), value);
        assert_eq!(
            Append::from_parts(&parse(value)).keys,
            vec![
                AppendKey::CmdEnter,
                AppendKey::CmdEnter,
                AppendKey::CmdEnter,
                AppendKey::Enter
            ],
            "{value}"
        );
    }

    // Once stored, the next read changes nothing.
    let raw = serde_json::to_value(&settings).expect("serializes");
    let mut again: AppSettings = serde_json::from_value(raw.clone()).expect("parses");
    assert!(!apply_settings_migrations(&mut again, &raw));
}

#[test]
fn legacy_none_overlay_position_deserializes_to_bottom() {
    // A persisted "none" must not fail the whole settings load; the serde
    // alias folds it onto Bottom (visibility is owned by overlay_style).
    let raw = serde_json::json!({ "overlay_position": "none" });
    let position: OverlayPosition =
        serde_json::from_value(raw.get("overlay_position").unwrap().clone())
            .expect("legacy \"none\" should deserialize, not error");
    assert_eq!(position, OverlayPosition::Bottom);
}

#[test]
fn overlay_migration_promotes_enabled_overlay_to_live() {
    let mut settings = get_default_settings();
    settings.overlay_position = OverlayPosition::Top;
    settings.overlay_style = OverlayStyle::Minimal;

    let raw = serde_json::json!({
        "selected_model": "",
        "overlay_position": "top"
    });

    assert!(apply_settings_migrations(&mut settings, &raw));
    assert_eq!(settings.overlay_style, OverlayStyle::Live);
    assert_eq!(settings.overlay_position, OverlayPosition::Top);
}

#[test]
fn chinese_script_migration_only_carries_over_legacy_intents() {
    for (intent, language, script) in [
        ("zh-Hans", "zh", ChineseScript::Simplified),
        ("zh-Hant", "zh", ChineseScript::TraditionalTw),
        ("auto", "auto", ChineseScript::AsTranscribed),
    ] {
        let mut settings = get_default_settings();
        settings.selected_language = intent.to_string();
        settings.chinese_script = ChineseScript::TraditionalTw;
        let raw = serde_json::json!({ "selected_language": intent });

        assert!(apply_settings_migrations(&mut settings, &raw));
        assert_eq!(settings.selected_language, language);
        assert_eq!(settings.chinese_script, script);
    }
}

/// Spoken languages backfilled for an onboarded upgrader with these stored
/// settings (merged over the defaults, as a stored file deserializes).
fn backfilled(stored: serde_json::Value) -> AppSettings {
    let mut raw = serde_json::json!({
        "onboarding_completed": true,
        "selected_language": "auto",
        "app_language": "en"
    });
    raw.as_object_mut()
        .unwrap()
        .extend(stored.as_object().unwrap().clone());
    let mut settings: AppSettings = serde_json::from_value(raw.clone()).unwrap();
    apply_settings_migrations(&mut settings, &raw);
    settings
}

#[test]
fn fresh_installs_have_only_the_global_word_list() {
    let defaults = get_default_settings();
    assert!(defaults.word_lists.is_empty());
    assert_eq!(defaults.active_word_list_id, None);
}

#[test]
fn an_older_store_keeps_its_words_as_the_global_list() {
    let settings = backfilled(serde_json::json!({
        "custom_words": ["Sayuri", "DanyWhere"]
    }));
    assert_eq!(settings.custom_words, vec!["Sayuri", "DanyWhere"]);
    assert!(settings.word_lists.is_empty());
    assert_eq!(settings.active_word_list_id, None);
}

#[test]
fn word_lists_round_trip_through_the_store() {
    let settings = backfilled(serde_json::json!({
        "custom_words": ["Sayuri"],
        "word_lists": [{ "id": "w1", "name": "Work", "words": ["Jira"] }],
        "active_word_list_id": "w1"
    }));
    assert_eq!(settings.word_lists.len(), 1);
    assert_eq!(settings.word_lists[0].name, "Work");
    assert_eq!(settings.active_word_list_id.as_deref(), Some("w1"));
}

#[test]
fn recording_storage_limits_in_bytes() {
    assert_eq!(RecordingStorageLimit::Mb100.bytes(), Some(100_000_000));
    assert_eq!(RecordingStorageLimit::Mb500.bytes(), Some(500_000_000));
    assert_eq!(RecordingStorageLimit::Gb1.bytes(), Some(1_000_000_000));
    assert_eq!(RecordingStorageLimit::Gb5.bytes(), Some(5_000_000_000));
    assert_eq!(RecordingStorageLimit::Unlimited.bytes(), None);
}

#[test]
fn fresh_installs_keep_500_mb_of_recordings() {
    assert_eq!(
        get_default_settings().recording_storage_limit,
        RecordingStorageLimit::Mb500
    );
    let parsed: AppSettings = serde_json::from_value(serde_json::json!({})).unwrap();
    assert_eq!(parsed.recording_storage_limit, RecordingStorageLimit::Mb500);
}

#[test]
fn retention_migrates_to_a_storage_limit() {
    for (period, limit) in [
        ("never", RecordingStorageLimit::Unlimited),
        ("preserve_limit", RecordingStorageLimit::Mb500),
        ("days3", RecordingStorageLimit::Mb500),
        ("weeks2", RecordingStorageLimit::Mb500),
        ("months3", RecordingStorageLimit::Mb500),
    ] {
        let settings = backfilled(serde_json::json!({
            "recording_retention_period": period
        }));
        assert_eq!(settings.recording_storage_limit, limit, "{period}");
    }
    // A store from before either key existed had the count limit.
    assert_eq!(
        backfilled(serde_json::json!({})).recording_storage_limit,
        RecordingStorageLimit::Mb500
    );
}

#[test]
fn a_chosen_storage_limit_is_kept() {
    let settings = backfilled(serde_json::json!({
        "recording_retention_period": "never",
        "recording_storage_limit": "gb_1"
    }));
    assert_eq!(settings.recording_storage_limit, RecordingStorageLimit::Gb1);
}

/// The frontend sends the names specta generates in bindings.ts.
#[test]
fn storage_limits_use_the_names_the_frontend_sends() {
    for (limit, name) in [
        (RecordingStorageLimit::Mb100, "mb_100"),
        (RecordingStorageLimit::Mb500, "mb_500"),
        (RecordingStorageLimit::Gb1, "gb_1"),
        (RecordingStorageLimit::Gb5, "gb_5"),
        (RecordingStorageLimit::Unlimited, "unlimited"),
    ] {
        assert_eq!(serde_json::to_value(limit).unwrap(), name);
        assert_eq!(
            serde_json::from_value::<RecordingStorageLimit>(name.into()).unwrap(),
            limit
        );
    }
}

#[test]
fn spoken_languages_backfill_guesses_with_english_included() {
    for (stored, spoken) in [
        (
            serde_json::json!({ "selected_language": "de" }),
            vec!["de", "en"],
        ),
        (serde_json::json!({ "selected_language": "en" }), vec!["en"]),
        (
            serde_json::json!({ "selected_language": "zh-Hant" }),
            vec!["zh", "en"],
        ),
        (
            serde_json::json!({ "chinese_script": "traditional" }),
            vec!["zh", "en"],
        ),
        (
            serde_json::json!({ "chinese_script": "as_transcribed" }),
            vec!["en"],
        ),
        // A picked language leads, the app's follows.
        (
            serde_json::json!({ "selected_language": "fr", "app_language": "de" }),
            vec!["fr", "de", "en"],
        ),
    ] {
        assert_eq!(
            backfilled(stored.clone()).spoken_languages,
            spoken,
            "{stored}"
        );
    }
}

#[test]
fn spoken_languages_backfill_keeps_cantonese_on_hong_kong_forms() {
    let settings = backfilled(serde_json::json!({
        "selected_language": "yue",
        "chinese_script": "traditional"
    }));

    assert_eq!(settings.spoken_languages, vec!["yue", "en"]);
    assert_eq!(settings.chinese_script, ChineseScript::TraditionalHk);
}

#[test]
fn spoken_languages_backfill_leaves_chosen_and_unasked_alone() {
    let chosen = backfilled(serde_json::json!({
        "selected_language": "de",
        "spoken_languages": ["ja"]
    }));
    assert_eq!(chosen.spoken_languages, vec!["ja"]);

    let unasked = backfilled(serde_json::json!({
        "onboarding_completed": false,
        "selected_language": "de"
    }));
    assert!(unasked.spoken_languages.is_empty());
}

/// DanyWhere: Handy's `push_to_talk` and its successor
/// `shortcut_activation` become start and hold shortcuts once
/// (`start_keys::OldActivation`, 2026-11-26): "Hold" holds only,
/// "Toggle" starts only, "Auto" does both.
fn migrated_from(raw: serde_json::Value) -> AppSettings {
    let mut settings = get_default_settings();
    assert!(apply_settings_migrations(&mut settings, &raw));
    settings
}

#[test]
fn shortcut_activation_migration_maps_push_to_talk_true() {
    let settings = migrated_from(serde_json::json!({
        "selected_model": "",
        "push_to_talk": true
    }));
    assert!(settings.start_keys.is_empty());
    assert!(!settings.hold_keys.is_empty());
}

#[test]
fn shortcut_activation_migration_maps_push_to_talk_false() {
    let settings = migrated_from(serde_json::json!({
        "selected_model": "",
        "push_to_talk": false
    }));
    assert!(!settings.start_keys.is_empty());
    assert!(settings.hold_keys.is_empty());
}

#[test]
fn shortcut_activation_migration_respects_explicit_new_key() {
    let settings = migrated_from(serde_json::json!({
        "selected_model": "",
        "push_to_talk": true,
        "shortcut_activation": "hold_or_toggle"
    }));
    assert!(!settings.start_keys.is_empty());
    assert!(!settings.hold_keys.is_empty());
}

#[test]
fn shortcut_activation_defaults_to_hold_or_toggle_without_legacy_key() {
    let settings = migrated_from(serde_json::json!({ "selected_model": "" }));
    assert!(!settings.start_keys.is_empty());
    assert!(!settings.hold_keys.is_empty());
}

#[test]
fn gpu_device_migration_resets_legacy_positive_selection_to_auto() {
    let raw = serde_json::json!({
        "transcribe_accelerator": "gpu",
        "transcribe_gpu_device": 2
    });
    let mut settings: AppSettings = serde_json::from_value(raw.clone()).unwrap();

    assert!(apply_settings_migrations(&mut settings, &raw));
    assert_eq!(
        settings.transcribe_accelerator,
        TranscribeAcceleratorSetting::Auto
    );
    assert_eq!(
        settings.settings_schema_version,
        CURRENT_SETTINGS_SCHEMA_VERSION
    );
}

#[test]
fn gpu_device_migration_maps_v1_automatic_gpu_to_auto() {
    let raw = serde_json::json!({
        "settings_schema_version": 1,
        "transcribe_accelerator": "gpu",
        "transcribe_gpu_device": 2
    });
    let mut settings: AppSettings = serde_json::from_value(raw.clone()).unwrap();

    assert!(apply_settings_migrations(&mut settings, &raw));
    assert_eq!(
        settings.transcribe_accelerator,
        TranscribeAcceleratorSetting::Auto
    );
}

#[test]
fn gpu_device_migration_maps_current_automatic_gpu_to_auto() {
    let raw = serde_json::json!({
        "settings_schema_version": CURRENT_SETTINGS_SCHEMA_VERSION,
        "onboarding_completed": false,
        "whats_new_last_seen_version": default_whats_new_last_seen_version(),
        "overlay_style": "live",
        "transcribe_accelerator": "gpu",
        "transcribe_gpu_device": null
    });
    let mut settings: AppSettings = serde_json::from_value(raw.clone()).unwrap();

    assert!(apply_settings_migrations(&mut settings, &raw));
    assert_eq!(
        settings.transcribe_accelerator,
        TranscribeAcceleratorSetting::Auto
    );
}

/// A current store as a build before 358 b wrote it, with "Hardware
/// Acceleration" at `accelerator` and, where given, a particular card.
fn current_store_with_accelerator(accelerator: &str, card: Option<&str>) -> serde_json::Value {
    let settings = get_default_settings();
    let mut raw = serde_json::json!({
        "settings_schema_version": CURRENT_SETTINGS_SCHEMA_VERSION,
        "onboarding_completed": false,
        "whats_new_last_seen_version": default_whats_new_last_seen_version(),
        "overlay_style": "live",
        "chinese_script": "as_transcribed",
        "recording_storage_limit": "mb_500",
        "transcribe_accelerator": accelerator,
        "post_process_prompt_order": [],
        "end_keys": settings.end_keys,
        "start_keys": settings.start_keys,
        "hold_keys": settings.hold_keys,
        "post_process_mode": settings.post_process_mode,
        "recognition_through_sharplight": settings.recognition_through_sharplight,
        "whisper_through_sharplight": settings.whisper_through_sharplight,
        "recognition_stage_c_applied": settings.recognition_stage_c_applied,
        "whisper_on_applied": settings.whisper_on_applied
    });
    if let Some(card) = card {
        raw["transcribe_gpu_device"] = serde_json::json!(card);
    }
    raw
}

/// The user's 358 b: "Hardware Acceleration" offers only "Auto" and "CPU".
/// A particular card chosen before becomes "Auto", in silence: the store
/// still parses, and the card is not written back.
#[test]
fn a_card_chosen_before_becomes_auto_and_is_not_written_back() {
    let raw = current_store_with_accelerator("gpu", Some("[\"vulkan\",\"id\",\"0000:01:00.0\"]"));
    let mut settings: AppSettings =
        serde_json::from_value(raw.clone()).expect("a store with a card keeps parsing");

    assert!(
        apply_settings_migrations(&mut settings, &raw),
        "the store is written once more, without the card"
    );
    assert_eq!(
        settings.transcribe_accelerator,
        TranscribeAcceleratorSetting::Auto
    );
    let written = serde_json::to_value(&settings).unwrap();
    assert_eq!(written["transcribe_accelerator"], "auto");
    assert!(
        written.get("transcribe_gpu_device").is_none(),
        "no card is written back: {:?}",
        written.get("transcribe_gpu_device")
    );
}

/// "Auto" and "CPU" stay as they were, and a store that holds no card is
/// not written again for it.
#[test]
fn auto_and_cpu_stay_and_need_no_new_write() {
    for (stored, expected) in [
        ("auto", TranscribeAcceleratorSetting::Auto),
        ("cpu", TranscribeAcceleratorSetting::Cpu),
    ] {
        let raw = current_store_with_accelerator(stored, None);
        let mut settings: AppSettings = serde_json::from_value(raw.clone()).unwrap();
        assert!(
            !apply_settings_migrations(&mut settings, &raw),
            "{stored}: nothing to migrate"
        );
        assert_eq!(settings.transcribe_accelerator, expected);
        let written = serde_json::to_value(&settings).unwrap();
        assert_eq!(written["transcribe_accelerator"], stored);
        assert!(written.get("transcribe_gpu_device").is_none());
    }
}

#[test]
fn post_process_defaults_sync_builtin_api_format_but_keep_custom() {
    let mut settings = get_default_settings();
    for provider in settings.post_process_providers.iter_mut() {
        match provider.id.as_str() {
            // Settings saved before the built-in provider moved to Messages
            "anthropic" => provider.api_format = PostProcessApiFormat::OpenAi,
            "custom" => provider.api_format = PostProcessApiFormat::Anthropic,
            _ => {}
        }
    }

    assert!(ensure_post_process_defaults(&mut settings));

    let format_of = |id: &str| settings.post_process_provider(id).unwrap().api_format;
    assert_eq!(format_of("anthropic"), PostProcessApiFormat::Anthropic);
    assert_eq!(format_of("custom"), PostProcessApiFormat::Anthropic);
}

/// DanyWhere: only the custom provider's address is the user's.
#[test]
fn post_process_defaults_restore_a_builtin_providers_entry_but_keep_customs_address() {
    let mut settings = get_default_settings();
    let factory = settings.post_process_provider("openai").unwrap().clone();
    for provider in settings.post_process_providers.iter_mut() {
        match provider.id.as_str() {
            "openai" => {
                provider.base_url = "https://elsewhere.example/v1".to_string();
                provider.models_endpoint = Some("/other-models".to_string());
                provider.allow_base_url_edit = true;
            }
            "custom" => provider.base_url = "http://localhost:8080/v1".to_string(),
            _ => {}
        }
    }

    assert!(ensure_post_process_defaults(&mut settings));

    assert_eq!(settings.post_process_provider("openai").unwrap(), &factory);
    assert_eq!(
        settings.post_process_provider("custom").unwrap().base_url,
        "http://localhost:8080/v1"
    );
    assert!(!ensure_post_process_defaults(&mut settings));
}

/// DanyWhere: the same for a profile that is not in use.
#[test]
fn post_process_defaults_restore_a_builtin_providers_entry_in_every_profile() {
    let mut settings = get_default_settings();
    crate::profiles::ensure_profiles(&mut settings);
    let factory = settings.post_process_provider("openai").unwrap().clone();
    let work = crate::profiles::profile_for_test(&settings, "work", "Work", |values| {
        let openai = values
            .post_process_providers
            .iter_mut()
            .find(|provider| provider.id == "openai")
            .unwrap();
        openai.base_url = "https://elsewhere.example/v1".to_string();
    });
    settings.profiles.push(work);

    assert!(ensure_post_process_defaults_everywhere(&mut settings));

    let stored = &settings.profiles[0].values.post_process_providers;
    assert_eq!(
        stored.iter().find(|provider| provider.id == "openai"),
        Some(&factory)
    );
}

/// DanyWhere: the fixed prompt frame (`prompt_frame`).
#[test]
fn handys_untouched_default_prompt_is_replaced_when_settings_load() {
    let mut settings = get_default_settings();
    settings.post_process_prompts[0].prompt =
        crate::prompt_frame::HANDY_IMPROVE_TRANSCRIPTIONS[2].to_string();

    assert!(ensure_post_process_defaults(&mut settings));
    assert_eq!(
        settings.post_process_prompts[0].prompt,
        crate::prompt_frame::IMPROVE_TRANSCRIPTIONS
    );
    assert!(!ensure_post_process_defaults(&mut settings));
}

/// DanyWhere: the prompt library (`prompt_library`) is made on the first
/// read of settings from before it.
#[test]
fn the_prompt_library_is_made_when_older_settings_load() {
    let raw = serde_json::json!({
        "post_process_prompts": [
            {"id": "p1", "name": "Diktat", "prompt": "Clean it up."},
            {"id": "p2", "name": "Mail", "prompt": "Make an email."}
        ],
        "post_process_selected_prompt_id": "p2"
    });
    let mut settings: AppSettings = serde_json::from_value(raw.clone()).unwrap();
    apply_settings_migrations(&mut settings, &raw);
    assert_eq!(
        settings.post_process_prompt_order,
        vec![
            crate::prompt_library::PromptOrderEntry::new("p1", false),
            crate::prompt_library::PromptOrderEntry::new("p2", true),
        ]
    );
}

#[test]
fn debug_output_redacts_api_keys() {
    let mut settings = get_default_settings();
    settings
        .post_process_api_keys
        .insert("openai".to_string(), "sk-proj-secret-key-12345".to_string());
    settings.post_process_api_keys.insert(
        "anthropic".to_string(),
        "sk-ant-secret-key-67890".to_string(),
    );
    settings
        .post_process_api_keys
        .insert("empty_provider".to_string(), "".to_string());

    let debug_output = format!("{:?}", settings);

    assert!(!debug_output.contains("sk-proj-secret-key-12345"));
    assert!(!debug_output.contains("sk-ant-secret-key-67890"));
    assert!(debug_output.contains("[REDACTED]"));
}

// ---- DanyWhere: profile values (P6) -----------------------------------

/// A store from before the newer profile values: flat ones for them, a
/// second profile without them, which still has Handy's trailing space.
fn stored_before_new_profile_values() -> serde_json::Value {
    serde_json::json!({
        "selected_microphone": "USB Mic",
        "overlay_position": "top",
        "overlay_style": "minimal",
        "custom_words": ["Sayuri"],
        "append_text": "{Enter}",
        "active_profile_id": "default",
        "profiles": [
            { "id": "default", "name": "", "values": { "append_text": "{Enter}" } },
            { "id": "old", "name": "Old",
              "values": { "selected_language": "fr", "append_trailing_space": true } }
        ]
    })
}

#[test]
fn a_stored_profile_gets_the_flat_values_it_lacks_when_loaded() {
    let raw = stored_before_new_profile_values();
    let mut settings: AppSettings = serde_json::from_value(raw.clone()).expect("parses");
    assert!(apply_settings_migrations(&mut settings, &raw));
    let old = serde_json::to_value(&settings.profiles[1].values).expect("serializes");
    assert_eq!(old["selected_microphone"], "USB Mic");
    assert_eq!(old["overlay_position"], "top");
    assert_eq!(old["overlay_style"], "minimal");
    assert_eq!(old["custom_words"], serde_json::json!(["Sayuri"]));
    assert_eq!(old["selected_language"], "fr");
    // A migration of its own still wins over the flat value: the
    // profile's trailing space, not the flat "Append" text, in its end
    // shortcuts (`end_keys::migrate`).
    assert_eq!(old["end_keys"][0]["append_text"], r"\s");
    assert_eq!(settings.end_keys[0].append_text, "{Enter}");
}

#[test]
fn a_new_built_in_provider_reaches_every_profile() {
    let mut settings = get_default_settings();
    crate::profiles::ensure_profiles(&mut settings);
    let mut other = crate::profiles::profile_for_test(&settings, "other", "Other", |_| {});
    other.values = crate::profiles::testing::values_with(
        &other.values,
        serde_json::json!({
            "post_process_providers": [{
                "id": "openai",
                "label": "OpenAI",
                "base_url": "https://api.openai.com/v1",
            }],
            "post_process_api_keys": { "openai": "sk-other" },
        }),
    );
    settings.profiles.push(other);
    assert!(ensure_post_process_defaults_everywhere(&mut settings));
    let values = serde_json::to_value(&settings.profiles[0].values).expect("serializes");
    let ids: Vec<&str> = values["post_process_providers"]
        .as_array()
        .expect("providers")
        .iter()
        .filter_map(|provider| provider["id"].as_str())
        .collect();
    for provider in default_post_process_providers() {
        assert!(ids.contains(&provider.id.as_str()), "{}", provider.id);
    }
    assert_eq!(values["post_process_api_keys"]["openai"], "sk-other");
    assert_eq!(values["post_process_api_keys"]["anthropic"], "");
    assert!(!ensure_post_process_defaults_everywhere(&mut settings));
}

#[test]
fn secret_map_debug_redacts_values() {
    let map = SecretMap(HashMap::from([("key".into(), "secret".into())]));
    let out = format!("{:?}", map);
    assert!(!out.contains("secret"));
    assert!(out.contains("[REDACTED]"));
}

#[test]
fn a_secret_is_stored_as_its_string_and_never_printed() {
    let secret = Secret::new("annas-key");
    assert_eq!(secret.expose(), "annas-key");
    assert!(!secret.is_empty());
    assert_eq!(serde_json::to_value(&secret).unwrap(), "annas-key");
    assert_eq!(
        serde_json::from_str::<Secret>("\"annas-key\"").unwrap(),
        secret
    );
    let out = format!("{secret:?}");
    assert!(!out.contains("annas"), "{out}");
    assert!(out.contains("[REDACTED]"), "{out}");
    // One that isn't set says so: nothing is hidden there.
    assert!(Secret::default().is_empty());
    assert_eq!(format!("{:?}", Secret::default()), "\"\"");
}

#[test]
fn no_server_is_set_as_the_settings_come_and_in_settings_from_before_there_were_servers() {
    // DanyWhere: `speech_server`. Empty means that nothing changes.
    let settings = get_default_settings();
    assert_eq!(settings.server_address, "");
    assert!(settings.server_access_key.is_empty());

    let mut stored = serde_json::to_value(&settings).unwrap();
    let fields = stored.as_object_mut().unwrap();
    assert!(fields.remove("server_address").is_some());
    assert!(fields.remove("server_access_key").is_some());
    let older: AppSettings = serde_json::from_value(stored).unwrap();
    assert_eq!(older.server_address, "");
    assert!(older.server_access_key.is_empty());
}

#[test]
fn the_switch_use_server_is_on_as_the_settings_come_and_in_settings_from_before_it() {
    // DanyWhere: `speech_server::server_in_use`. A store written by 0.9.5
    // has a server's address and no switch: its server stays in use.
    let settings = get_default_settings();
    assert!(settings.server_enabled);

    let mut stored = serde_json::to_value(&settings).unwrap();
    let fields = stored.as_object_mut().unwrap();
    assert_eq!(
        fields.remove("server_enabled"),
        Some(serde_json::Value::Bool(true))
    );
    fields.insert("server_address".into(), "ws://127.0.0.1:18443".into());
    let older: AppSettings = serde_json::from_value(stored).unwrap();
    assert!(older.server_enabled);
    assert_eq!(older.server_address, "ws://127.0.0.1:18443");

    // Switched off, it is stored as off and read back as off, with the
    // address it had.
    let mut off = older.clone();
    off.server_enabled = false;
    let back: AppSettings = serde_json::from_value(serde_json::to_value(&off).unwrap()).unwrap();
    assert!(!back.server_enabled);
    assert_eq!(back.server_address, "ws://127.0.0.1:18443");
}

/// The facts of a computer of the kind `os` and `arch` name.
fn facts_at(os: &'static str, arch: &'static str) -> SystemFacts {
    SystemFacts {
        platform: Some(match os {
            "macos" => KeyPlatform::Macos,
            "windows" => KeyPlatform::Windows,
            _ => KeyPlatform::Linux,
        }),
        computer: Some(crate::recognition::Computer { os, arch }),
        ..SystemFacts::default()
    }
}

/// Every kind of computer DanyWhere is built for, and whether Sharplight's
/// recognition has run there (`recognition::TRIED_ON`).
const SHARPLIGHT_TRIED: [(&str, &str, bool); 6] = [
    ("macos", "aarch64", true),
    ("macos", "x86_64", false),
    ("windows", "x86_64", true),
    ("windows", "aarch64", true),
    ("linux", "x86_64", true),
    ("linux", "aarch64", true),
];

/// The two settings that hand speech models to Sharplight, as stored: the
/// one of the table's models, then Whisper's.
const SHARPLIGHT_SETTINGS: [&str; 2] = [
    "recognition_through_sharplight",
    "whisper_through_sharplight",
];

#[test]
fn sharplights_settings_are_on_as_they_come_where_it_has_run() {
    // DanyWhere: `recognition::on_from_the_factory`.
    for (os, arch, tried) in SHARPLIGHT_TRIED {
        let facts = facts_at(os, arch);
        let settings = get_default_settings_for(&facts);
        assert_eq!(
            settings.recognition_through_sharplight, tried,
            "{os} {arch}"
        );
        assert_eq!(settings.whisper_through_sharplight, tried, "{os} {arch}");

        // A new installation is what the defaults are.
        let (new, _) = loaded_with(&facts, None);
        assert_eq!(new.recognition_through_sharplight, tried, "{os} {arch}");
        assert_eq!(new.whisper_through_sharplight, tried, "{os} {arch}");
    }
}

/// DanyWhere: the kinds of computer whose rows came with stage C of removing
/// transcribe.cpp (357 c): an installation there stored the old factory
/// value of `recognition_through_sharplight`, off.
const STAGE_C_COMPUTERS: [(&str, &str); 4] = [
    ("windows", "x86_64"),
    ("windows", "aarch64"),
    ("linux", "x86_64"),
    ("linux", "aarch64"),
];

/// The marker of stage C's one-time switch, as stored.
const STAGE_C_MARK: &str = "recognition_stage_c_applied";

#[test]
fn a_store_from_before_stage_c_gets_sharplights_recognition_once_where_its_rows_came() {
    // The coordinator's A158: the installations there are to run a week
    // through Sharplight before transcribe.cpp leaves the package. On Apple
    // silicon the setting was on as it came, so a stored "off" is a choice.
    for (os, arch, tried) in SHARPLIGHT_TRIED {
        let facts = facts_at(os, arch);
        let mut stored = serde_json::to_value(get_default_settings_for(&facts)).unwrap();
        let fields = stored.as_object_mut().unwrap();
        fields.insert(
            "recognition_through_sharplight".to_string(),
            serde_json::Value::Bool(false),
        );
        fields.remove(STAGE_C_MARK);

        let (settings, changed) = loaded_with(&facts, Some(stored));
        let stage_c = STAGE_C_COMPUTERS.contains(&(os, arch));
        assert_eq!(
            settings.recognition_through_sharplight, stage_c,
            "{os} {arch}"
        );
        assert!(changed, "{os} {arch}");
        // Whisper's setting is left alone: it has a mark of its own.
        assert_eq!(settings.whisper_through_sharplight, tried, "{os} {arch}");

        // Once: whoever switches it off afterwards keeps it off.
        let mut written = serde_json::to_value(&settings).unwrap();
        assert_eq!(
            written.get(STAGE_C_MARK),
            Some(&serde_json::Value::Bool(true)),
            "{os} {arch}"
        );
        written["recognition_through_sharplight"] = serde_json::Value::Bool(false);
        let (again, _) = loaded_with(&facts, Some(written));
        assert!(!again.recognition_through_sharplight, "{os} {arch}");
    }
}

#[test]
fn a_new_installation_has_no_switch_of_stage_c_left_to_make() {
    for (os, arch, _) in SHARPLIGHT_TRIED {
        let facts = facts_at(os, arch);
        let mut stored = serde_json::to_value(get_default_settings_for(&facts)).unwrap();
        assert_eq!(
            stored.get(STAGE_C_MARK),
            Some(&serde_json::Value::Bool(true)),
            "{os} {arch}"
        );
        // Switched off in a new installation, it stays off.
        stored["recognition_through_sharplight"] = serde_json::Value::Bool(false);
        let (settings, _) = loaded_with(&facts, Some(stored));
        assert!(!settings.recognition_through_sharplight, "{os} {arch}");
    }
}

/// The mark of the one-time switch of Whisper's setting, as stored.
const WHISPER_ON_MARK: &str = "whisper_on_applied";

#[test]
fn a_store_from_before_whisper_came_on_gets_it_once_where_sharplight_has_run() {
    // As stage C did for the other setting (the coordinator's A158), but on
    // Apple silicon too: Whisper's setting was off as it came on every
    // computer, so a stored "off" is the old factory value everywhere.
    for (os, arch, tried) in SHARPLIGHT_TRIED {
        let facts = facts_at(os, arch);
        let mut stored = serde_json::to_value(get_default_settings_for(&facts)).unwrap();
        let fields = stored.as_object_mut().unwrap();
        fields.insert(
            "whisper_through_sharplight".to_string(),
            serde_json::Value::Bool(false),
        );
        fields.remove(WHISPER_ON_MARK);

        let (settings, changed) = loaded_with(&facts, Some(stored));
        assert_eq!(settings.whisper_through_sharplight, tried, "{os} {arch}");
        assert_eq!(
            settings.recognition_through_sharplight, tried,
            "{os} {arch}"
        );
        assert!(changed, "{os} {arch}");

        // Once: whoever switches it off afterwards keeps it off.
        let mut written = serde_json::to_value(&settings).unwrap();
        assert_eq!(
            written.get(WHISPER_ON_MARK),
            Some(&serde_json::Value::Bool(true)),
            "{os} {arch}"
        );
        written["whisper_through_sharplight"] = serde_json::Value::Bool(false);
        let (again, changed) = loaded_with(&facts, Some(written));
        assert!(!again.whisper_through_sharplight, "{os} {arch}");
        assert!(!changed, "{os} {arch}");
    }
}

#[test]
fn whoever_switched_sharplights_recognition_off_keeps_whisper_off_it_too() {
    // That "off" is a choice against Sharplight, so Whisper isn't handed to
    // it either, and the switch isn't made later.
    for (os, arch, _) in SHARPLIGHT_TRIED {
        let facts = facts_at(os, arch);
        let mut stored = serde_json::to_value(get_default_settings_for(&facts)).unwrap();
        let fields = stored.as_object_mut().unwrap();
        for key in SHARPLIGHT_SETTINGS {
            fields.insert(key.to_string(), serde_json::Value::Bool(false));
        }
        fields.remove(WHISPER_ON_MARK);

        let (settings, _) = loaded_with(&facts, Some(stored));
        assert!(!settings.recognition_through_sharplight, "{os} {arch}");
        assert!(!settings.whisper_through_sharplight, "{os} {arch}");

        // Switching Sharplight's recognition on again leaves Whisper's
        // setting to whoever switches it.
        let mut written = serde_json::to_value(&settings).unwrap();
        written["recognition_through_sharplight"] = serde_json::Value::Bool(true);
        let (again, changed) = loaded_with(&facts, Some(written));
        assert!(!again.whisper_through_sharplight, "{os} {arch}");
        assert!(!changed, "{os} {arch}");
    }
}

#[test]
fn a_store_from_before_both_switches_gets_both_where_off_was_no_choice() {
    // From before stage C on Windows and Linux: both settings are "off" as
    // they came, so stage C's switch goes first and Whisper's follows it. On
    // Apple silicon the first one was on as it came: "off" is a choice.
    for (os, arch, _) in SHARPLIGHT_TRIED {
        let facts = facts_at(os, arch);
        let mut stored = serde_json::to_value(get_default_settings_for(&facts)).unwrap();
        let fields = stored.as_object_mut().unwrap();
        for key in SHARPLIGHT_SETTINGS {
            fields.insert(key.to_string(), serde_json::Value::Bool(false));
        }
        fields.remove(STAGE_C_MARK);
        fields.remove(WHISPER_ON_MARK);

        let (settings, _) = loaded_with(&facts, Some(stored));
        let stage_c = STAGE_C_COMPUTERS.contains(&(os, arch));
        assert_eq!(
            settings.recognition_through_sharplight, stage_c,
            "{os} {arch}"
        );
        assert_eq!(settings.whisper_through_sharplight, stage_c, "{os} {arch}");
    }
}

#[test]
fn whisper_switched_on_by_hand_before_it_came_on_stays_on() {
    // Also where it comes off, as on an Intel Mac.
    for (os, arch, _) in SHARPLIGHT_TRIED {
        let facts = facts_at(os, arch);
        let mut stored = serde_json::to_value(get_default_settings_for(&facts)).unwrap();
        let fields = stored.as_object_mut().unwrap();
        fields.insert(
            "whisper_through_sharplight".to_string(),
            serde_json::Value::Bool(true),
        );
        fields.remove(WHISPER_ON_MARK);
        let (settings, _) = loaded_with(&facts, Some(stored));
        assert!(settings.whisper_through_sharplight, "{os} {arch}");
    }
}

#[test]
fn a_new_installation_has_no_switch_of_whispers_setting_left_to_make() {
    for (os, arch, _) in SHARPLIGHT_TRIED {
        let facts = facts_at(os, arch);
        let mut stored = serde_json::to_value(get_default_settings_for(&facts)).unwrap();
        assert_eq!(
            stored.get(WHISPER_ON_MARK),
            Some(&serde_json::Value::Bool(true)),
            "{os} {arch}"
        );
        // Switched off in a new installation, it stays off.
        stored["whisper_through_sharplight"] = serde_json::Value::Bool(false);
        let (settings, _) = loaded_with(&facts, Some(stored));
        assert!(!settings.whisper_through_sharplight, "{os} {arch}");
    }
}

#[test]
fn settings_stored_without_a_sharplight_setting_get_this_computers_factory_value() {
    // No release knew these settings before their factory values followed
    // the computer: a store without a key never chose, and gets the
    // factory value. Each key by itself: the one that is stored says the
    // opposite of its factory value here, and stays.
    for (os, arch, tried) in SHARPLIGHT_TRIED {
        let facts = facts_at(os, arch);
        for missing in [
            &SHARPLIGHT_SETTINGS[..],
            &SHARPLIGHT_SETTINGS[..1],
            &SHARPLIGHT_SETTINGS[1..],
        ] {
            let mut stored = serde_json::to_value(get_default_settings_for(&facts)).unwrap();
            let fields = stored.as_object_mut().unwrap();
            for key in SHARPLIGHT_SETTINGS {
                fields.insert(key.to_string(), serde_json::Value::Bool(!tried));
            }
            for key in missing {
                assert!(fields.remove(*key).is_some());
            }

            let (settings, changed) = loaded_with(&facts, Some(stored));
            let expected = |key: &str| missing.contains(&key) == tried;
            assert_eq!(
                settings.recognition_through_sharplight,
                expected(SHARPLIGHT_SETTINGS[0]),
                "{os} {arch}, missing {missing:?}"
            );
            assert_eq!(
                settings.whisper_through_sharplight,
                expected(SHARPLIGHT_SETTINGS[1]),
                "{os} {arch}, missing {missing:?}"
            );
            assert!(changed, "{os} {arch}, missing {missing:?}");

            // Stored now, it is the user's: a second read changes nothing.
            let written = serde_json::to_value(&settings).unwrap();
            for key in SHARPLIGHT_SETTINGS {
                assert!(written.get(key).is_some(), "{key}");
            }
            let (again, changed) = loaded_with(&facts, Some(written));
            assert!(!changed, "{os} {arch}, missing {missing:?}");
            assert_eq!(
                again.recognition_through_sharplight,
                settings.recognition_through_sharplight
            );
            assert_eq!(
                again.whisper_through_sharplight,
                settings.whisper_through_sharplight
            );
        }
    }
}

#[test]
fn a_stored_sharplight_setting_stays_whatever_the_computer() {
    // A value in the store is a choice, off as well as on: no computer's
    // factory value replaces it, and each setting is its own.
    for (os, arch, _) in SHARPLIGHT_TRIED {
        let facts = facts_at(os, arch);
        for measured in [false, true] {
            let mut stored = serde_json::to_value(get_default_settings_for(&facts)).unwrap();
            stored[SHARPLIGHT_SETTINGS[0]] = serde_json::Value::Bool(measured);
            stored[SHARPLIGHT_SETTINGS[1]] = serde_json::Value::Bool(!measured);
            let (settings, _) = loaded_with(&facts, Some(stored));
            assert_eq!(
                settings.recognition_through_sharplight, measured,
                "{os} {arch}"
            );
            assert_eq!(
                settings.whisper_through_sharplight, !measured,
                "{os} {arch}"
            );
        }
    }
}

#[test]
fn the_speech_worker_in_rust_is_off_as_the_settings_come_and_in_settings_from_before_it() {
    // DanyWhere: `speech_program`. Off means that nothing changes.
    let settings = get_default_settings();
    assert!(!settings.speech_worker_in_rust);

    let mut stored = serde_json::to_value(&settings).unwrap();
    let fields = stored.as_object_mut().unwrap();
    assert!(fields.remove("speech_worker_in_rust").is_some());
    let older: AppSettings = serde_json::from_value(stored.clone()).unwrap();
    assert!(!older.speech_worker_in_rust);

    // Switched on, it stays on: the file is read, not only written.
    stored["speech_worker_in_rust"] = serde_json::Value::Bool(true);
    let switched_on: AppSettings = serde_json::from_value(stored).unwrap();
    assert!(switched_on.speech_worker_in_rust);
}

#[test]
fn a_servers_access_key_stays_out_of_the_settings_dump() {
    // DanyWhere: the settings are logged whole at debug level.
    let mut settings = get_default_settings();
    settings.server_address = "wss://server.example:8443".to_string();
    settings.server_access_key = Secret::new("annas-key-0123456789");
    let out = format!("{settings:?}");
    assert!(!out.contains("annas-key"), "the key is in the dump");
    assert!(out.contains("server.example"), "the address is no secret");
    // The file and the frontend get the key itself.
    let stored = serde_json::to_value(&settings).unwrap();
    assert_eq!(stored["server_access_key"], "annas-key-0123456789");
}

#[test]
fn a_profiles_api_key_stays_out_of_the_settings_dump() {
    // DanyWhere: load_or_create_app_settings logs the whole settings at
    // debug level. Besides the defaults' keys (debug_output_redacts_api_keys)
    // every profile holds keys of its own; they must stay out too.
    let mut settings = get_default_settings();
    settings
        .post_process_api_keys
        .insert("anthropic".into(), "sk-ant-defaults-secret".into());
    let mut values = crate::profiles::ProfileValues::from_settings(&settings);
    values
        .post_process_api_keys
        .insert("openai".into(), "sk-profile-secret".into());
    settings.profiles.push(crate::profiles::Profile::new(
        "profile_1795300000001",
        "Work",
        values,
    ));
    let dump = format!("{:?}", settings);
    assert!(!dump.contains("defaults-secret"), "the defaults' key");
    assert!(!dump.contains("profile-secret"), "a profile's key");
    assert!(dump.contains("[REDACTED]"), "the keys are named as hidden");
}

/// Review of 2026-11-27, N7: two changes at once (OpenRouter's tier in
/// the background, the user in the window) both land.
#[test]
fn two_changes_of_the_settings_at_once_both_land() {
    let lock = std::sync::Arc::new(std::sync::Mutex::new(()));
    let stored = std::sync::Arc::new(std::sync::Mutex::new(Vec::<&str>::new()));
    let start = std::sync::Arc::new(std::sync::Barrier::new(2));
    let writers: Vec<_> = ["tier", "user"]
        .into_iter()
        .map(|who| {
            let (lock, stored, start) = (lock.clone(), stored.clone(), start.clone());
            std::thread::spawn(move || {
                start.wait();
                locked_update(
                    &lock,
                    || {
                        let read = stored.lock().unwrap().clone();
                        // Reading and writing the store takes a moment.
                        std::thread::sleep(std::time::Duration::from_millis(50));
                        read
                    },
                    |changed| *stored.lock().unwrap() = changed,
                    |changes| {
                        changes.push(who);
                        Ok(())
                    },
                )
                .expect("changes")
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    let mut landed = stored.lock().unwrap().clone();
    landed.sort_unstable();
    assert_eq!(landed, vec!["tier", "user"]);
}

#[test]
fn a_change_that_fails_writes_nothing() {
    let lock = std::sync::Mutex::new(());
    let written = std::cell::Cell::new(false);
    let result = locked_update(
        &lock,
        || 1,
        |_| written.set(true),
        |_| Err("refused".to_string()),
    );
    assert_eq!(result, Err("refused".to_string()));
    assert!(!written.get());
}

/// Step 1a of the layer rework: every write goes through the lock, so a
/// change that itself changes the settings would wait for its own lock
/// for ever. It is refused instead, and the outer change still lands.
#[test]
fn a_change_inside_a_change_is_refused_instead_of_hanging() {
    let lock = std::sync::Arc::new(std::sync::Mutex::new(()));
    let (done, result) = std::sync::mpsc::channel();
    let held = lock.clone();
    std::thread::spawn(move || {
        let inner = std::cell::RefCell::new(None);
        let outer = locked_update(
            &held,
            || 0,
            |_| {},
            |outer| {
                let nested = locked_update(
                    &held,
                    || 0,
                    |_| {},
                    |inner| {
                        *inner += 10;
                        Ok(())
                    },
                );
                *inner.borrow_mut() = Some(nested.map(|(_, after)| after));
                *outer += 1;
                Ok(())
            },
        );
        let _ = done.send((outer.map(|(_, after)| after), inner.into_inner()));
    });
    let (outer, inner) = result
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("a change inside a change hangs on the lock");
    assert!(matches!(inner, Some(Err(_))), "{inner:?}");
    assert_eq!(outer, Ok(1));
}

/// A new installation's file gets the factory settings, written once.
#[test]
fn loading_an_empty_file_stores_the_factory_settings() {
    let file = MemoryFile::default();
    let settings = load(&file);
    assert_eq!(file.writes(), 1);
    assert_eq!(
        file.stored(),
        Some(serde_json::to_value(&settings).unwrap())
    );
    load(&file);
    assert_eq!(file.writes(), 1, "the factory settings need no migration");
}

/// An older store is migrated on its first read and written back; the
/// next read finds nothing to change and writes nothing.
#[test]
fn loading_migrates_an_older_store_once() {
    let file = MemoryFile::holding(serde_json::json!({
        "selected_model": "parakeet-tdt-0.6b-v3",
        "app_language": "en"
    }));
    let first = load(&file);
    assert!(
        first.onboarding_completed,
        "migrated: a chosen model means onboarded"
    );
    assert_eq!(file.writes(), 1);
    let stored = file.stored().unwrap();
    assert_eq!(stored["onboarding_completed"], serde_json::json!(true));

    let second = load(&file);
    assert_eq!(file.writes(), 1, "a converged store is not written again");
    assert_eq!(
        serde_json::to_value(&second).unwrap(),
        serde_json::to_value(&first).unwrap()
    );
}

/// An older store, which a read migrates and writes back.
fn older_store() -> serde_json::Value {
    serde_json::json!({
        "selected_model": "parakeet-tdt-0.6b-v3",
        "app_language": "en"
    })
}

/// What another writer stores after `update` changed `older_store`'s
/// settings: migrated, with `history_limit` at 42.
fn older_store_changed_by_another_writer() -> serde_json::Value {
    let (mut settings, _) = loaded(Some(older_store()));
    settings.history_limit = 42;
    serde_json::to_value(&settings).unwrap()
}

/// A file on which another writer's change lands right after the first
/// read: the moment between a read and the write of what it migrated.
struct ChangedAfterFirstRead {
    file: MemoryFile,
    then: std::sync::Mutex<Option<serde_json::Value>>,
}

impl SettingsFile for ChangedAfterFirstRead {
    fn read(&self) -> Option<serde_json::Value> {
        let value = self.file.read();
        if let Some(next) = self.then.lock().unwrap().take() {
            self.file.write(next);
        }
        value
    }

    fn write(&self, value: serde_json::Value) {
        self.file.write(value);
    }
}

/// Review of 2026-12-05, no. 33: a read that migrates writes back only
/// what is stored when it writes, so a change another writer made after
/// the read stays.
#[test]
fn a_read_that_migrates_keeps_a_change_made_after_it_read() {
    let file = ChangedAfterFirstRead {
        file: MemoryFile::holding(older_store()),
        then: std::sync::Mutex::new(Some(older_store_changed_by_another_writer())),
    };
    let settings = load(&file);
    assert_eq!(
        file.file.stored().unwrap()["history_limit"],
        serde_json::json!(42),
        "the other writer's change is gone"
    );
    assert_eq!(settings.history_limit, 42);
    assert!(settings.onboarding_completed, "still migrated");
}

/// Review of 2026-12-05, no. 33: a read that migrates writes under the
/// lock of `update`, so it waits for a change in progress and doesn't undo
/// it.
#[test]
fn a_read_that_migrates_waits_for_a_change_in_progress() {
    let file = std::sync::Arc::new(MemoryFile::holding(older_store()));
    let held = SETTINGS_CHANGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let reader = {
        let file = std::sync::Arc::clone(&file);
        std::thread::spawn(move || load(&*file).history_limit)
    };
    std::thread::sleep(std::time::Duration::from_millis(300));
    let writes_while_held = file.writes();
    // The change in progress lands, then lets go of the lock.
    file.write(older_store_changed_by_another_writer());
    drop(held);
    let read = reader.join().expect("the read ends");
    assert_eq!(writes_while_held, 0, "written while a change held the lock");
    assert_eq!(
        file.stored().unwrap()["history_limit"],
        serde_json::json!(42),
        "the change in progress is gone"
    );
    assert_eq!(read, 42);
}

/// A read inside a change (`update` reads with `load`) migrates and writes
/// as before, without waiting for its own lock.
#[test]
fn a_change_of_an_older_store_migrates_it_and_lands() {
    let file = MemoryFile::holding(older_store());
    let (before, after) = update(&file, |settings| {
        settings.history_limit = 42;
        Ok(())
    })
    .expect("the change lands");
    assert!(before.onboarding_completed, "read migrated");
    assert_eq!(after.history_limit, 42);
    let stored = file.stored().unwrap();
    assert_eq!(stored["history_limit"], serde_json::json!(42));
    assert_eq!(stored["onboarding_completed"], serde_json::json!(true));
}

/// `update` writes the change and returns the settings before and after
/// it; a refused change writes nothing.
#[test]
fn updating_writes_the_change_or_nothing() {
    let file = MemoryFile::default();
    load(&file);
    let writes = file.writes();

    let (before, after) = update(&file, |settings| {
        settings.history_limit = 42;
        Ok(())
    })
    .expect("the change lands");
    assert_ne!(before.history_limit, 42);
    assert_eq!(after.history_limit, 42);
    assert_eq!(load(&file).history_limit, 42);
    assert_eq!(file.writes(), writes + 1);

    let refused = update(&file, |settings| {
        settings.history_limit = 7;
        Err("no".to_string())
    });
    assert_eq!(refused.map(|_| ()), Err("no".to_string()));
    assert_eq!(load(&file).history_limit, 42);
    assert_eq!(file.writes(), writes + 1);
}

/// Two different locks don't exclude each other: a change of one store
/// inside a change of another is fine.
#[test]
fn a_change_of_another_store_inside_a_change_lands() {
    let first = std::sync::Mutex::new(());
    let second = std::sync::Mutex::new(());
    let result = locked_update(
        &first,
        || 0,
        |_| {},
        |outer| {
            let (_, inner) = locked_update(
                &second,
                || 0,
                |_| {},
                |inner| {
                    *inner += 10;
                    Ok(())
                },
            )?;
            *outer += inner;
            Ok(())
        },
    );
    assert_eq!(result.map(|(_, after)| after), Ok(10));
}

/// DanyWhere: the live preview beside a model that doesn't stream is on
/// from the factory, so every model shows a dictation's words while it
/// records (the user, 2026-12-10). On every system, for a store from before
/// the switch and for a stored profile without it; a stored "off" stays off.
#[test]
fn the_live_preview_beside_the_model_is_on_from_the_factory() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        assert!(
            get_default_settings_for(&facts_on(platform)).live_preview_beside_model,
            "{platform:?}"
        );
    }
    let stored: AppSettings = serde_json::from_value(serde_json::json!({}))
        .expect("all AppSettings fields need serde defaults");
    assert!(stored.live_preview_beside_model);
    let profile: crate::profiles::ProfileValues =
        serde_json::from_value(serde_json::json!({})).expect("profile values parse");
    assert!(profile.live_preview_beside_model);
    let off: AppSettings =
        serde_json::from_value(serde_json::json!({ "live_preview_beside_model": false }))
            .expect("parses");
    assert!(!off.live_preview_beside_model);
}

/// DanyWhere stage 3a (2026-12-10): Earshot, in pure Rust, detects speech
/// instead of Silero through transcribe.cpp, which is to leave the package.
#[test]
fn earshot_detects_speech_from_the_factory() {
    assert_eq!(get_default_settings().vad_backend, VadBackend::Earshot);
}

/// Every release stored the detector with the rest of the settings, so the
/// new factory value alone would reach no existing installation: a store
/// from before the switch that holds Silero gets Earshot, once.
#[test]
fn a_store_from_before_the_switch_moves_from_silero_to_earshot() {
    let raw = serde_json::json!({
        "settings_schema_version": 3,
        "vad_backend": "silero"
    });
    let mut settings: AppSettings = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(settings.vad_backend, VadBackend::Silero);

    assert!(apply_settings_migrations(&mut settings, &raw));
    assert_eq!(settings.vad_backend, VadBackend::Earshot);
    assert_eq!(
        settings.settings_schema_version,
        CURRENT_SETTINGS_SCHEMA_VERSION
    );
}

/// Silero stays the way back while transcribe.cpp is in the package: chosen
/// after the switch, it stays chosen.
#[test]
fn silero_chosen_after_the_switch_stays() {
    let raw = serde_json::json!({
        "settings_schema_version": 4,
        "vad_backend": "silero"
    });
    let mut settings: AppSettings = serde_json::from_value(raw.clone()).unwrap();
    apply_settings_migrations(&mut settings, &raw);
    assert_eq!(settings.vad_backend, VadBackend::Silero);
}

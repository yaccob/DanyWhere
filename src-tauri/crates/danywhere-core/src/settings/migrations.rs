//! Reading the stored settings: completing them with the defaults,
//! salvaging what a broken store still holds, and migrating what an
//! older version wrote.

use super::*;

/// Reads the settings from `file`. A read also completes and migrates them
/// and writes that back; the helpers are idempotent, so this converges after
/// the first read of an older store.
///
/// DanyWhere (review of 2026-12-05, no. 33): the write-back takes the lock
/// of [`update`] and starts again from what is stored then, so a change
/// another writer made after the first read stays.
pub fn load(file: &dyn SettingsFile) -> AppSettings {
    let (settings, changed) = loaded(file.read());
    if !changed {
        return settings;
    }
    super::with_change_lock(|| {
        let (settings, changed) = loaded(file.read());
        if changed {
            file.write(serde_json::to_value(&settings).unwrap());
        }
        settings
    })
}

/// The settings in `stored`, completed and migrated, and whether that
/// changed them (the pure part of [`load`]).
pub(super) fn loaded(stored: Option<serde_json::Value>) -> (AppSettings, bool) {
    loaded_with(system_facts(), stored)
}

/// [`loaded`] where `facts` hold.
pub(super) fn loaded_with(
    facts: &SystemFacts,
    stored: Option<serde_json::Value>,
) -> (AppSettings, bool) {
    let (mut settings, mut changed) = match stored {
        Some(settings_value) => {
            let (mut settings, mut updated) =
                match serde_json::from_value::<AppSettings>(settings_value.clone()) {
                    Ok(settings) => (settings, false),
                    Err(e) => {
                        warn!("Failed to parse stored settings ({e}); salvaging valid fields");
                        (salvage_settings_with(facts, &settings_value), true)
                    }
                };

            if apply_settings_migrations_with(facts, &mut settings, &settings_value) {
                updated = true;
            }

            // Merge in any bindings added since this store was written.
            for (key, value) in default_bindings_on(facts.platform()) {
                if let std::collections::hash_map::Entry::Vacant(entry) =
                    settings.bindings.entry(key)
                {
                    debug!("Adding missing binding: {}", entry.key());
                    entry.insert(value);
                    updated = true;
                }
            }
            (settings, updated)
        }
        None => (get_default_settings_for(facts), true),
    };

    if ensure_post_process_defaults_everywhere(&mut settings) {
        changed = true;
    }

    // DanyWhere: the defaults on a new installation or the switch from the
    // profile "Standard", and the latest flat values where they belong.
    if crate::profiles::ensure_profiles(&mut settings) {
        changed = true;
    }

    (settings, changed)
}

/// Rebuilds settings from a store value that failed to deserialize as a whole.
/// Every stored field that is individually valid is kept; only broken values
/// (e.g. an enum variant written by a newer or older version) fall back to
/// their default. This means one bad field can never reset the rest of the
/// user's configuration (#1619).
#[cfg(test)]
pub(super) fn salvage_settings(stored: &serde_json::Value) -> AppSettings {
    salvage_settings_with(system_facts(), stored)
}

/// [`salvage_settings`] where `facts` hold.
pub(super) fn salvage_settings_with(
    facts: &SystemFacts,
    stored: &serde_json::Value,
) -> AppSettings {
    let Some(stored_map) = stored.as_object() else {
        warn!("Stored settings are not a JSON object; falling back to defaults");
        return get_default_settings_for(facts);
    };

    let mut merged = serde_json::to_value(get_default_settings_for(facts))
        .expect("default settings serialize to a JSON object");

    for (key, value) in stored_map {
        let previous = merged
            .as_object_mut()
            .expect("merged settings stay an object")
            .insert(key.clone(), value.clone());
        if serde_json::from_value::<AppSettings>(merged.clone()).is_err() {
            // Log only the key: values may hold secrets (e.g. API keys).
            warn!("Dropping invalid settings field '{key}', keeping its default");
            let map = merged
                .as_object_mut()
                .expect("merged settings stay an object");
            match previous {
                Some(previous) => map.insert(key.clone(), previous),
                None => map.remove(key),
            };
        }
    }

    serde_json::from_value(merged).unwrap_or_else(|e| {
        warn!("Failed to reassemble salvaged settings ({e}); falling back to defaults");
        get_default_settings_for(facts)
    })
}

#[cfg(test)]
pub(super) fn apply_settings_migrations(
    settings: &mut AppSettings,
    settings_value: &serde_json::Value,
) -> bool {
    apply_settings_migrations_with(system_facts(), settings, settings_value)
}

/// The migrations of a stored `settings_value`, where `facts` hold.
pub(super) fn apply_settings_migrations_with(
    facts: &SystemFacts,
    settings: &mut AppSettings,
    settings_value: &serde_json::Value,
) -> bool {
    let mut updated = false;

    // One-time onboarding migration: users with an explicit selected model have
    // already made it through model selection. Users who merely have compatible
    // files on disk should still see onboarding.
    if settings_value.get("onboarding_completed").is_none() {
        settings.onboarding_completed = !settings.selected_model.is_empty();
        updated = true;
    }

    // One-time What's New migration: migrations only run on an existing store
    // (fresh installs stamp the current version via get_default_settings). A
    // missing key here means a user upgrading from before it existed — blank it
    // so they see the current release's What's New, mirroring the onboarding
    // migration's explicit first-run-vs-upgrade decision.
    if settings_value.get("whats_new_last_seen_version").is_none() {
        settings.whats_new_last_seen_version = String::new();
        updated = true;
    }

    // DanyWhere: Handy's `push_to_talk` and its successor
    // `shortcut_activation` are read once by the step to start and hold
    // shortcuts (`start_keys::OldActivation`, from `end_keys::migrate`).

    // One-time storage limit migration (only while the new key is absent):
    // the count and age options gave way to a size limit for recordings.
    if settings_value.get("recording_storage_limit").is_none() {
        settings.recording_storage_limit =
            RecordingStorageLimit::for_retention(settings.recording_retention_period);
        updated = true;
    }

    // One-time spoken languages backfill for users onboarded before it was asked.
    // The guess always includes English, so it never decides a transcription
    // (`effective_language` only uses a lone language). Must run before the
    // Chinese script migrations: it reads `zh-Hans`/`zh-Hant`, and they read it.
    if settings.onboarding_completed && settings.spoken_languages.is_empty() {
        settings.spoken_languages = guessed_spoken_languages(settings, settings_value);
        updated = true;
    }

    // One-time Chinese script migration: the script used to be chosen through
    // `zh-Hans`/`zh-Hant` language intents. Split those into the recognition
    // language and the script setting; every other upgrading user keeps the
    // unconverted output they had. Only fresh installs get the locale default.
    if settings_value.get("chinese_script").is_none() {
        settings.chinese_script = match settings.selected_language.as_str() {
            "zh-Hans" => ChineseScript::Simplified,
            "zh-Hant" => ChineseScript::TraditionalTw,
            _ => ChineseScript::AsTranscribed,
        };
        if settings.chinese_script != ChineseScript::AsTranscribed {
            settings.selected_language = "zh".to_string();
        }
        updated = true;
    }

    // One-time Traditional split: `traditional` took its regional forms from
    // what was spoken (Hong Kong's for Cantonese, Taiwan's for Mandarin).
    // Keep Hong Kong's for people who speak Cantonese or whose OS's first
    // Traditional Chinese language is Hong Kong's or Macau's. People who
    // dictated both now get one region's forms for both.
    if settings_value
        .get("chinese_script")
        .and_then(|v| v.as_str())
        == Some("traditional")
    {
        let hong_kong = settings.spoken_languages.iter().any(|l| l == "yue")
            || os_languages().iter().find_map(|tag| {
                match crate::chinese_script::chinese_script_for_locale(tag) {
                    Some(s @ (ChineseScript::TraditionalTw | ChineseScript::TraditionalHk)) => {
                        Some(s)
                    }
                    _ => None,
                }
            }) == Some(ChineseScript::TraditionalHk);
        settings.chinese_script = if hong_kong {
            ChineseScript::TraditionalHk
        } else {
            ChineseScript::TraditionalTw
        };
        updated = true;
    }

    let stored_schema_version = settings_value
        .get("settings_schema_version")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    if stored_schema_version < 1 {
        // Before schema 1 this was a UI ordinal. Preserve the original safety
        // migration: a positive selection was ambiguous even in 0.1.
        let had_positive_legacy_selection = settings_value
            .get("transcribe_gpu_device")
            .and_then(|value| value.as_i64())
            .is_some_and(|value| value > 0);
        if had_positive_legacy_selection {
            settings.transcribe_accelerator = TranscribeAcceleratorSetting::Auto;
        }
    }
    if stored_schema_version < 2 {
        // transcribe.cpp 0.2 replaced integer registry indices with opaque
        // process-local handles. The old index was cleared here once; since
        // 358 b no card is kept at all (below).
        settings.settings_schema_version = CURRENT_SETTINGS_SCHEMA_VERSION;
        updated = true;
    }
    if stored_schema_version < 3 {
        // Linux's default clipboard restore delay went from 60ms to 500ms.
        // Someone not pasting through the clipboard has never used the delay,
        // so give them the new default for when they switch to Shift+Insert.
        // People already pasting through the clipboard keep their value.
        if facts.platform() == KeyPlatform::Linux
            && settings.paste_delay_after_ms == 60
            && !matches!(
                settings.paste_method,
                PasteMethod::CtrlV | PasteMethod::CtrlShiftV | PasteMethod::ShiftInsert
            )
        {
            settings.paste_delay_after_ms = paste_delay_after_ms_on(KeyPlatform::Linux);
        }
        settings.settings_schema_version = CURRENT_SETTINGS_SCHEMA_VERSION;
        updated = true;
    }
    if stored_schema_version < 4 {
        // DanyWhere stage 3a: Earshot detects speech instead of Silero, which
        // runs through transcribe.cpp. Every release stored the detector, so
        // a store from before holds Silero without anyone having chosen it;
        // it moves to Earshot once. Silero chosen after this stays chosen.
        if settings.vad_backend == VadBackend::Silero {
            settings.vad_backend = VadBackend::Earshot;
        }
        settings.settings_schema_version = CURRENT_SETTINGS_SCHEMA_VERSION;
        updated = true;
    }

    // The user's 358 b: "Hardware Acceleration" is "Auto" or "CPU". A store
    // that chose a particular card (`"gpu"`, read as Auto) or still holds
    // one is written once more without it, in silence.
    if settings_value.get("transcribe_gpu_device").is_some()
        || settings_value
            .get("transcribe_accelerator")
            .and_then(|v| v.as_str())
            == Some("gpu")
    {
        updated = true;
    }

    // One-time overlay migration (only while the new key is absent): the retired
    // overlay_position `none` meant "hide the overlay" → OverlayStyle::None; any
    // other position had it visible → Live. The position enum no longer has a
    // `none` variant (legacy "none" deserializes to Bottom via a serde alias), so
    // read the raw stored string to recover the old intent.
    if settings_value.get("overlay_style").is_none() {
        let was_hidden = settings_value
            .get("overlay_position")
            .and_then(|v| v.as_str())
            == Some("none");
        settings.overlay_style = if was_hidden {
            OverlayStyle::None
        } else {
            OverlayStyle::Live
        };
        updated = true;
    }

    // DanyWhere: the two settings that hand speech models to Sharplight
    // come as a rule says for the computer
    // (`recognition::on_from_the_factory`). No release knew either of them
    // before that rule, so a store without one never chose: it gets this
    // computer's factory value, each setting by itself. A stored value is a
    // choice and stays, off as well as on, but for the two switches below,
    // each made once where "off" was the old factory value.
    {
        use crate::recognition::{on_from_the_factory, Switch};
        if settings_value
            .get("recognition_through_sharplight")
            .is_none()
        {
            settings.recognition_through_sharplight =
                on_from_the_factory(Switch::Measured, facts.computer());
            updated = true;
        }
        if settings_value.get("whisper_through_sharplight").is_none() {
            settings.whisper_through_sharplight =
                on_from_the_factory(Switch::Whisper, facts.computer());
            updated = true;
        }
    }

    // DanyWhere: stage C of removing transcribe.cpp (357 c, the
    // coordinator's A158). Where the table's rows came with it, a store
    // without the marker kept the old factory value, off, and gets
    // Sharplight's recognition once; the marker keeps it from happening
    // again, so whoever switches it off afterwards keeps it off.
    if settings_value.get("recognition_stage_c_applied").is_none() {
        if crate::recognition::switched_on_by_stage_c(facts.computer()) {
            settings.recognition_through_sharplight = true;
        }
        settings.recognition_stage_c_applied = true;
        updated = true;
    }

    // DanyWhere: the same for Whisper's setting, which was off as it came on
    // every computer until the helper kept Whisper's whole text. So "off" in
    // a store without this mark is the old factory value on Apple silicon
    // too, and is switched on once where the setting now comes on. Not for
    // whoever switched Sharplight's recognition off: that is a choice against
    // Sharplight. This has to follow stage C's switch above, after which
    // "off" there is a choice on every computer.
    if settings_value.get("whisper_on_applied").is_none() {
        use crate::recognition::{on_from_the_factory, Switch};
        if settings.recognition_through_sharplight
            && on_from_the_factory(Switch::Whisper, facts.computer())
        {
            settings.whisper_through_sharplight = true;
        }
        settings.whisper_on_applied = true;
        updated = true;
    }

    // DanyWhere: the switch "Post Processing" becomes the mode
    // (`post_process_mode`, 2026-11-26), first in the flat values, which
    // the filling below gives the layers that lack it.
    if crate::post_process_mode::migrate_flat(settings, settings_value) {
        updated = true;
    }

    // DanyWhere: a stored profile without a profile value gets the flat
    // value it had (contract V5), after the migrations of the flat values
    // above and before those of a profile's own below, which win.
    if crate::profiles::fill_missing_values_from_flat(settings, settings_value) {
        updated = true;
    }
    // DanyWhere: the same for the defaults (`profile_layers`).
    if crate::profile_layers::fill_missing_defaults_from_flat(settings, settings_value) {
        updated = true;
    }
    // DanyWhere: the defaults' and every profile's own switch, before the
    // end shortcuts' steps, which read whether post-processing was reachable.
    if crate::post_process_mode::migrate_layers(settings, settings_value) {
        updated = true;
    }

    // DanyWhere: the end shortcuts take over "Append" (and before it the
    // trailing space and auto submit) and "Send Context", for the settings
    // and every stored profile; the retired shortcuts go. After the filling
    // above, as it reads what a profile had stored.
    if crate::end_keys::migrate(settings, settings_value) {
        updated = true;
    }

    // DanyWhere: one-time prompt library migration: the profiles' own copies
    // of their prompts become one library for all.
    if crate::prompt_library::migrate(settings, settings_value) {
        updated = true;
    }

    // DanyWhere: key combinations recorded with one side of a modifier
    // (`ctrl_left+space`) fire with either side; on every read, as it also
    // covers profiles imported since.
    if crate::key_sides::migrate_on(settings, facts.platform()) {
        updated = true;
    }

    updated
}

/// Likely spoken languages from existing settings and the OS; always includes English.
pub(super) fn guessed_spoken_languages(
    settings: &AppSettings,
    settings_value: &serde_json::Value,
) -> Vec<String> {
    // Read the stored value: a missing key may hold the locale default, not a choice.
    let picked_script = settings_value
        .get("chinese_script")
        .and_then(|v| v.as_str())
        .is_some_and(|script| script != "as_transcribed");
    let intent = settings.selected_language.as_str();
    // A script says Chinese, unless the language they picked already does.
    let picked_chinese = crate::chinese_script::chinese_script_for_locale(intent).is_some();
    let tags = [
        (intent != "auto").then_some(intent),
        (picked_script && !picked_chinese).then_some("zh"),
        Some(settings.app_language.as_str()),
    ]
    .into_iter()
    .flatten()
    .chain(os_languages().iter().map(String::as_str));
    crate::language_guess::suggested_languages(tags)
}

/// The OS's languages ([`SystemFacts`]; none in tests, so migrations are
/// deterministic).
pub(super) fn os_languages() -> &'static [String] {
    &system_facts().languages
}

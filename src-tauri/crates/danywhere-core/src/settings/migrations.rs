//! Reading the stored settings: completing them with the defaults,
//! salvaging what a broken store still holds, and migrating what an
//! older version wrote.

use super::*;
use crate::json_conversion::{JsonConversion, Serde};

/// Reads the settings from `file`. A read also completes and migrates them
/// and writes that back; the helpers are idempotent, so this converges after
/// the first read of an older store.
///
/// DanyWhere (review of 2026-12-05, no. 33): the write-back takes the lock
/// of [`update`] and starts again from what is stored then, so a change
/// another writer made after the first read stays.
///
/// DanyWhere: the read also moves the workflow in from the lists and keeps
/// it in step with them, and keeps every workflow beside the settings
/// (`workflow::stored`, plan of the workflows 2b and 2d): written after the
/// settings, under the same lock.
///
/// A read at the generation an earlier read found settled
/// ([`SettingsFile::settled_at`]) only completes the settings: it reads no
/// kept workflows and settles nothing, since every write settles what it
/// writes (review of W9, 2026-12-20: every `get_settings`, a dictation's
/// start among them, read workflows.json and settled every layer).
///
/// The value carries the file's [`SettingsFile::local_models`], so that
/// whoever asks it whether post-processing is ready asks this computer,
/// and its [`SettingsFile::effort_memory`], so that what a provider said
/// about effort holds for every value read.
pub fn load(file: &dyn SettingsFile) -> AppSettings {
    let mut settings = load_from(file);
    settings.local_models = file.local_models();
    settings.effort_memory = file.effort_memory();
    settings
}

/// [`load`] without what the value carries of this computer.
fn load_from(file: &dyn SettingsFile) -> AppSettings {
    let generation = file.generation();
    if let Some(at) = generation.filter(|at| file.settled_at() == Some(*at)) {
        let (settings, changed) = loaded_completed(system_facts(), file.read());
        if !changed && file.generation() == Some(at) {
            return settings;
        }
    }
    let kept = super::kept_workflows(file);
    let (stored, filled) = super::unread_limits::stored_in(file);
    let (settings, changed, now) = loaded_keeping(system_facts(), stored, kept.as_ref());
    if !changed && !filled && kept.as_ref() == Some(&now) {
        if let Some(at) = generation.filter(|at| file.generation() == Some(*at)) {
            file.note_settled(at);
        }
        return settings;
    }
    super::with_change_lock(|| {
        let kept = super::kept_workflows(file);
        let (stored, filled) = super::unread_limits::stored_in(file);
        let unread = stored.is_none() && file.earlier_run();
        let (mut settings, changed, now) = loaded_keeping(system_facts(), stored, kept.as_ref());
        // Nothing stored always counts as changed, so every load without
        // settings comes by here until something is stored.
        if unread {
            super::unread_limits::log_file_unread();
            super::unread_limits::delete_nothing(&mut settings);
        }
        if changed || filled {
            file.write(stored_value(&settings));
        }
        super::keep_workflows(file, kept.as_ref(), &now);
        if let Some(at) = file.generation() {
            file.note_settled(at);
        }
        settings
    })
}

/// The settings in `stored`, completed and migrated, and whether that
/// changed them (the pure part of [`load`]).
#[cfg(test)]
pub(super) fn loaded(stored: Option<serde_json::Value>) -> (AppSettings, bool) {
    loaded_with(system_facts(), stored)
}

/// The settings in `stored` as a start where `facts` hold reads them.
#[cfg(test)]
pub(crate) fn loaded_for(facts: &SystemFacts, stored: serde_json::Value) -> AppSettings {
    loaded_with(facts, Some(stored)).0
}

/// [`loaded_for`] with whether the start changed them.
#[cfg(test)]
pub(crate) fn loaded_with_change(
    facts: &SystemFacts,
    stored: serde_json::Value,
) -> (AppSettings, bool) {
    loaded_with(facts, Some(stored))
}

/// The settings in `stored` as a start where `facts` hold reads them,
/// before the workflow moved in: what a start read before it did.
#[cfg(test)]
pub(crate) fn loaded_before_workflows_for(
    facts: &SystemFacts,
    stored: serde_json::Value,
) -> AppSettings {
    loaded_completed(facts, Some(stored)).0
}

/// `stored` as a start of this version writes it back without the
/// workflow moved in (for the test that an older version reads the moved
/// file as before, in `danywhere-storage`'s old files).
#[cfg(any(test, feature = "test-support"))]
pub fn stored_before_workflows(stored: serde_json::Value) -> serde_json::Value {
    stored_value(&loaded_completed(system_facts(), Some(stored)).0)
}

/// [`loaded`] where `facts` hold.
#[cfg(test)]
pub(super) fn loaded_with(
    facts: &SystemFacts,
    stored: Option<serde_json::Value>,
) -> (AppSettings, bool) {
    let (settings, changed, _) = loaded_keeping(facts, stored, None);
    (settings, changed)
}

/// [`loaded_with`] with the workflows `kept` beside the settings, and the
/// workflows to keep now: every layer's workflow brought in line with its
/// lists last (`workflow::stored::settle`).
pub(super) fn loaded_keeping(
    facts: &SystemFacts,
    stored: Option<serde_json::Value>,
    kept: Option<&crate::workflow::stored::Kept>,
) -> (AppSettings, bool, crate::workflow::stored::Kept) {
    loaded_keeping_through(Serde, facts, stored, kept)
}

/// [`loaded_keeping`] with the stored JSON converted through `json`.
pub(super) fn loaded_keeping_through(
    json: impl JsonConversion,
    facts: &SystemFacts,
    stored: Option<serde_json::Value>,
    kept: Option<&crate::workflow::stored::Kept>,
) -> (AppSettings, bool, crate::workflow::stored::Kept) {
    let forwarded = stored.as_ref().and_then(typed_keys_forwarded);
    let (mut settings, mut changed) = loaded_completed_through(json, facts, stored);
    // DanyWhere: the workflow moves in from the four lists of shortcuts and
    // stays in step with them, after every migration of the lists above;
    // the lists stay as they are.
    let settled =
        crate::workflow::stored::settle_through(json, &mut settings, facts.platform(), kept);
    if settled.changed {
        changed = true;
    }
    // One name per key, in the lists and the workflows at once. Last: a
    // changed workflow an older app dropped is back beside the lists it was
    // changed beside only now, and is renamed and noted anew with them.
    let renamed = super::key_names::migrate(&mut settings, facts.platform());
    if let Some(on) = forwarded {
        crate::workflow::stored::at_every_end(&mut settings, on, facts.platform());
    }
    if renamed || forwarded.is_some() {
        let kept = Some(&settled.kept);
        let again =
            crate::workflow::stored::settle_through(json, &mut settings, facts.platform(), kept);
        return (settings, true, again.kept);
    }
    (settings, changed, settled.kept)
}

/// Whether the settings `stored` had typed keys forwarded after the text,
/// where they are from before the settings' schema 6: since then a step of
/// the workflows says it (`workflow::stored::at_every_end`), and this is asked
/// no more. As those versions read it: switched on once at schema 5, since
/// off left as it came and off chosen couldn't be told apart (the user,
/// 2026-12-18); from then on off where it is missing, and the factory's, on,
/// for a value that doesn't read.
fn typed_keys_forwarded(stored: &serde_json::Value) -> Option<bool> {
    let schema = stored.get("settings_schema_version");
    let schema = schema.and_then(|schema| schema.as_u64()).unwrap_or(0);
    let said = stored.get("forward_typed_keys");
    let on = said.is_some_and(|said| said.as_bool() != Some(false));
    (schema < 6).then_some(schema < 5 || on)
}

/// The settings in `stored`, completed and migrated, without the workflow
/// brought in line with the lists.
fn loaded_completed(facts: &SystemFacts, stored: Option<serde_json::Value>) -> (AppSettings, bool) {
    let (mut settings, changed) = loaded_completed_through(Serde, facts, stored);
    let renamed = super::key_names::migrate(&mut settings, facts.platform());
    (settings, changed || renamed)
}

/// [`loaded_completed`] with the stored JSON converted through `json`, the
/// keys still under the names they were stored with.
fn loaded_completed_through(
    json: impl JsonConversion,
    facts: &SystemFacts,
    stored: Option<serde_json::Value>,
) -> (AppSettings, bool) {
    // The workflows wait aside meanwhile (`workflow::stored::Aside`).
    let mut stored = stored;
    let aside = stored
        .as_mut()
        .map(crate::workflow::stored::Aside::take)
        .unwrap_or_default();
    let (mut settings, changed) = completed(json, facts, stored);
    aside.put_back(&mut settings);
    (settings, changed)
}

/// [`loaded_completed`] with the workflows aside.
fn completed(
    json: impl JsonConversion,
    facts: &SystemFacts,
    stored: Option<serde_json::Value>,
) -> (AppSettings, bool) {
    let (mut settings, mut changed) = match stored {
        Some(settings_value) => {
            // What the migrations read: the stored value, or after a
            // salvage what it kept, so that none of them brings a dropped
            // value back or takes it for a missing one.
            let (mut settings, mut updated, read) =
                match json.read::<AppSettings>(settings_value.clone()) {
                    Ok(settings) => (settings, false, settings_value),
                    Err(_) => {
                        // The error quotes the value it failed on, which may
                        // be a key or a person's text: not for the log.
                        warn!("Failed to parse stored settings; salvaging valid fields");
                        let salvaged = super::salvage::salvage(json, facts, &settings_value);
                        (salvaged.settings, true, salvaged.json)
                    }
                };

            if apply_settings_migrations_with(facts, &mut settings, &read) {
                updated = true;
            }

            // Merge in any bindings added since this store was written.
            for (key, value) in default_bindings_on(facts.platform(), facts.reads_selection()) {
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
    if crate::profiles::ensure_profiles_through(json, &mut settings) {
        changed = true;
    }

    // DanyWhere: this computer's id for the requests to a language model,
    // made once (`llm_request`).
    if settings.post_process_request_id.is_empty() {
        if let Some(id) = made_id() {
            settings.post_process_request_id = id;
            changed = true;
        }
    }

    (settings, changed)
}

/// A new id for the requests. In this crate's tests one fixed id, so that two
/// loads of the same store compare equal; `llm_request::new_id` has its own
/// test.
#[cfg(not(test))]
fn made_id() -> Option<String> {
    crate::llm_request::new_id()
}

#[cfg(test)]
fn made_id() -> Option<String> {
    Some("t3st1d".to_string())
}

/// Rebuilds settings from a store value that failed to deserialize as a whole.
/// Every stored value that is valid by itself is kept, entries of lists and
/// maps and a profile's values included; only broken ones (e.g. an enum
/// variant written by a newer or older version) fall back (`salvage`). This
/// means one bad value can never reset the rest of the user's configuration
/// (#1619).
#[cfg(test)]
pub(super) fn salvage_settings(stored: &serde_json::Value) -> AppSettings {
    super::salvage::salvage(Serde, system_facts(), stored).settings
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

    // DanyWhere: the switches of updates gave way to `update_checks` and
    // `news_after_update` (`updates`): on is `daily`, off `never`; the
    // switch "Show What's New After Updates" keeps what it held. Read
    // while the new key is missing: in a store from before, and after an
    // older version, started in between, wrote the file anew without the
    // keys it doesn't know. Every write keeps both switches beside the new
    // settings for such a version (`stored_value`), and while the new keys
    // are there, nothing reads them.
    if settings_value.get("update_checks").is_none() {
        if let Some(enabled) = settings_value
            .get("update_checks_enabled")
            .and_then(serde_json::Value::as_bool)
        {
            settings.update_checks = crate::updates::UpdateChecks::of_switch(enabled);
        }
        updated = true;
    }
    if settings_value.get("news_after_update").is_none() {
        if let Some(shown) = settings_value
            .get("show_whats_new_on_update")
            .and_then(serde_json::Value::as_bool)
        {
            settings.news_after_update = shown;
        }
        updated = true;
    }

    // DanyWhere: Handy's `push_to_talk` and its successor
    // `shortcut_activation` are read once by the step to start and hold
    // shortcuts (`start_keys::OldActivation`, from `end_keys::migrate`).

    // One-time storage limit migration (only while the new key is absent):
    // the count and age options gave way to a size limit for recordings.
    // Beside what an earlier run left the key is there by now
    // (`unread_limits`).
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
        settings.spoken_languages = guessed_spoken_languages(facts, settings, settings_value);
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
        // Version 4 chose another voice detector; the choice is gone since.
        settings.settings_schema_version = CURRENT_SETTINGS_SCHEMA_VERSION;
        updated = true;
    }
    if stored_schema_version < 5 {
        // On once, whatever it held ([`typed_keys_forwarded`]).
        settings.forward_typed_keys = true;
    }
    if stored_schema_version < 6 {
        // Typed keys to forward are a step of the workflows since version 6
        // ([`typed_keys_forwarded`]). The number is the note that this
        // happened, written in the same write, so a crash can neither lose
        // nor repeat it; an older version started in between keeps the number
        // (its migrations only raise a lower one).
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

    // DanyWhere: a setting stored before the note "chosen by the person"
    // (2026-12-11) holds a model or handing on set by the person, on the
    // server set then; and the choices of earlier servers are kept by
    // their host alone, without a password or a token
    // (`server_post_process_choice`).
    if settings_value
        .get("server_post_processing_chosen")
        .is_none()
        && crate::server_post_process_choice::note_from_before(settings)
    {
        updated = true;
    }
    if crate::server_post_process_choice::tidy(settings) {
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

    // DanyWhere: "Copy Last Transcript" gives its factory combination to
    // "Add to Context" of the collected context, once, in every layer
    // (`context_keys`), where a selection can be read; after the sides
    // above, so it sees `ctrl+shift+c`.
    if crate::context_keys::migrate(
        settings,
        settings_value,
        facts.platform(),
        facts.reads_selection(),
    ) {
        updated = true;
    }

    // DanyWhere: whether a layer gave a shortcut of the whole app the keys
    // "Add to Text" would get, asked before they leave the layers below.
    let text_keys_taken = crate::context_keys::text_keys_in_layers(
        settings,
        facts.platform(),
        facts.reads_selection(),
    );

    // DanyWhere: the shortcuts of the whole app leave the defaults and the
    // profiles, and "Switch Word List" becomes "Switch Profile" (`app_keys`);
    // after the steps of the shortcuts above, which still see them there.
    if crate::app_keys::migrate(
        settings,
        settings_value,
        &super::default_bindings_on(facts.platform(), facts.reads_selection()),
    ) {
        updated = true;
    }

    // DanyWhere: "Add to Text" comes in once, among the whole app's
    // shortcuts, after they left the layers above.
    if crate::context_keys::migrate_add_to_text(
        settings,
        facts.platform(),
        facts.reads_selection(),
        text_keys_taken,
    ) {
        updated = true;
    }

    // DanyWhere: "Add to Text" of a build in between moves from ⌃⇧X to
    // ⌃⇧T once, where it still has the keys it came with.
    if crate::context_keys::migrate_text_keys(settings, facts.platform()) {
        updated = true;
    }

    // DanyWhere: "Clear Text" and "Clear Context" come in once, without a
    // combination, among the whole app's shortcuts.
    if crate::context_keys::migrate_clear_keys(settings, facts.platform()) {
        updated = true;
    }

    updated
}

/// Likely spoken languages from existing settings and the OS; always includes English.
pub(super) fn guessed_spoken_languages(
    facts: &SystemFacts,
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
    .chain(facts.languages.iter().map(String::as_str));
    crate::language_guess::suggested_languages(tags)
}

/// The OS's languages ([`SystemFacts`]; none in tests, so migrations are
/// deterministic).
pub(super) fn os_languages() -> &'static [String] {
    &system_facts().languages
}

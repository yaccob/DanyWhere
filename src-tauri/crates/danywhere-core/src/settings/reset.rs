//! DanyWhere: "Reset All Settings" and its way back (the user's decision
//! of 2026-12-22, "617: Wie empfohlen", on the proposal of 2026-12-16).
//!
//! Every setting is in exactly one of three classes, here and nowhere
//! else, and a test fails for a setting in none of them:
//!
//! - [`KEPT`]: stays as it is: the server's address and key, the sign-ins'
//!   notes, History's and the recordings' limits (their factory values
//!   would delete recordings), and the notes that are no choice of the
//!   person's (the settings' schema, the news seen, the update's notice,
//!   the request id a server's cache knows, what DanyWhere did to the
//!   system's services, the offers already shown).
//! - [`MERGED`]: what the person wrote themselves stays and is gathered
//!   from every layer into the defaults: the providers' API keys (a
//!   profile's key for a provider the defaults have none for), the own
//!   providers with their address, the word lists, and the prompts they
//!   wrote (a factory prompt gets its factory text). A key that only a
//!   profile had takes that profile's address and model of its provider
//!   along, so it never goes to another server.
//! - [`RESET`]: everything else goes to its factory value, profiles, keys
//!   of every kind and the workflow included; the first setup runs again
//!   (`onboarding_completed`).
//!
//! The way back is a backup written before anything changes
//! ([`ResetBackup`], `settings-backups/before-reset.json` in the app):
//! where it can't be written and read back the same, nothing is reset.
//! It stays until the person restores it or deletes it; a second reset
//! keeps the first backup, so a restore brings the state before the first
//! reset; an earlier backup that doesn't read is set aside beside it,
//! never overwritten, and where that fails nothing is reset. [`restore`]
//! brings back what the reset changed, profiles, keys and workflows
//! included; what stays through a reset stays as it is now: [`KEPT`], and
//! each API key, own provider, word list, word and own prompt of the
//! defaults that the person added, changed or removed since
//! (`reset/restore.rs`).
//!
//! A reset writes the backup first, then the new settings through the
//! file's atomic write: a process ended in between leaves either the old
//! settings and the backup, which a restore gives back unchanged, or the
//! new ones and the backup.

use serde_json::{Map, Value};

use super::facts::system_facts;
use super::migrations::loaded_keeping;
use super::{load, stored_value, with_change_lock, AppSettings, SettingsFile};

mod restore;
pub use restore::restore;

/// Settings that keep their value through a reset (and whose value of
/// today a restore keeps).
pub const KEPT: &[&str] = &[
    // The server: its kind, address and key, and whether it is used.
    "server_kind",
    "server_address",
    "server_access_key",
    "server_enabled",
    "sharplight_address",
    "sharplight_access_key",
    // The sign-ins' notes; their tokens live in a file of their own.
    "chatgpt_signed_in",
    "chatgpt_host_id",
    "openrouter_connection",
    // History and the recordings: a factory value could delete recordings
    // (500 MB), and a reset is no new installation (90 days).
    "history_keep_for",
    "history_limit",
    "recording_retention_period",
    "recording_storage_limit",
    // Notes that are no choice of the person's.
    "settings_schema_version",
    "whats_new_last_seen_version",
    "update_notice",
    "post_process_request_id",
    "insert_service_shortcut_set",
    "dictation_service_shortcuts_written_at",
    "server_offer_seen",
    "server_only_offer_seen",
];

/// Settings that are gathered from every layer into the defaults
/// ([`reset_value`]); at the top of the file and in each layer.
pub const MERGED: &[&str] = &[
    "post_process_api_keys",
    "post_process_providers",
    "post_process_prompts",
    "word_lists",
    "custom_words",
    "profile_words",
    "active_word_list_id",
];

/// Settings that go to their factory value.
pub const RESET: &[&str] = &[
    "bindings",
    "hold_threshold_ms",
    "audio_feedback",
    "audio_feedback_volume",
    "sound_theme",
    "done_sound",
    "start_hidden",
    "start_page",
    "last_shown_page",
    "last_shown_manual",
    "last_shown_editor",
    "show_in_dock",
    "window_zoom",
    "autostart_enabled",
    "update_checks",
    "update_checks_enabled",
    "news_after_update",
    "show_whats_new_on_update",
    "selected_model",
    "onboarding_completed",
    "accessibility_skipped",
    "dictation_key_inserts",
    "dictation_service_when_idle",
    "input_method_guide_seen",
    "always_on_microphone",
    "selected_microphone",
    "selected_channel",
    "clamshell_microphone",
    "selected_output_device",
    "translate_to_english",
    "selected_language",
    "spoken_languages",
    "overlay_position",
    "debug_mode",
    "log_level",
    "dictation_context",
    "model_unload_timeout",
    "paste_method",
    "clipboard_handling",
    "auto_submit",
    "auto_submit_key",
    "post_process_mode",
    "post_process_provider_id",
    "post_process_models",
    "post_process_efforts",
    "post_process_selected_prompt_id",
    "post_process_prompt_order",
    "post_process_timeout_secs",
    "model_list_timeout_secs",
    "mute_while_recording",
    "raise_microphone_level",
    "append_trailing_space",
    "app_language",
    "theme",
    "lazy_stream_close",
    "airpods_mode",
    "keyboard_implementation",
    "show_tray_icon",
    "paste_delay_ms",
    "clipboard_notice_ms",
    "paste_delay_after_ms",
    "reliable_paste",
    "forward_typed_keys",
    "typing_tool",
    "external_script_path",
    "filler_word_removal_enabled",
    "custom_filler_words",
    "word_list_llm_check",
    "chinese_script",
    "transcribe_accelerator",
    "server_post_processing",
    "server_post_processing_chosen",
    "server_post_processing_choices",
    "server_post_processing_fallback",
    "server_model_switch_due",
    "speech_models_chosen_by_person",
    "signed_in_server",
    "speech_model_places_known",
    "remove_models_on_server",
    "too_short_hold_told",
    "not_set_up_told",
    "elevated_programs_told",
    "keeps_running_told",
    "extra_recording_buffer_ms",
    "vad_enabled",
    "long_form_chunking",
    "language_detection",
    "language_detection_window_secs",
    "overlay_style",
    "live_preview_beside_model",
    "profiles",
    "active_profile_id",
    "default_values",
    "profile_auto_by_app",
    "end_keys",
    "start_keys",
    "hold_keys",
    "instruction_keys",
    "history_box_height_newest",
    "history_box_height_other",
    "post_process_setup",
    "workflow",
];

/// A layer's values (`ProfileValues`) that are gathered into the defaults;
/// every other value of a layer goes to its factory value with the layer
/// ([`LAYER_RESET`]).
pub const LAYER_MERGED: &[&str] = &[
    "post_process_api_keys",
    "post_process_providers",
    "word_lists",
    "custom_words",
    "profile_words",
    "active_word_list_id",
];

/// A layer's values that go to their factory value.
pub const LAYER_RESET: &[&str] = &[
    "selected_model",
    "selected_language",
    "spoken_languages",
    "language_detection",
    "language_detection_window_secs",
    "translate_to_english",
    "chinese_script",
    "post_process_mode",
    "post_process_provider_id",
    "post_process_models",
    "post_process_efforts",
    "post_process_prompt_order",
    "context_age_limit_minutes",
    "context_max_entries",
    "context_char_budget",
    "filler_word_removal_enabled",
    "custom_filler_words",
    "audio_feedback",
    "audio_feedback_volume",
    "sound_theme",
    "done_sound",
    "mute_while_recording",
    "raise_microphone_level",
    "always_on_microphone",
    "selected_microphone",
    "selected_channel",
    "clamshell_microphone",
    "selected_output_device",
    "airpods_mode",
    "overlay_position",
    "overlay_style",
    "paste_method",
    "clipboard_handling",
    "clipboard_notice_ms",
    "typing_tool",
    "external_script_path",
    "context_excluded_apps",
    "post_process_timeout_secs",
    "vad_enabled",
    "long_form_chunking",
    "bindings",
    "end_keys",
    "start_keys",
    "hold_keys",
    "instruction_keys",
    "word_list_llm_check",
    "live_preview_beside_model",
    "context_scope",
    "workflow",
];

/// The backup's format.
const BACKUP_FORMAT: u64 = 1;

/// Where the backup before a reset is kept: written for the user only, as
/// the settings file is, and kept apart from the daily backups, which
/// never remove it.
pub trait ResetBackup {
    /// The backup's content; `Ok(None)` where there is none.
    fn read(&self) -> Result<Option<Value>, String>;
    /// Writes the backup; returns once it is on disk.
    fn write(&self, value: &Value) -> Result<(), String>;
    /// Removes the backup.
    fn remove(&self) -> Result<(), String>;
    /// Moves a backup that doesn't read to a name of its own beside it,
    /// with the same rights, so that a new one never overwrites it.
    fn set_aside(&self) -> Result<(), String>;
}

/// The backup before a reset, as [`ResetBackup`] keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Backup {
    /// When it was made, in milliseconds since the Unix epoch.
    pub made_at_ms: i64,
    /// The settings file as it was, byte for byte as JSON.
    pub settings: Value,
    /// The workflows kept beside it (`workflows.json`), where there were.
    pub workflows: Option<Value>,
}

impl Backup {
    fn to_json(&self) -> Value {
        serde_json::json!({
            "format": BACKUP_FORMAT,
            "made_at_ms": self.made_at_ms,
            "settings": self.settings,
            "workflows": self.workflows,
        })
    }

    /// The backup in `value`; `None` where it doesn't read as one.
    fn read(value: &Value) -> Option<Self> {
        let map = value.as_object()?;
        if map.get("format").and_then(Value::as_u64) != Some(BACKUP_FORMAT) {
            return None;
        }
        let settings = map.get("settings")?;
        if !settings.is_object() {
            return None;
        }
        Some(Self {
            made_at_ms: map.get("made_at_ms").and_then(Value::as_i64).unwrap_or(0),
            settings: settings.clone(),
            workflows: map
                .get("workflows")
                .filter(|value| !value.is_null())
                .cloned(),
        })
    }
}

/// When the backup in `backup` was made, where there is one that reads.
pub fn backup_made_at(backup: &dyn ResetBackup) -> Option<i64> {
    match backup.read() {
        Ok(Some(value)) => Backup::read(&value).map(|backup| backup.made_at_ms),
        Ok(None) => None,
        Err(error) => {
            log::warn!("The backup before a reset can't be read: {error}");
            None
        }
    }
}

/// What a reset did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reset {
    /// When the backup a restore brings back was made.
    pub backup_made_at_ms: i64,
    /// The backup was there from an earlier reset and stays as it was.
    pub earlier_backup_kept: bool,
}

/// Why a reset or a restore did nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResetFailure {
    /// The backup couldn't be written or didn't read back the same:
    /// nothing was reset.
    BackupNotWritten(String),
    /// There is no backup that reads: nothing was restored.
    NoBackup,
    /// A dictation, or work beside it, didn't end within
    /// [`WAITS_AT_MOST`]: nothing changed.
    Busy,
}

impl ResetFailure {
    /// The code the window names it by (`settings.storage.reset.failed`).
    pub fn code(&self) -> &'static str {
        match self {
            Self::BackupNotWritten(_) => "backup-not-written",
            Self::NoBackup => "no-backup",
            Self::Busy => "busy",
        }
    }
}

impl std::fmt::Display for ResetFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BackupNotWritten(reason) => {
                write!(f, "the backup before the reset can't be written: {reason}")
            }
            Self::NoBackup => write!(f, "there is no backup to restore"),
            Self::Busy => write!(f, "a dictation is still at work"),
        }
    }
}

/// Resets every setting of `file` by the rule of this module, after a
/// backup in `backup` (or the one an earlier reset left there); under the
/// lock of `settings::update`, so no change comes between the backup and
/// the reset. Where the backup can't be written, nothing changes.
/// `signed_in`: whether a sign-in to the Sharplight server at an address
/// outlasts the reset; its server is noted again at once, so that no later
/// sign-in counts as the first one (`server_model_choice::signed_in`).
pub fn reset_all(
    file: &dyn SettingsFile,
    backup: &dyn ResetBackup,
    now_ms: i64,
    signed_in: &dyn Fn(&str) -> bool,
) -> Result<Reset, ResetFailure> {
    let kept_sign_in = kept_sign_in(file, signed_in);
    let done = with_change_lock(|| {
        let raw = file.read();
        let current = stored_value(&load(file));
        let earlier = match backup.read() {
            Ok(Some(value)) => match Backup::read(&value) {
                Some(earlier) => Some(earlier),
                None => {
                    set_aside(backup, "it isn't a backup of this version's form")?;
                    None
                }
            },
            Ok(None) => None,
            Err(error) => {
                set_aside(backup, &error)?;
                None
            }
        };
        let done = match earlier {
            Some(earlier) => Reset {
                backup_made_at_ms: earlier.made_at_ms,
                earlier_backup_kept: true,
            },
            None => {
                let made = Backup {
                    made_at_ms: now_ms,
                    settings: raw.unwrap_or_else(|| current.clone()),
                    workflows: file.kept_workflows(),
                }
                .to_json();
                backup
                    .write(&made)
                    .map_err(ResetFailure::BackupNotWritten)?;
                match backup.read() {
                    Ok(Some(read)) if read == made => {}
                    Ok(_) => {
                        return Err(ResetFailure::BackupNotWritten(
                            "it doesn't read back the same".into(),
                        ))
                    }
                    Err(error) => return Err(ResetFailure::BackupNotWritten(error)),
                }
                Reset {
                    backup_made_at_ms: now_ms,
                    earlier_backup_kept: false,
                }
            }
        };
        let fresh = stored_value(&loaded_keeping(system_facts(), None, None).0);
        let mut value = reset_value(&current, &fresh);
        note_sign_in(&mut value, kept_sign_in.as_deref());
        file.write(value);
        file.keep_workflows(crate::workflow::stored::Kept::default().to_json());
        // Completed and settled as every start reads them.
        let settings = load(file);
        log::info!(
            "Every setting was reset ({} profiles went); the backup of {} restores them",
            current
                .get("profiles")
                .and_then(Value::as_array)
                .map_or(0, Vec::len),
            done.backup_made_at_ms
        );
        drop(settings);
        Ok(done)
    })?;
    file.changed();
    Ok(done)
}

/// The address of the Sharplight server a sign-in is kept to. Asked before
/// the settings' lock is held: a sign-in under way may wait for that one.
fn kept_sign_in(file: &dyn SettingsFile, signed_in: &dyn Fn(&str) -> bool) -> Option<String> {
    Some(load(file).sharplight_address).filter(|address| signed_in(address))
}

/// `server_model_choice::sign_in_outlasts` for settings as they are stored.
fn note_sign_in(value: &mut Value, kept: Option<&str>) {
    let Some(address) = kept else {
        return;
    };
    let Ok(mut settings) = serde_json::from_value::<AppSettings>(value.clone()) else {
        return;
    };
    crate::server_model_choice::sign_in_outlasts(&mut settings, address);
    if let Some(map) = value.as_object_mut() {
        map.insert("signed_in_server".into(), settings.signed_in_server.into());
    }
}

/// Sets an earlier backup that doesn't read aside, so that the new one
/// never overwrites it; where that fails, nothing is reset. The log names
/// why it didn't read, never what it holds.
fn set_aside(backup: &dyn ResetBackup, why: &str) -> Result<(), ResetFailure> {
    match backup.set_aside() {
        Ok(()) => {
            log::warn!("The backup of an earlier reset doesn't read ({why}); it was set aside");
            Ok(())
        }
        Err(error) => {
            log::warn!(
                "The backup of an earlier reset doesn't read ({why}) and can't be set aside: {error}"
            );
            Err(ResetFailure::BackupNotWritten(format!(
                "the earlier backup can't be set aside: {error}"
            )))
        }
    }
}

/// How long a reset or a restore waits for a dictation under way, and the
/// work beside it, to end, as the app's end lets it end.
pub const WAITS_AT_MOST: std::time::Duration = std::time::Duration::from_secs(120);

/// Holds every new start off once no dictation and no work beside it is
/// at work (`gate`, the update's gate held as `StartsHolder::Reset`),
/// looking again every `LOOK_AGAIN` for `at_most`; whether it holds.
/// `pause` waits between the looks.
pub fn hold_when_idle(
    gate: &dyn crate::updates::install::StartsGate,
    at_most: std::time::Duration,
    pause: &dyn Fn(std::time::Duration),
) -> bool {
    let look_again = crate::updates::install::LOOK_AGAIN;
    let mut waited = std::time::Duration::ZERO;
    loop {
        if gate.hold_if_idle() {
            return true;
        }
        if waited >= at_most {
            return false;
        }
        pause(look_again);
        waited += look_again;
    }
}

/// [`reset_all`] once a dictation under way ended ([`hold_when_idle`]).
/// New starts stay held after a reset that worked, for the restart that
/// follows it; a reset that did nothing lets them go again.
pub fn reset_when_idle(
    gate: &dyn crate::updates::install::StartsGate,
    file: &dyn SettingsFile,
    backup: &dyn ResetBackup,
    now_ms: impl FnOnce() -> i64,
    signed_in: &dyn Fn(&str) -> bool,
    pause: &dyn Fn(std::time::Duration),
) -> Result<Reset, ResetFailure> {
    if !hold_when_idle(gate, WAITS_AT_MOST, pause) {
        return Err(ResetFailure::Busy);
    }
    let done = reset_all(file, backup, now_ms(), signed_in);
    if done.is_err() {
        gate.release();
    }
    done
}

/// [`restore`] once a dictation under way ended, as [`reset_when_idle`].
pub fn restore_when_idle(
    gate: &dyn crate::updates::install::StartsGate,
    file: &dyn SettingsFile,
    backup: &dyn ResetBackup,
    signed_in: &dyn Fn(&str) -> bool,
    pause: &dyn Fn(std::time::Duration),
) -> Result<(), ResetFailure> {
    if !hold_when_idle(gate, WAITS_AT_MOST, pause) {
        return Err(ResetFailure::Busy);
    }
    let done = restore(file, backup, signed_in);
    if done.is_err() {
        gate.release();
    }
    done
}

/// Removes the backup before a reset, at the person's word.
pub fn delete_backup(backup: &dyn ResetBackup) -> Result<(), String> {
    backup.remove()
}

/// The settings `current` (as stored, completed) reset by the rule of this
/// module, with `fresh` the factory's (a new installation's, as stored).
pub fn reset_value(current: &Value, fresh: &Value) -> Value {
    let mut out = fresh.clone();
    let Some(out_map) = out.as_object_mut() else {
        return out;
    };
    for key in KEPT {
        if let Some(value) = current.get(*key) {
            out_map.insert((*key).to_string(), value.clone());
        }
    }
    let layers = layers_of(current);
    let fresh_defaults = fresh.get("default_values").cloned().unwrap_or(Value::Null);
    let merged = merged_layer(&layers, &fresh_defaults);
    for (key, value) in &merged {
        out_map.insert(key.clone(), value.clone());
        if let Some(defaults) = out_map
            .get_mut("default_values")
            .and_then(Value::as_object_mut)
        {
            defaults.insert(key.clone(), value.clone());
        }
    }
    out_map.insert(
        "post_process_prompts".into(),
        merged_prompts(
            current.get("post_process_prompts"),
            fresh.get("post_process_prompts"),
        ),
    );
    out
}

/// The layers of `settings`, the defaults first, then each profile's
/// values in the settings' order; the flat values where a store has no
/// defaults.
fn layers_of(settings: &Value) -> Vec<&Value> {
    let mut layers = Vec::new();
    match settings
        .get("default_values")
        .filter(|value| value.is_object())
    {
        Some(defaults) => layers.push(defaults),
        None => layers.push(settings),
    }
    if let Some(profiles) = settings.get("profiles").and_then(Value::as_array) {
        layers.extend(profiles.iter().filter_map(|profile| profile.get("values")));
    }
    layers
}

/// The values of [`LAYER_MERGED`] gathered from `layers` (the defaults
/// first) over the factory's defaults `fresh`, and the model of each
/// provider whose key comes from a profile (`post_process_models`).
fn merged_layer(layers: &[&Value], fresh: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    let sources = key_sources(layers);
    out.insert("post_process_api_keys".into(), merged_keys(layers));
    out.insert(
        "post_process_providers".into(),
        merged_providers(layers, fresh, &sources),
    );
    out.insert(
        "post_process_models".into(),
        models_with_keys(layers, fresh, &sources),
    );
    out.insert("word_lists".into(), merged_by_id(layers, "word_lists"));
    for words in ["custom_words", "profile_words"] {
        out.insert(words.into(), merged_words(layers, words));
    }
    let active_list = layers
        .first()
        .and_then(|defaults| defaults.get("active_word_list_id"))
        .cloned()
        .unwrap_or(Value::Null);
    out.insert("active_word_list_id".into(), active_list);
    out
}

/// Whether `layer` holds a key for `provider` that isn't empty.
fn has_key(layer: &Value, provider: &str) -> bool {
    layer
        .get("post_process_api_keys")
        .and_then(|keys| keys.get(provider))
        .and_then(Value::as_str)
        .is_some_and(|key| !key.is_empty())
}

/// For each provider whose key the defaults lack, the profile's layer the
/// key comes from (the first that has one): its address and model come
/// along with it, so the key never reaches another server than its own.
fn key_sources(layers: &[&Value]) -> Vec<(String, usize)> {
    let mut sources: Vec<(String, usize)> = Vec::new();
    let Some(defaults) = layers.first() else {
        return sources;
    };
    for (index, layer) in layers.iter().enumerate().skip(1) {
        let Some(keys) = layer
            .get("post_process_api_keys")
            .and_then(Value::as_object)
        else {
            continue;
        };
        for provider in keys.keys() {
            if has_key(layer, provider)
                && !has_key(defaults, provider)
                && sources.iter().all(|(seen, _)| seen != provider)
            {
                sources.push((provider.clone(), index));
            }
        }
    }
    sources
}

/// The factory's models, and each moved key's model from its layer.
fn models_with_keys(layers: &[&Value], fresh: &Value, sources: &[(String, usize)]) -> Value {
    let mut models = fresh
        .get("post_process_models")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (provider, index) in sources {
        if let Some(model) = layers[*index]
            .get("post_process_models")
            .and_then(|models| models.get(provider))
            .filter(|model| model.as_str().is_some_and(|model| !model.is_empty()))
        {
            models.insert(provider.clone(), model.clone());
        }
    }
    Value::Object(models)
}

/// Every layer's API keys: the defaults' own, then each profile's for a
/// provider no layer before had a key for.
fn merged_keys(layers: &[&Value]) -> Value {
    let mut keys = Map::new();
    for layer in layers {
        let Some(map) = layer
            .get("post_process_api_keys")
            .and_then(Value::as_object)
        else {
            continue;
        };
        for (provider, key) in map {
            let has = keys
                .get(provider)
                .and_then(Value::as_str)
                .is_some_and(|key| !key.is_empty());
            let gives = key.as_str().is_some_and(|key| !key.is_empty());
            if !has && (gives || !keys.contains_key(provider)) {
                keys.insert(provider.clone(), key.clone());
            }
        }
    }
    Value::Object(keys)
}

/// The factory's providers, an editable address as the layer of its key
/// had it (the defaults, else the profile whose key moved, `sources`),
/// else as the defaults, else the first profile had it, and every provider
/// of the person's own that a layer has.
fn merged_providers(layers: &[&Value], fresh: &Value, sources: &[(String, usize)]) -> Value {
    let mut providers: Vec<Value> = fresh
        .get("post_process_providers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut taken: Vec<String> = Vec::new();
    // The layers of moved keys first, for their providers alone.
    let first = |index: usize| -> Vec<&Value> {
        layers[index]
            .get("post_process_providers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|provider| {
                let id = provider.get("id").and_then(Value::as_str);
                sources
                    .iter()
                    .any(|(source, at)| *at == index && Some(source.as_str()) == id)
            })
            .collect()
    };
    let moved: Vec<&Value> = sources
        .iter()
        .map(|(_, index)| *index)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .flat_map(first)
        .collect();
    let in_order = moved.into_iter().chain(
        layers
            .iter()
            .filter_map(|layer| layer.get("post_process_providers"))
            .filter_map(Value::as_array)
            .flatten(),
    );
    for provider in in_order {
        let Some(id) = provider.get("id").and_then(Value::as_str) else {
            continue;
        };
        if taken.iter().any(|seen| seen == id) {
            continue;
        }
        taken.push(id.to_string());
        match providers
            .iter_mut()
            .find(|factory| factory.get("id").and_then(Value::as_str) == Some(id))
        {
            Some(factory) => {
                let editable = factory
                    .get("allow_base_url_edit")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if editable {
                    *factory = provider.clone();
                }
            }
            None => providers.push(provider.clone()),
        }
    }
    Value::Array(providers)
}

/// The entries of the list `field` of every layer, each id once, the
/// first layer's first.
fn merged_by_id(layers: &[&Value], field: &str) -> Value {
    let mut out: Vec<Value> = Vec::new();
    for layer in layers {
        let Some(list) = layer.get(field).and_then(Value::as_array) else {
            continue;
        };
        for entry in list {
            let id = entry.get("id");
            if out.iter().all(|seen| seen.get("id") != id) {
                out.push(entry.clone());
            }
        }
    }
    Value::Array(out)
}

/// The words of `field` of every layer, each once, in their order.
fn merged_words(layers: &[&Value], field: &str) -> Value {
    let mut out: Vec<Value> = Vec::new();
    for layer in layers {
        let Some(list) = layer.get(field).and_then(Value::as_array) else {
            continue;
        };
        for word in list {
            if !out.contains(word) {
                out.push(word.clone());
            }
        }
    }
    Value::Array(out)
}

/// The factory's prompts with their factory text, then every prompt of the
/// person's own.
fn merged_prompts(current: Option<&Value>, fresh: Option<&Value>) -> Value {
    let mut out: Vec<Value> = fresh.and_then(Value::as_array).cloned().unwrap_or_default();
    for prompt in current.and_then(Value::as_array).into_iter().flatten() {
        let id = prompt.get("id");
        if out.iter().all(|factory| factory.get("id") != id) {
            out.push(prompt.clone());
        }
    }
    Value::Array(out)
}

/// A [`ResetBackup`] in memory, for tests here and elsewhere.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use serde_json::Value;
    use std::sync::Mutex;

    /// The backup in memory; it may refuse to be written, not read, or
    /// refuse to be set aside.
    #[derive(Default)]
    pub struct MemoryBackup {
        kept: Mutex<Option<Value>>,
        refuses: Mutex<Option<String>>,
        unreadable: Mutex<Option<String>>,
        refuses_set_aside: Mutex<Option<String>>,
        set_aside: Mutex<Vec<Option<Value>>>,
    }

    impl MemoryBackup {
        /// A backup that can't be written, for `reason`.
        pub fn refusing(reason: &str) -> Self {
            let backup = Self::default();
            *backup.refuses.lock().unwrap() = Some(reason.to_string());
            backup
        }

        /// A backup there that can't be read, for `reason`.
        pub fn unreadable(reason: &str) -> Self {
            let backup = Self::default();
            *backup.unreadable.lock().unwrap() = Some(reason.to_string());
            backup
        }

        /// A backup there that holds `value`.
        pub fn holding(value: Value) -> Self {
            let backup = Self::default();
            *backup.kept.lock().unwrap() = Some(value);
            backup
        }

        /// It can't be set aside from now on, for `reason`.
        pub fn refuse_set_aside(&self, reason: &str) {
            *self.refuses_set_aside.lock().unwrap() = Some(reason.to_string());
        }

        /// What it holds.
        pub fn held(&self) -> Option<Value> {
            self.kept.lock().unwrap().clone()
        }

        /// How many backups were set aside.
        pub fn set_aside_count(&self) -> usize {
            self.set_aside.lock().unwrap().len()
        }
    }

    impl super::ResetBackup for MemoryBackup {
        fn read(&self) -> Result<Option<Value>, String> {
            if let Some(reason) = self.unreadable.lock().unwrap().clone() {
                return Err(reason);
            }
            Ok(self.held())
        }

        fn write(&self, value: &Value) -> Result<(), String> {
            if let Some(reason) = self.refuses.lock().unwrap().clone() {
                return Err(reason);
            }
            *self.unreadable.lock().unwrap() = None;
            *self.kept.lock().unwrap() = Some(value.clone());
            Ok(())
        }

        fn remove(&self) -> Result<(), String> {
            *self.unreadable.lock().unwrap() = None;
            *self.kept.lock().unwrap() = None;
            Ok(())
        }

        fn set_aside(&self) -> Result<(), String> {
            if let Some(reason) = self.refuses_set_aside.lock().unwrap().clone() {
                return Err(reason);
            }
            *self.unreadable.lock().unwrap() = None;
            let held = self.kept.lock().unwrap().take();
            self.set_aside.lock().unwrap().push(held);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests;

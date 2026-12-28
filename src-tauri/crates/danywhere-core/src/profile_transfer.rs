//! DanyWhere: exporting a profile to a YAML file and importing one.
//!
//! The file holds one profile (its name, values and applications), never the
//! global settings. The API key of the profile's post-processing provider
//! always travels with it, encrypted with a password chosen at export
//! ([`crate::profile_export`]); a profile that needs no key needs no password.
//! An import can always leave the key out, e.g. when the password is unknown.
//!
//! DanyWhere: the API keys are profile values (P6), so the file never holds
//! the profile's keys themselves ([`NOT_EXPORTED`]), only that one encrypted
//! key. An imported profile gets the keys in use here, and the file's key for
//! its provider; it never replaces another profile's key.
//!
//! DanyWhere's prompts are one library for all profiles (`prompt_library`),
//! so the file also carries the texts of the profile's active prompts
//! ([`ExportedProfile::prompts`]); an import reuses or adds them, never
//! overwriting a prompt.
//!
//! This module works on a file's text alone: the app writes the export's
//! text and reads the file to import with `danywhere_storage::profile_file`.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::append_text::KeyPlatform;
use crate::notices::NoticeStoreHost;
use crate::profile_export::{
    self, EncryptedSecret, ExportError, ExportedApiKey, ProfileExportFile,
};
use crate::profile_import_trust::{self, ImportConsent};
use crate::profile_layers::HeldOwn;
use crate::profiles::{self, Profile, ProfileValues};
use crate::settings::{AppSettings, LLMPrompt};
use crate::settings_access::{self, SettingsAccess};
use crate::workflow::stored::from_file::{self, Taken, WorkflowNotTaken};
use crate::workflow::OTHER_KEY;

/// Profile values a file never holds: the API keys, in plain text in the
/// settings. The provider's key travels encrypted ([`key_to_export`]).
pub const NOT_EXPORTED: &[&str] = &["post_process_api_keys"];

/// How many of the profiles an import came from it remembers
/// ([`Profile::came_from`]).
const CAME_FROM_KEPT: usize = 8;

/// What went wrong, as a code the frontend translates.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum TransferErrorCode {
    ProfileNotFound,
    /// The profile carries an API key, so the export needs a password.
    PasswordRequired,
    EmptyPassword,
    /// Wrong password, or the encrypted key in the file was changed.
    WrongPassword,
    /// Not a profile file, or one from a newer DanyWhere.
    UnsupportedFormat,
    /// A damaged or incomplete file.
    Malformed,
    /// The file could not be read or written.
    Io,
    /// One of the profile's own shortcuts (cancel) lies on a key of the
    /// workflow changed on the page that it would follow here; the detail
    /// is the refusal's code (`conflict:workflow:<exit>@<profile>`).
    WorkflowKey,
    Internal,
}

/// An error of an export or import: a code and, for the log, what only Rust
/// knows.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct TransferError {
    pub code: TransferErrorCode,
    pub detail: Option<String>,
}

impl TransferError {
    fn new(code: TransferErrorCode) -> Self {
        Self { code, detail: None }
    }

    pub fn with_detail(code: TransferErrorCode, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: Some(detail.into()),
        }
    }
}

impl From<ExportError> for TransferError {
    fn from(error: ExportError) -> Self {
        match error {
            ExportError::EmptyPassword => TransferError::new(TransferErrorCode::EmptyPassword),
            ExportError::WrongPassword => TransferError::new(TransferErrorCode::WrongPassword),
            ExportError::UnsupportedFormat(what) => {
                TransferError::with_detail(TransferErrorCode::UnsupportedFormat, what)
            }
            ExportError::Malformed(what) => {
                TransferError::with_detail(TransferErrorCode::Malformed, what)
            }
            ExportError::Internal(what) => {
                TransferError::with_detail(TransferErrorCode::Internal, what)
            }
        }
    }
}

/// What the import dialog needs to know about a file before anything is
/// imported.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ImportPreview {
    /// The profile's name as stored in the file.
    pub name: String,
    /// Whether the file carries an encrypted API key.
    pub has_api_key: bool,
    /// The provider the key belongs to.
    pub provider_id: Option<String>,
    /// The applications the profile would be used for by itself: the
    /// file's, without those another profile here already has.
    pub apps: Vec<String>,
    /// The file's applications another profile here already has, which it
    /// doesn't get.
    pub dropped_apps: Vec<String>,
    /// Where its dictations would be post-processed; `None` while it never
    /// post-processes.
    pub post_process: Option<PreviewPostProcess>,
    /// What the import takes from the file only when the user allows it
    /// ([`profile_import_trust`]), each as the dialog shows it.
    pub needs_consent: ImportConsent,
    /// How much of its workflow's steps can't be shown as it is written and
    /// is left out whatever the user allows (`profile_import_steps`).
    pub hidden_steps: u32,
    /// Whether it brings a workflow a person changed in the diagram, which
    /// applies after the import.
    pub own_workflow: bool,
    /// Why the workflow it brings isn't taken.
    pub workflow_not_taken: Option<WorkflowNotTaken>,
    /// The key combinations it uses, each once.
    pub keys: Vec<FileKey>,
    /// The names of the prompts the file brings.
    pub prompts: Vec<String>,
    /// Its speech model, where that isn't the one of the defaults here.
    pub speech_model: Option<String>,
}

/// A key combination a profile's file uses.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct FileKey {
    pub keys: String,
    /// The whole app's shortcut that has these keys here (its binding id).
    pub taken_by: Option<String>,
    /// The shown names of the defaults and the profiles here that have a
    /// shortcut on these keys.
    pub used_by: Vec<String>,
    /// Whether the keyboard library in use here takes them.
    pub works_here: bool,
}

/// The provider and model an imported profile would post-process with.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct PreviewPostProcess {
    pub provider_id: String,
    pub model: String,
}

/// What to do when the file's key differs from the key stored here for the
/// same provider.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum KeyConflictChoice {
    /// Import nothing and report the conflict, so the user can be asked.
    Ask,
    /// Store the file's key instead.
    Replace,
    /// Keep the stored key and import the profile.
    Keep,
}

/// What happened to the file's API key.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportedKey {
    /// The file had none, or it was left out.
    None,
    /// No key was stored for the provider; the file's is now.
    Added,
    /// The stored key was replaced by the file's.
    Replaced,
    /// The stored key differs and was kept.
    Kept,
    /// The stored key is the same as the file's.
    Same,
}

/// The result of an import.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct ImportResult {
    /// The new profile; `None` when the import stopped at a key conflict.
    pub profile: Option<Profile>,
    pub key: ImportedKey,
    /// Set when the file's key differs from the stored one and the choice was
    /// [`KeyConflictChoice::Ask`]; nothing was imported then. DanyWhere:
    /// never set since the keys are profile values: the imported profile
    /// gets its own key and no other profile's key changes.
    pub conflict_provider_id: Option<String>,
    /// Applications of the file's profile that another profile here is
    /// already used for, so the new profile doesn't get them.
    pub dropped_apps: Vec<String>,
    /// DanyWhere: the profile's start, hold, end and instruction shortcuts
    /// left out, since one of the whole app's shortcuts here has their keys
    /// (`app_keys::left_out_for_import`).
    pub left_out_keys: Vec<crate::app_keys::LeftOutKey>,
}

/// A profile as an export file holds it: the profile itself and the texts
/// of its active prompts, in order (`prompt_library`), and of those a
/// shortcut or a step of its workflow names, next to its fields.
/// A file from before the library has its prompts in the profile's values
/// instead (`prompt_library::prepare_import`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct ExportedProfile {
    #[serde(flatten)]
    pub profile: Profile,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prompts: Vec<LLMPrompt>,
    /// Whether its workflow is its own rather than the defaults', which it
    /// followed; `None` in a file from before this was noted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_workflow: Option<bool>,
    /// What of its values it held as its own and what it had switched off;
    /// `None` in a file from before this was noted, whose profile holds as
    /// its own only what differs from the defaults here. An older app reads
    /// past it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_own: Option<HeldOwn>,
    /// Whether the person chose its speech model themselves, since they
    /// last signed in to a server (`server_model_choice`); `None` in a file
    /// from before this was noted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speech_model_chosen: Option<bool>,
}

impl From<Profile> for ExportedProfile {
    fn from(profile: Profile) -> Self {
        Self {
            profile,
            prompts: Vec::new(),
            own_workflow: None,
            held_own: None,
            speech_model_chosen: None,
        }
    }
}

impl std::ops::Deref for ExportedProfile {
    type Target = Profile;

    fn deref(&self) -> &Profile {
        &self.profile
    }
}

impl std::ops::DerefMut for ExportedProfile {
    fn deref_mut(&mut self) -> &mut Profile {
        &mut self.profile
    }
}

/// A decrypted API key and its provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderKey {
    pub provider_id: String,
    pub key: String,
}

/// The API key that travels with `profile`: its provider's, while it may
/// post-process (its mode isn't "never") and has a key for that provider.
/// `profile` is as [`profile_for_export`] gives it (the active one with the
/// flat values).
pub fn key_to_export(profile: &Profile) -> Option<ProviderKey> {
    if !profile.values.post_process_mode.allows() {
        return None;
    }
    let provider_id = &profile.values.post_process_provider_id;
    profile
        .values
        .post_process_api_keys
        .get(provider_id)
        .filter(|key| !key.trim().is_empty())
        .map(|key| ProviderKey {
            provider_id: provider_id.clone(),
            key: key.clone(),
        })
}

/// Profile `id` as it is exported: its effective values (the latest flat
/// ones for what is in use) without its coupling, which an import decides
/// anew against the defaults there (open question 1, recommendation b).
/// The defaults (`DEFAULT_PROFILE_ID`) export as a profile with their shown
/// name.
pub fn profile_for_export(
    settings: &AppSettings,
    id: &str,
    default_name: &str,
) -> Result<Profile, TransferError> {
    let not_found =
        || TransferError::with_detail(TransferErrorCode::ProfileNotFound, id.to_string());
    let values = profiles::values_of(settings, id).ok_or_else(not_found)?;
    // A profile that follows the defaults' workflow carries theirs (review
    // of W9).
    let values = crate::workflow::stored::followed(settings, values);
    let mut profile = if id == profiles::DEFAULT_PROFILE_ID {
        Profile::new(id, default_name, values)
    } else {
        let mut profile = settings
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .cloned()
            .ok_or_else(not_found)?;
        profile.values = values;
        profile
    };
    profile.name = profiles::display_name(&profile, default_name);
    profile.own.clear();
    profile.own_entries.clear();
    // DanyWhere: only the active prompts travel (`prompt_library`).
    crate::prompt_library::keep_active_entries(&mut profile.values);
    Ok(profile)
}

/// Whether exporting profile `id` asks for a password.
pub fn needs_password(settings: &AppSettings, id: &str) -> Result<bool, TransferError> {
    let profile = profile_for_export(settings, id, "")?;
    Ok(key_to_export(&profile).is_some())
}

/// The YAML of profile `id`, its key encrypted by `encrypt` with `password`.
fn build_export_with<F>(
    settings: &AppSettings,
    id: &str,
    default_name: &str,
    password: Option<&str>,
    encrypt: F,
) -> Result<String, TransferError>
where
    F: Fn(&str, &str) -> Result<EncryptedSecret, ExportError>,
{
    let profile = profile_for_export(settings, id, default_name)?;
    let layer = settings.profiles.iter().find(|profile| profile.id == id);
    // The defaults hold nothing against themselves.
    let defaults = profiles::default_values(settings);
    let mut held_own = layer
        .map(|layer| HeldOwn::of(layer, &defaults))
        .unwrap_or_default();
    held_own.keep_key_of(
        key_to_export(&profile)
            .map(|key| key.provider_id)
            .as_deref(),
    );
    let api_key = match key_to_export(&profile) {
        Some(key) => {
            let password =
                password.ok_or_else(|| TransferError::new(TransferErrorCode::PasswordRequired))?;
            Some(ExportedApiKey {
                provider_id: key.provider_id,
                secret: encrypt(password, &key.key)?,
            })
        }
        None => None,
    };
    // DanyWhere: the texts of its active prompts (`prompt_library`), and of
    // those a shortcut or a step names, which needn't be active.
    let mut prompts = crate::prompt_library::export_prompts(
        &settings.post_process_prompts,
        &profile.values.post_process_prompt_order,
    );
    for id in crate::prompt_library::named_in(&profile.values) {
        let mut library = settings.post_process_prompts.iter();
        if let Some(prompt) = library.find(|prompt| prompt.id == id) {
            if !prompts.contains(prompt) {
                prompts.push(prompt.clone());
            }
        }
    }
    Ok(profile_export::to_yaml(&ProfileExportFile::new(
        without_secrets(&ExportedProfile {
            own_workflow: Some(brings_own_workflow(settings, id)),
            held_own: Some(held_own),
            speech_model_chosen: Some(crate::server_model_choice::is_chosen(settings, id)),
            profile,
            prompts,
        })?,
        api_key,
    ))?)
}

/// Whether layer `id` has a workflow of its own: a profile where it doesn't
/// follow the defaults', the defaults where a person changed theirs.
fn brings_own_workflow(settings: &AppSettings, id: &str) -> bool {
    use crate::workflow::stored::{holds_own, lossless, of_layer};
    holds_own(settings, id)
        && (id != profiles::DEFAULT_PROFILE_ID
            || of_layer(settings, id).is_some_and(|stored| !lossless(stored)))
}

/// `profile` as JSON without the values in [`NOT_EXPORTED`].
fn without_secrets(profile: &ExportedProfile) -> Result<serde_json::Value, TransferError> {
    let mut value = serde_json::to_value(profile)
        .map_err(|e| TransferError::with_detail(TransferErrorCode::Internal, e.to_string()))?;
    if let Some(values) = value.get_mut("values").and_then(|v| v.as_object_mut()) {
        for name in NOT_EXPORTED {
            values.remove(*name);
        }
    }
    Ok(value)
}

/// The YAML of profile `id`, its key encrypted with `password`.
pub fn build_export(
    settings: &AppSettings,
    id: &str,
    default_name: &str,
    password: Option<&str>,
) -> Result<String, TransferError> {
    build_export_with(
        settings,
        id,
        default_name,
        password,
        profile_export::encrypt_secret,
    )
}

/// What the import dialog shows before anything is imported: the profile's
/// name, whether a key travels with it, and what importing the file into
/// `settings` would bring along.
pub fn preview(text: &str, settings: &AppSettings) -> Result<ImportPreview, TransferError> {
    let file: ProfileExportFile<Profile> = profile_export::from_yaml(text)?;
    if let Some(api_key) = &file.api_key {
        // An unknown algorithm is reported before anyone types a password.
        api_key.secret.check_supported()?;
    }
    // The profile as an import without the key, and without consent, would
    // make it, in settings nobody stores.
    let (imported, _) = read_import(text, None)?;
    let (apps, dropped_apps) = split_apps(settings, imported.profile.apps.clone());
    let from_file = imported.profile.values.clone();
    let mut stored = from_file.workflow.iter();
    let changed = stored.any(|stored| !crate::workflow::stored::lossless(stored));
    let named = imported.prompts.iter().map(|prompt| &prompt.name);
    let prompts = named
        .map(|name| profile_import_trust::for_display(name))
        .collect();
    let model = Some(&from_file.selected_model)
        .filter(|model| !model.is_empty() && **model != settings_model(settings));
    let speech_model =
        model.map(|model| profile_import_trust::for_display(crate::model_choice::model_of(model)));
    let platform = crate::settings::system_platform();
    let mut trial = settings.clone();
    let brought = bring_in(
        &mut trial,
        text,
        imported,
        None,
        &ImportConsent::default(),
        0,
        platform,
    )
    .map_err(|code| TransferError::with_detail(TransferErrorCode::WorkflowKey, code))?;
    let values = &brought
        .result
        .profile
        .as_ref()
        .map(|profile| &profile.values);
    let post_process = values
        .filter(|values| values.post_process_mode.allows())
        .map(|values| PreviewPostProcess {
            provider_id: values.post_process_provider_id.clone(),
            model: values
                .post_process_models
                .get(&values.post_process_provider_id)
                .map(|model| profile_import_trust::for_display(model))
                .unwrap_or_default(),
        });
    Ok(ImportPreview {
        name: profile_import_trust::for_display(&file.profile.name),
        has_api_key: file.api_key.is_some(),
        provider_id: file.api_key.map(|key| key.provider_id),
        apps,
        dropped_apps,
        post_process,
        needs_consent: brought.needs_consent,
        hidden_steps: brought.hidden_steps,
        own_workflow: brought.workflow == Taken::Own && changed,
        prompts,
        speech_model,
        keys: keys_of(&from_file, &brought.workflow, settings, platform),
        workflow_not_taken: match brought.workflow {
            Taken::Not(why) => Some(why),
            _ => None,
        },
    })
}

/// The key combinations a file's `values` use, each once: those of its
/// workflow where that is `taken` as its own, else those of its lists, and
/// its cancel shortcut's.
fn keys_of(
    values: &ProfileValues,
    taken: &Taken,
    settings: &AppSettings,
    platform: KeyPlatform,
) -> Vec<FileKey> {
    let used = layers_keys(settings);
    let all = keys_in(values, *taken != Taken::AsHere);
    let library = crate::workflow::stored::library_stored_for(settings, platform);
    let mut keys: Vec<FileKey> = Vec::new();
    for combination in all {
        let combination = combination.trim();
        let shown = profile_import_trust::for_display(combination);
        let known = |other: &FileKey| other.keys == shown;
        if combination.is_empty() || keys.iter().any(known) {
            continue;
        }
        let same = |keys: &String| crate::key_sides::same_press(keys, combination);
        let users = used.iter().filter(|(_, keys)| keys.iter().any(same));
        keys.push(FileKey {
            taken_by: crate::app_keys::app_binding_on(combination, settings),
            used_by: users.map(|(name, _)| name.clone()).collect(),
            works_here: crate::workflow::registration::library_takes(combination, library),
            keys: shown,
        });
    }
    keys
}

/// The speech model of the defaults of `settings`.
fn settings_model(settings: &AppSettings) -> String {
    profiles::default_values(settings).selected_model
}

/// The shown name of the defaults and of every profile of `settings`, each
/// with the key combinations it uses.
fn layers_keys(settings: &AppSettings) -> Vec<(String, Vec<String>)> {
    let default_name = profiles::default_profile_name(settings);
    let defaults = keys_in(&profiles::default_values(settings), true);
    let others = settings.profiles.iter().filter_map(|profile| {
        let values = profiles::values_of(settings, &profile.id)?;
        let name = profiles::display_name(profile, &default_name);
        Some((name, keys_in(&values, true)))
    });
    let mut layers = vec![(default_name.clone(), defaults)];
    layers.extend(others.filter(|(name, _)| *name != default_name));
    layers
}

/// The key combinations of `values`: those of the workflow a person
/// changed, where `changed` says it counts, else those of the lists, and
/// the cancel shortcut's.
fn keys_in(values: &ProfileValues, changed: bool) -> Vec<String> {
    let workflow = values
        .workflow
        .as_ref()
        .filter(|stored| changed && !crate::workflow::stored::lossless(stored))
        .and_then(|stored| crate::workflow::Workflow::from_json(stored).ok());
    let mut all: Vec<String> = match workflow {
        Some(workflow) => workflow
            .exits
            .into_iter()
            .filter(|exit| exit.on != crate::workflow::On::Command)
            .filter_map(|exit| exit.keys)
            .filter(|keys| keys != OTHER_KEY)
            .collect(),
        None => {
            let starts = values.start_keys.iter().map(|key| key.shortcut.clone());
            let others = [
                &values.hold_keys,
                &values.end_keys,
                &values.instruction_keys,
            ];
            starts
                .chain(others.into_iter().flatten().map(|key| key.shortcut.clone()))
                .collect()
        }
    };
    let cancel = values.bindings.get("cancel");
    all.extend(cancel.map(|cancel| cancel.current_binding.clone()));
    all
}

/// `apps` (an imported profile's) as the ones it keeps and the ones another
/// profile of `settings` already has: an application belongs to at most one
/// profile.
fn split_apps(settings: &AppSettings, apps: Vec<String>) -> (Vec<String>, Vec<String>) {
    apps.into_iter().partition(|app| {
        !settings
            .profiles
            .iter()
            .any(|existing| existing.apps.contains(app))
    })
}

/// Reads an export file. With a password its key is decrypted; without one
/// the key is left out.
pub fn read_import(
    text: &str,
    password: Option<&str>,
) -> Result<(ExportedProfile, Option<ProviderKey>), TransferError> {
    let file: ProfileExportFile<ExportedProfile> = profile_export::from_yaml(text)?;
    let key = match (file.api_key, password) {
        (Some(api_key), Some(password)) => Some(ProviderKey {
            key: profile_export::decrypt_secret(password, &api_key.secret)?,
            provider_id: api_key.provider_id,
        }),
        _ => None,
    };
    let mut profile = file.profile;
    // DanyWhere: a file from before the end shortcuts (or before the
    // "Append" field), without shortcuts, or with another system's key
    // names in it.
    crate::end_keys::prepare_import(text, &mut profile.values);
    // DanyWhere: key combinations from a file recorded with a side.
    crate::key_sides::prepare_import(&mut profile.values);
    // DanyWhere: a file from before the whole app's shortcuts holds its
    // keys for them, which stay out (`app_keys`).
    let name = profile.profile.name.clone();
    crate::app_keys::leave_out_of_import(&mut profile.profile.values, &name);
    // DanyWhere: a file from before the prompt library.
    let ExportedProfile {
        profile: inner,
        prompts,
        ..
    } = &mut profile;
    crate::prompt_library::prepare_import(
        text,
        prompts,
        &mut inner.values.post_process_prompt_order,
    );
    Ok((profile, key))
}

/// DanyWhere: the values an imported profile's file lacks get the defaults
/// here, so the import couples them (contract V5, as for a stored profile,
/// with the coupling of open question 1): the API keys, which never travel
/// in the file, and whatever a file from an older version lacks.
pub fn prepare_import_values(file_text: &str, values: &mut ProfileValues, settings: &AppSettings) {
    let Ok(file) = serde_saphyr::from_str::<serde_json::Value>(file_text) else {
        return;
    };
    let empty = serde_json::Map::new();
    let stored = file
        .get("profile")
        .and_then(|profile| profile.get("values"))
        .and_then(|values| values.as_object())
        .unwrap_or(&empty);
    // The prompt order is the file's own (`prompt_library::prepare_import`
    // made it for a file from before the library): its ids are the file's
    // prompts', never the ones here. Everything else the file lacks comes
    // from the defaults here, so the import couples it.
    let order = std::mem::take(&mut values.post_process_prompt_order);
    profiles::fill_missing_values(values, stored, &profiles::default_values(settings));
    values.post_process_prompt_order = order;
    // DanyWhere: a file from before the mode of post-processing takes its
    // switch's (variant b, 2026-11-26).
    crate::post_process_mode::prepare_import(stored, values);
}

/// `wanted`, or `wanted (2)`, `wanted (3)`, … whichever is not in `taken`.
pub fn unique_name(wanted: &str, taken: &[String]) -> String {
    let wanted = wanted.trim();
    let is_taken = |name: &str| taken.iter().any(|t| t.trim() == name);
    if !is_taken(wanted) {
        return wanted.to_string();
    }
    (2..)
        .map(|n| format!("{wanted} ({n})"))
        .find(|name| !is_taken(name))
        .expect("an unused number")
}

/// A profile id no profile in `settings` has, like the ones `duplicate`
/// makes.
fn new_profile_id(settings: &AppSettings, now_millis: i64) -> String {
    let base = format!("profile_{now_millis}");
    let mut id = base.clone();
    let mut suffix = 1;
    while settings.profiles.iter().any(|profile| profile.id == id) {
        suffix += 1;
        id = format!("{base}_{suffix}");
    }
    id
}

/// Adds the imported `profile` to `settings` under a new id and a free name
/// (not the defaults' either), without switching to it, with the file's
/// `key` for its provider. DanyWhere: the keys are profile values, so the
/// key goes into the new profile and replaces no other profile's; the
/// choice for a conflict no longer matters. Its prompts go into the library
/// (`prompt_library::import_prompts`). Then its values equal to the
/// defaults here are coupled to them, the others its own (open question 1,
/// recommendation b); [`bring_in`] adds what the file says was the
/// profile's own ([`HeldOwn::hold`]).
pub fn apply_import(
    settings: &mut AppSettings,
    profile: impl Into<ExportedProfile>,
    key: Option<ProviderKey>,
    _choice: KeyConflictChoice,
    default_name: &str,
    now_millis: i64,
) -> ImportResult {
    let ExportedProfile {
        mut profile,
        prompts,
        ..
    } = profile.into();
    // The same as the key the profile has from here, or added.
    let imported_key = match &key {
        None => ImportedKey::None,
        Some(key) => {
            let here = profile
                .values
                .post_process_api_keys
                .get(&key.provider_id)
                .filter(|here| !here.trim().is_empty());
            if here == Some(&key.key) {
                ImportedKey::Same
            } else {
                ImportedKey::Added
            }
        }
    };

    let taken: Vec<String> = settings
        .profiles
        .iter()
        .map(|existing| profiles::display_name(existing, default_name))
        .chain(std::iter::once(default_name.to_string()))
        .collect();
    let wanted = if profile.name.trim().is_empty() {
        default_name.to_string()
    } else {
        profile.name.clone()
    };
    profile.name = unique_name(&wanted, &taken);
    profile.id = new_profile_id(settings, now_millis);

    // An application belongs to at most one profile.
    let (kept, dropped) = split_apps(settings, std::mem::take(&mut profile.apps));
    profile.apps = kept;

    if let Some(key) = key {
        profile
            .values
            .post_process_api_keys
            .insert(key.provider_id, key.key);
    }
    // DanyWhere: the whole app's shortcuts here keep their keys; the
    // profile's shortcuts one press would fire together with one of them
    // are left out (`app_keys`).
    let left_out_keys = crate::app_keys::left_out_for_import(&mut profile.values, settings);
    // DanyWhere: its prompts, reused or added, never overwritten.
    let named = crate::prompt_library::named_in(&profile.values);
    let (order, ids) = crate::prompt_library::import_prompts(
        settings,
        &prompts,
        &profile.values.post_process_prompt_order,
        &named,
        &profile.name,
    );
    crate::prompt_library::rename_in(&mut profile.values, &ids);
    // Covering the library as every stored order does, so that an order
    // like the defaults' couples.
    profile.values.post_process_prompt_order =
        crate::prompt_library::normalized(&order, &settings.post_process_prompts);
    crate::profile_layers::couple_equal(&mut profile, &profiles::default_values(settings));
    settings.profiles.push(profile.clone());
    ImportResult {
        profile: Some(profile),
        key: imported_key,
        conflict_provider_id: None,
        dropped_apps: dropped,
        left_out_keys,
    }
}

/// `path` with `.yaml` appended when it has no extension.
pub fn with_yaml_extension(path: &str) -> String {
    if std::path::Path::new(path).extension().is_some() {
        path.to_string()
    } else {
        format!("{path}.yaml")
    }
}

/// A file's error as the frontend gets it (reading a profile's file is
/// `danywhere_storage::profile_file::read_file`).
pub fn io_error(error: std::io::Error) -> TransferError {
    TransferError::with_detail(TransferErrorCode::Io, error.to_string())
}

/// A task that did not finish, as the frontend gets it.
pub fn join_error(error: impl std::fmt::Display) -> TransferError {
    TransferError::with_detail(TransferErrorCode::Internal, error.to_string())
}

/// The file text of profile `id` of `settings`, the defaults under their
/// shown name ([`build_export`]).
pub fn export_text(
    settings: &AppSettings,
    id: &str,
    password: Option<&str>,
) -> Result<String, TransferError> {
    let default_name = profiles::default_profile_name(settings);
    build_export(settings, id, &default_name, password)
}

/// Takes the workflow a person changed out of a file's `values`, which the
/// profile doesn't get.
fn without_workflow(values: &mut ProfileValues) {
    let changed = |stored: &mut serde_json::Value| !crate::workflow::stored::lossless(stored);
    if let Some(stored) = values.workflow.take_if(changed) {
        let switch = values.word_list_llm_check;
        values.word_list_llm_check =
            crate::workflow::stored::from_file::switch_without(&stored, switch);
    }
}

/// What [`bring_in`] made of a file.
struct BroughtIn {
    result: ImportResult,
    needs_consent: ImportConsent,
    hidden_steps: u32,
    workflow: Taken,
}

/// Adds the profile read from `text` to `settings` (rules: [`apply_import`]),
/// on the system `platform`: with what the file lacks from here, only what
/// `consent` allows, and with its own workflow. The code of the refusal
/// where one of its shortcuts lies on a key of the workflow it would follow.
fn bring_in(
    settings: &mut AppSettings,
    text: &str,
    mut profile: ExportedProfile,
    key: Option<ProviderKey>,
    consent: &ImportConsent,
    now_millis: i64,
    platform: KeyPlatform,
) -> Result<BroughtIn, String> {
    let before = settings.clone();
    // Its workflow is the file's or none, never the defaults' here.
    let workflow = profile.values.workflow.take();
    prepare_import_values(text, &mut profile.values, settings);
    profile.values.workflow = workflow;
    let here = profiles::default_values(settings);
    let own = profile.own_workflow;
    // A file from before what is its own was noted couples as it did.
    let mut came_from = std::mem::take(&mut profile.came_from);
    if profile.held_own.is_none() || profile.id == profiles::DEFAULT_PROFILE_ID {
        came_from.clear();
    } else {
        came_from.insert(0, profile.id.clone());
        came_from.truncate(CAME_FROM_KEPT);
    }
    let mut held = profile.held_own.take().unwrap_or_default();
    // A key left out is none of the profile's.
    held.keep_key_of(key.as_ref().map(|key| key.provider_id.as_str()));
    let model_chosen = profile.speech_model_chosen == Some(true);
    let in_file = profile.values.clone();
    if own == Some(false) {
        // It follows the defaults here. Where they run the very workflow it
        // followed there, an end without the names' check is theirs, and the
        // switch stays as it is.
        let stored = profile.values.workflow.as_ref();
        if stored.is_some_and(|stored| from_file::is_the_defaults(settings, stored)) {
            profile.values.workflow = None;
        } else {
            without_workflow(&mut profile.values);
        }
    }
    let mut from_file = profile.values.clone();
    let mut taken = held.clone();
    profile_import_trust::settle(&mut profile.values, &here, &mut taken, consent);
    let default_name = profiles::default_profile_name(settings);
    let choice = KeyConflictChoice::Keep;
    let mut result = apply_import(settings, profile, key, choice, &default_name, now_millis);
    let id = result.profile.as_ref().map(|profile| profile.id.clone());
    let id = id.ok_or("no profile imported")?;
    if let Some(imported) = settings.profiles.iter_mut().find(|p| p.id == id) {
        imported.came_from = came_from;
        taken.hold(imported, &in_file, &here);
        crate::profile_import_steps::keep_out(imported, &in_file);
    }
    crate::server_model_choice::imported(settings, &id, model_chosen);
    let workflow = crate::workflow::stored::from_file::take(settings, &id, own, platform);
    if matches!(workflow, Taken::Not(_)) {
        // What only its steps would do isn't asked for.
        without_workflow(&mut from_file);
    }
    let needs_consent = profile_import_trust::needs_consent(&from_file, &here, &held);
    let path = needs_consent.external_script_path.as_deref();
    let (_, hidden_steps) = crate::profile_import_steps::needed(&from_file, &here, &held, path);
    result.profile = settings.profiles.iter().find(|p| p.id == id).cloned();
    // Its own shortcuts beside the changed workflow it comes to run, as
    // every change of the layers checks them (`profile_layers::commit`).
    crate::workflow::stored::bindings_beside_workflows(&before, settings)?;
    Ok(BroughtIn {
        result,
        needs_consent,
        hidden_steps,
        workflow,
    })
}

/// Imports the profile in `text` (a profile file's content) as a new
/// profile of the stored settings, without switching to it, and tells the
/// window, the tray and the prompts' warning (its prompts, now in the
/// library, may still contain `${output}`). With a password the file's key
/// is decrypted and stored as `key_conflict` says; without one the key is
/// left out. Programs and addresses come from the file only as `consent`
/// allows ([`profile_import_trust`]). Nothing is written when no profile
/// came in. As if no speech model ran here; the app asks [`import_beside`].
pub fn import_stored<A: SettingsAccess + NoticeStoreHost>(
    app: &A,
    text: &str,
    password: Option<&str>,
    key_conflict: KeyConflictChoice,
    consent: &ImportConsent,
    now_millis: i64,
) -> Result<ImportResult, TransferError> {
    let nothing_here = |_: &str| false;
    import_beside(
        app,
        text,
        password,
        key_conflict,
        consent,
        now_millis,
        &nothing_here,
    )
}

/// [`import_stored`] on a computer whose speech models it asks `runs_here`
/// (a model's files are here and it runs them): a file from before a choice
/// of a speech model named its place gets it by that
/// (`server_model_choice::place_from_older_file`).
pub fn import_beside<A: SettingsAccess + NoticeStoreHost>(
    app: &A,
    text: &str,
    password: Option<&str>,
    _key_conflict: KeyConflictChoice,
    consent: &ImportConsent,
    now_millis: i64,
    runs_here: &dyn Fn(&str) -> bool,
) -> Result<ImportResult, TransferError> {
    // The slow part first, so the settings are read and written in one go.
    let (mut profile, key) = read_import(text, password)?;
    if profile.speech_model_chosen.is_none() {
        let model = &profile.values.selected_model;
        if let Some(placed) = crate::server_model_choice::place_from_older_file(model, runs_here) {
            profile.values.selected_model = placed;
            profile.speech_model_chosen = Some(true);
        }
    }
    let mut result = None;
    let mut workflow_refused = None;
    // Nothing is written when no profile came in.
    let _ = settings_access::update(app, |settings| {
        let platform = crate::settings::system_platform();
        let brought = bring_in(settings, text, profile, key, consent, now_millis, platform)
            .inspect_err(|code| workflow_refused = Some(code.clone()))?;
        result = Some(brought.result);
        Ok(())
    });
    if let Some(code) = workflow_refused {
        return Err(TransferError::with_detail(
            TransferErrorCode::WorkflowKey,
            code,
        ));
    }
    let result = result.ok_or_else(|| {
        TransferError::with_detail(TransferErrorCode::Internal, "settings change refused")
    })?;
    if result.profile.is_some() {
        app.rebuild_tray_menu();
        // Its prompts, now in the library, may still contain ${output}.
        crate::prompt_frame::prompts_changed(app);
    }
    Ok(result)
}

#[cfg(test)]
mod later;
#[cfg(test)]
mod round_trip;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile_export::{encrypt_secret_with_params, KdfParams};
    use crate::profiles::{ensure_profiles, ProfileValues};
    use crate::settings::LLMPrompt;

    const DEFAULT_NAME: &str = "Standard";
    const ANTHROPIC_KEY: &str = "sk-ant-test-0123456789abcdef";
    const OPENAI_KEY: &str = "sk-openai-test-fedcba9876543210";

    fn fast_encrypt(password: &str, plaintext: &str) -> Result<EncryptedSecret, ExportError> {
        encrypt_secret_with_params(password, plaintext, KdfParams::FOR_TESTS)
    }

    fn export(
        settings: &AppSettings,
        id: &str,
        password: Option<&str>,
    ) -> Result<String, TransferError> {
        build_export_with(settings, id, DEFAULT_NAME, password, fast_encrypt)
    }

    /// The defaults (in use, Anthropic with a key, post-processing on) and
    /// "Work" (OpenAI, post-processing off, its own values), with keys
    /// stored for both providers.
    fn settings() -> AppSettings {
        let mut s = AppSettings {
            selected_model: "parakeet".to_string(),
            selected_language: "de".to_string(),
            post_process_mode: crate::settings::PostProcessMode::WithInstructionKey,
            post_process_provider_id: "anthropic".to_string(),
            post_process_prompts: vec![LLMPrompt {
                id: "p1".to_string(),
                name: "Diktat (DE/EN)".to_string(),
                prompt: "Clean it up.".to_string(),
            }],
            post_process_prompt_order: vec![crate::prompt_library::PromptOrderEntry::new(
                "p1", true,
            )],
            ..Default::default()
        };
        s.post_process_api_keys
            .insert("anthropic".to_string(), ANTHROPIC_KEY.to_string());
        s.post_process_api_keys
            .insert("openai".to_string(), OPENAI_KEY.to_string());
        ensure_profiles(&mut s);
        let mut profile = crate::profiles::profile_for_test(&s, "work", "Work", |work| {
            work.post_process_mode = crate::settings::PostProcessMode::Never;
            work.post_process_provider_id = "openai".to_string();
        });
        profile.apps = vec!["com.apple.mail".to_string()];
        s.profiles.push(profile);
        s
    }

    /// The defaults as they are exported.
    fn default_profile(s: &AppSettings) -> Profile {
        profile_for_export(s, crate::profiles::DEFAULT_PROFILE_ID, DEFAULT_NAME).expect("defaults")
    }

    #[test]
    fn the_key_of_the_profiles_provider_travels_while_post_processing_is_on() {
        let s = settings();
        assert_eq!(
            key_to_export(&default_profile(&s)),
            Some(ProviderKey {
                provider_id: "anthropic".to_string(),
                key: ANTHROPIC_KEY.to_string(),
            })
        );
        // Post-processing off: no key, although one is stored for OpenAI.
        assert_eq!(key_to_export(&s.profiles[0]), None);
    }

    #[test]
    fn no_key_travels_from_a_profile_that_never_post_processes() {
        let s = settings();
        let mut defaults = default_profile(&s);
        defaults.values.post_process_mode = crate::settings::PostProcessMode::Never;
        assert_eq!(key_to_export(&defaults), None);
        defaults.values.post_process_mode = crate::settings::PostProcessMode::Always;
        assert!(key_to_export(&defaults).is_some());
        defaults.values.post_process_mode = crate::settings::PostProcessMode::WithInstructionKey;
        assert!(
            key_to_export(&defaults).is_some(),
            "with an instruction key"
        );
    }

    #[test]
    fn no_key_travels_when_none_is_stored_for_the_provider() {
        let mut s = settings();
        s.post_process_api_keys
            .insert("anthropic".to_string(), "  ".to_string());
        assert_eq!(key_to_export(&default_profile(&s)), None);
        s.post_process_api_keys.remove("anthropic");
        assert_eq!(key_to_export(&default_profile(&s)), None);
    }

    #[test]
    fn only_a_profile_with_a_key_asks_for_a_password() {
        let s = settings();
        assert_eq!(needs_password(&s, "default"), Ok(true));
        assert_eq!(needs_password(&s, "work"), Ok(false));
        assert_eq!(
            needs_password(&s, "nope").map_err(|e| e.code),
            Err(TransferErrorCode::ProfileNotFound)
        );
    }

    #[test]
    fn a_profile_without_a_key_exports_without_a_password() {
        let s = settings();
        let yaml = export(&s, "work", None).expect("export");
        assert!(yaml.contains("Work"), "{yaml}");
        assert!(!yaml.contains("api_key"), "{yaml}");
        assert!(!yaml.contains(OPENAI_KEY));
    }

    #[test]
    fn a_profile_with_a_key_needs_the_password() {
        let s = settings();
        assert_eq!(
            export(&s, "default", None).map_err(|e| e.code),
            Err(TransferErrorCode::PasswordRequired)
        );
        assert_eq!(
            export(&s, "default", Some("")).map_err(|e| e.code),
            Err(TransferErrorCode::EmptyPassword)
        );
    }

    #[test]
    fn the_export_holds_the_encrypted_key_and_no_key_in_plain_text() {
        let s = settings();
        let yaml = export(&s, "default", Some("geheim")).expect("export");
        assert!(yaml.contains("api_key"), "{yaml}");
        assert!(yaml.contains("anthropic"), "{yaml}");
        assert!(yaml.contains("Diktat (DE/EN)"), "{yaml}");
        assert!(!yaml.contains(ANTHROPIC_KEY), "plain key in {yaml}");
        // No other provider's key, in any form.
        assert!(!yaml.contains(OPENAI_KEY), "other key in {yaml}");
        assert!(!yaml.contains("post_process_api_keys"), "{yaml}");
        assert!(!yaml.contains("sk-"), "{yaml}");
    }

    #[test]
    fn the_default_profile_is_exported_under_its_shown_name() {
        let s = settings();
        let profile = profile_for_export(&s, "default", DEFAULT_NAME).expect("profile");
        assert_eq!(profile.name, DEFAULT_NAME);
        let work = profile_for_export(&s, "work", DEFAULT_NAME).expect("profile");
        assert_eq!(work.name, "Work");
    }

    #[test]
    fn the_active_profile_is_exported_with_the_latest_flat_values() {
        let mut s = settings();
        // A change not yet copied into the profile.
        s.selected_language = "fr".to_string();
        let profile = profile_for_export(&s, "default", DEFAULT_NAME).expect("profile");
        assert_eq!(profile.values.selected_language, "fr");
        assert_eq!(
            profile_for_export(&s, "nope", DEFAULT_NAME).map_err(|e| e.code),
            Err(TransferErrorCode::ProfileNotFound)
        );
    }

    #[test]
    fn an_exported_profile_reads_back_with_its_key() {
        let s = settings();
        let yaml = export(&s, "default", Some("geheim")).expect("export");
        let (profile, key) = read_import(&yaml, Some("geheim")).expect("import");
        let original = profile_for_export(&s, "default", DEFAULT_NAME).unwrap();
        assert_eq!(profile.name, DEFAULT_NAME);
        // Everything but the keys, which an import takes from this computer.
        let mut values = profile.values.clone();
        prepare_import_values(&yaml, &mut values, &s);
        assert_eq!(values, original.values);
        assert_eq!(
            key,
            Some(ProviderKey {
                provider_id: "anthropic".to_string(),
                key: ANTHROPIC_KEY.to_string(),
            })
        );
    }

    #[test]
    fn the_effort_travels_with_the_exported_profile() {
        let mut s = settings();
        s.post_process_efforts
            .insert("anthropic".to_string(), "xhigh".to_string());
        let yaml = export(&s, "default", Some("geheim")).expect("export");
        let (profile, _) = read_import(&yaml, None).expect("import");
        assert_eq!(
            profile.values.post_process_efforts.get("anthropic"),
            Some(&"xhigh".to_string())
        );
    }

    #[test]
    fn a_file_from_before_the_effort_imports_with_the_models_default() {
        let s = settings();
        let yaml = export(&s, "work", None).expect("export");
        let line = yaml
            .lines()
            .find(|line| line.trim_start().starts_with("post_process_efforts:"))
            .expect("the export names the efforts")
            .to_string();
        assert!(line.ends_with("{}"), "{line}");
        let older = yaml.replace(&format!("{line}\n"), "");
        assert!(!older.contains("post_process_efforts"), "{older}");
        let (profile, _) = read_import(&older, None).expect("import");
        assert!(profile.values.post_process_efforts.is_empty());
        assert_eq!(profile.name, "Work");
    }

    #[test]
    fn the_end_shortcuts_and_shortcuts_travel_with_the_exported_profile() {
        let mut s = settings();
        s.end_keys[0].append_text = r"\s{Enter}".to_string();
        s.end_keys.push(crate::end_keys::EndKey {
            id: "send".to_string(),
            name: "Senden".to_string(),
            shortcut: "ctrl+enter".to_string(),
            append_text: "{Enter}".to_string(),
            send_context: true,
            post_processes: false,
            prompt_id: String::new(),
            send_collected_context: true,
        });
        s.bindings.get_mut("cancel").unwrap().current_binding = "f13".to_string();
        s.bindings
            .get_mut("copy_last_transcript")
            .unwrap()
            .current_binding = "f15".to_string();
        s.start_keys[0].shortcut = "f14".to_string();
        let yaml = export(&s, "default", Some("geheim")).expect("export");
        let (profile, _) = read_import(&yaml, None).expect("import");
        assert_eq!(profile.values.end_keys, s.end_keys);
        assert_eq!(profile.values.bindings["cancel"].current_binding, "f13");
        // The whole app's shortcuts stay here (`app_keys`).
        assert!(!profile.values.bindings.contains_key("copy_last_transcript"));
        assert!(!yaml.contains("f15"));
        assert_eq!(profile.values.start_keys, s.start_keys);
        assert_eq!(profile.values.hold_keys, s.hold_keys);
    }

    /// A profile written on any system, with any system's name of the
    /// ⌘ / Windows / Super key, imports with this system's names and means
    /// the same key presses here.
    #[test]
    fn an_import_writes_another_systems_key_names_as_this_system_does() {
        use crate::append_text::{localize, parse, Append, AppendKey, KeyPlatform};
        for written in [
            r"\s{Cmd+Enter}",
            r"\s{Command+Enter}",
            r"\s{Win+Enter}",
            r"\s{Super+Enter}",
            r"\s{Meta+Return}",
        ] {
            let mut s = settings();
            // The first end: Linux has one factory end (2026-11-28).
            s.end_keys[0].append_text = written.to_string();
            let yaml = export(&s, "default", Some("geheim")).expect("export");
            let (profile, _) = read_import(&yaml, None).expect("import");
            let imported = &profile.values.end_keys[0].append_text;
            assert_eq!(&localize(imported, KeyPlatform::current()), imported);
            assert_eq!(
                Append::from_parts(&parse(imported)),
                Append {
                    text: " ".to_string(),
                    keys: vec![AppendKey::CmdEnter],
                },
                "{written}"
            );
        }
    }

    /// `yaml` as a file from before the end shortcuts: the profile's values
    /// without them, its start and hold shortcuts and its shortcuts, with
    /// `fields` instead.
    fn older_file(yaml: &str, fields: serde_json::Value) -> String {
        let mut file: serde_json::Value = serde_saphyr::from_str(yaml).expect("reads");
        let values = file["profile"]["values"]
            .as_object_mut()
            .expect("the values");
        for gone in ["end_keys", "bindings", "start_keys", "hold_keys"] {
            values.remove(gone);
        }
        for (key, value) in fields.as_object().expect("fields") {
            values.insert(key.clone(), value.clone());
        }
        serde_saphyr::to_string(&file).expect("writes")
    }

    #[test]
    fn a_file_from_before_the_end_shortcuts_gets_them_from_its_append_field_and_context() {
        let s = settings();
        let yaml = export(&s, "work", None).expect("export");
        let older = older_file(
            &yaml,
            serde_json::json!({ "append_text": r"\n\n", "send_context": true }),
        );
        let (profile, _) = read_import(&older, None).expect("import");
        let mut expected = crate::end_keys::builtin(r"\n\n", true);
        // Linux keeps the first of the two, which did the same, as its
        // instruction shortcut takes the second one's combination (2026-11-28).
        if crate::append_text::KeyPlatform::current() == crate::append_text::KeyPlatform::Linux {
            expected.truncate(1);
        }
        assert_eq!(profile.values.end_keys, expected);
        // The shortcuts come from the installation it is imported into.
        assert!(profile.values.bindings.is_empty());
    }

    #[test]
    fn a_file_from_before_the_append_field_gets_it_from_its_trailing_space() {
        let s = settings();
        let yaml = export(&s, "work", None).expect("export");
        for (trailing_space, expected) in [(true, r"\s"), (false, "")] {
            let older = older_file(
                &yaml,
                serde_json::json!({ "append_trailing_space": trailing_space }),
            );
            let (profile, _) = read_import(&older, None).expect("import");
            assert_eq!(profile.values.end_keys[0].append_text, expected, "{older}");
            assert!(!profile.values.end_keys[0].send_context);
        }
    }

    #[test]
    fn a_wrong_password_is_reported_and_no_password_leaves_the_key_out() {
        let s = settings();
        let yaml = export(&s, "default", Some("geheim")).expect("export");
        assert_eq!(
            read_import(&yaml, Some("falsch")).map_err(|e| e.code),
            Err(TransferErrorCode::WrongPassword)
        );
        let (profile, key) = read_import(&yaml, None).expect("import without key");
        assert_eq!(profile.name, DEFAULT_NAME);
        assert_eq!(key, None);
    }

    #[test]
    fn the_preview_tells_whether_the_file_carries_a_key() {
        let s = settings();
        let with_key = export(&s, "default", Some("geheim")).unwrap();
        let shown = preview(&with_key, &s).expect("a preview");
        assert_eq!(shown.name, DEFAULT_NAME);
        assert!(shown.has_api_key);
        assert_eq!(shown.provider_id, Some("anthropic".to_string()));
        let without = export(&s, "work", None).unwrap();
        let shown = preview(&without, &s).expect("a preview");
        assert_eq!(shown.name, "Work");
        assert!(!shown.has_api_key);
        assert_eq!(shown.provider_id, None);
    }

    #[test]
    fn other_files_are_refused_with_a_code() {
        assert_eq!(
            preview(
                "format: something-else\nversion: 1\nprofile: {}\n",
                &settings()
            )
            .map_err(|e| e.code),
            Err(TransferErrorCode::UnsupportedFormat)
        );
        assert_eq!(
            preview("this is: [not: valid", &settings()).map_err(|e| e.code),
            Err(TransferErrorCode::Malformed)
        );
        let s = settings();
        let newer = export(&s, "work", None)
            .unwrap()
            .replace("version: 1", "version: 99");
        assert_eq!(
            read_import(&newer, None).map_err(|e| e.code),
            Err(TransferErrorCode::UnsupportedFormat)
        );
    }

    // DanyWhere: an import goes through the ports (strand W4b): the new
    // profile lands in the stored settings, and the window and the tray
    // hear of it.
    #[test]
    fn an_import_lands_in_the_stored_settings_and_tells_the_window_and_the_tray() {
        use crate::surface::testing::SurfaceCall;
        let s = settings();
        let yaml = export(&s, "work", None).expect("export");
        let app = crate::fake_app::FakeApp::with(&s);
        let before = app.settings().profiles.len();
        let result = import_stored(
            &app,
            &yaml,
            None,
            KeyConflictChoice::Keep,
            &ImportConsent::default(),
            1_795_300_000_001,
        )
        .expect("imported");
        let profile = result.profile.expect("a profile");
        let stored = app.settings();
        assert_eq!(stored.profiles.len(), before + 1);
        assert!(stored.profiles.iter().any(|p| p.id == profile.id));
        assert_eq!(app.file.told(), 1);
        assert!(app.surface.take().contains(&SurfaceCall::RebuildTrayMenu));
    }

    #[test]
    fn a_file_without_a_profile_writes_nothing() {
        let s = settings();
        let app = crate::fake_app::FakeApp::with(&s);
        // The first read completes the stored settings and writes them back.
        app.settings();
        let writes = app.file.writes();
        assert!(import_stored(
            &app,
            "not: a profile",
            None,
            KeyConflictChoice::Keep,
            &ImportConsent::default(),
            1
        )
        .is_err());
        assert_eq!(app.file.writes(), writes);
        assert!(app.sink.take().is_empty());
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let taken = vec!["Work".to_string(), "Work (2)".to_string()];
        assert_eq!(unique_name("Work", &taken), "Work (3)");
        assert_eq!(unique_name("Mail", &taken), "Mail");
        assert_eq!(unique_name("  Mail ", &taken), "Mail");
    }

    fn imported(name: &str) -> Profile {
        let s = settings();
        let mut p = profile_for_export(&s, "work", DEFAULT_NAME).unwrap();
        p.id = "work".to_string();
        p.name = name.to_string();
        p.apps = Vec::new();
        p
    }

    #[test]
    fn an_import_adds_a_new_profile_without_switching_to_it() {
        let mut s = settings();
        let result = apply_import(
            &mut s,
            imported("Work"),
            None,
            KeyConflictChoice::Ask,
            DEFAULT_NAME,
            1000,
        );
        let profile = result.profile.expect("imported");
        assert_eq!(s.profiles.len(), 2);
        assert_eq!(s.profiles[1], profile);
        assert_ne!(profile.id, "work", "the file's id is not reused");
        assert_ne!(profile.id, "default");
        assert_eq!(profile.name, "Work (2)");
        assert_eq!(s.active_profile_id, "default");
        assert_eq!(result.key, ImportedKey::None);
    }

    #[test]
    fn an_export_carries_the_effective_values_without_the_coupling() {
        let s = settings();
        let work = profile_for_export(&s, "work", DEFAULT_NAME).expect("profile");
        assert_eq!(work.values, s.profiles[0].values);
        assert!(work.own.is_empty());
        assert!(work.own_entries.is_empty());
        let defaults = default_profile(&s);
        assert_eq!(defaults.values, ProfileValues::from_settings(&s));
        assert!(defaults.apps.is_empty());
    }

    #[test]
    fn an_import_couples_what_equals_the_defaults_here_and_owns_the_rest() {
        let mut s = settings();
        let mut file = imported("Mail");
        file.values.selected_language = "fr".to_string();
        // Whatever coupling a file claims, the defaults here decide.
        file.own = ["selected_model".to_string()].into_iter().collect();
        // Its prompts travel with it, as in a real file.
        let file = ExportedProfile {
            profile: file,
            prompts: s.post_process_prompts.clone(),
            own_workflow: None,
            held_own: None,
            speech_model_chosen: None,
        };
        let result = apply_import(
            &mut s,
            file,
            None,
            KeyConflictChoice::Ask,
            DEFAULT_NAME,
            1000,
        );
        let profile = result.profile.expect("imported");
        assert_eq!(
            profile.own,
            [
                "post_process_mode",
                "post_process_provider_id",
                "selected_language"
            ]
            .iter()
            .map(|f| f.to_string())
            .collect()
        );
        // A coupled value follows the defaults here from now on.
        crate::profile_layers::set_value(
            &mut s,
            &crate::profile_layers::Scope::Defaults,
            "selected_model",
            serde_json::json!("moonshine"),
        )
        .expect("set");
        let stored = s.profiles.iter().find(|p| p.id == profile.id).unwrap();
        assert_eq!(stored.values.selected_model, "moonshine");
        assert_eq!(stored.values.selected_language, "fr");
    }

    #[test]
    fn an_imported_profile_does_not_take_the_defaults_name() {
        let mut s = settings();
        let result = apply_import(
            &mut s,
            imported(DEFAULT_NAME),
            None,
            KeyConflictChoice::Ask,
            DEFAULT_NAME,
            1000,
        );
        assert_eq!(result.profile.unwrap().name, "Standard (2)");
    }

    #[test]
    fn two_imports_of_the_same_file_get_distinct_ids_and_names() {
        let mut s = settings();
        let a = apply_import(
            &mut s,
            imported("Mail"),
            None,
            KeyConflictChoice::Ask,
            DEFAULT_NAME,
            1000,
        );
        let b = apply_import(
            &mut s,
            imported("Mail"),
            None,
            KeyConflictChoice::Ask,
            DEFAULT_NAME,
            1000,
        );
        let (a, b) = (a.profile.unwrap(), b.profile.unwrap());
        assert_ne!(a.id, b.id);
        assert_eq!(a.name, "Mail");
        assert_eq!(b.name, "Mail (2)");
    }

    #[test]
    fn a_nameless_profile_is_imported_under_the_default_name_with_a_number() {
        let mut s = settings();
        let result = apply_import(
            &mut s,
            imported("  "),
            None,
            KeyConflictChoice::Ask,
            DEFAULT_NAME,
            1000,
        );
        assert_eq!(result.profile.unwrap().name, "Standard (2)");
    }

    fn key(value: &str) -> Option<ProviderKey> {
        Some(ProviderKey {
            provider_id: "anthropic".to_string(),
            key: value.to_string(),
        })
    }

    /// The API key `provider` has in `values`.
    fn key_in(values: &ProfileValues, provider: &str) -> serde_json::Value {
        crate::profiles::testing::value_of(values, "post_process_api_keys")[provider].clone()
    }

    #[test]
    fn an_imported_key_goes_into_the_imported_profile_only() {
        let mut s = settings();
        let before = s.clone();
        let result = apply_import(
            &mut s,
            imported("Mail"),
            key("sk-mail"),
            KeyConflictChoice::Ask,
            DEFAULT_NAME,
            1000,
        );
        assert_eq!(result.key, ImportedKey::Added);
        assert_eq!(result.conflict_provider_id, None);
        let profile = result.profile.expect("imported");
        assert_eq!(key_in(&profile.values, "anthropic"), "sk-mail");
        // Every other profile keeps its key; nothing to ask.
        assert_eq!(
            s.post_process_api_keys.get("anthropic").map(String::as_str),
            Some(ANTHROPIC_KEY)
        );
        assert_eq!(s.profiles[..1], before.profiles[..]);
    }

    #[test]
    fn the_key_in_use_here_is_the_same() {
        let mut s = settings();
        let result = apply_import(
            &mut s,
            imported("Mail"),
            key(ANTHROPIC_KEY),
            KeyConflictChoice::Ask,
            DEFAULT_NAME,
            1000,
        );
        assert_eq!(result.key, ImportedKey::Same);
        assert_eq!(
            key_in(&result.profile.expect("imported").values, "anthropic"),
            ANTHROPIC_KEY
        );
    }

    #[test]
    fn the_key_that_travels_is_the_profiles_own() {
        let mut s = settings();
        s.profiles[0].values = crate::profiles::testing::values_with(
            &s.profiles[0].values,
            serde_json::json!({
                "post_process_mode": "with_instruction_key",
                "post_process_api_keys": { "openai": "sk-work-own" },
            }),
        );
        assert_eq!(
            key_to_export(&s.profiles[0]),
            Some(ProviderKey {
                provider_id: "openai".to_string(),
                key: "sk-work-own".to_string(),
            })
        );
        let yaml = export(&s, "work", Some("geheim")).expect("export");
        assert!(!yaml.contains("sk-"), "{yaml}");
        assert!(!yaml.contains("post_process_api_keys"), "{yaml}");
    }

    #[test]
    fn an_import_gets_the_values_its_file_lacks_from_the_defaults() {
        let mut s = settings();
        let yaml = export(&s, "work", None).expect("export");
        let line = yaml
            .lines()
            .find(|line| line.trim_start().starts_with("selected_language:"))
            .expect("the export names the language")
            .to_string();
        let older = yaml.replace(&format!("{line}\n"), "");
        s.selected_language = "fr".to_string();
        crate::profile_layers::route_flat(&mut s);
        let (mut profile, _) = read_import(&older, None).expect("import");
        prepare_import_values(&older, &mut profile.values, &s);
        assert_eq!(profile.values.selected_language, "fr");
        // The keys never travel; the profile gets the defaults' keys here,
        // and the import couples them.
        assert_eq!(key_in(&profile.values, "anthropic"), ANTHROPIC_KEY);
        assert_eq!(key_in(&profile.values, "openai"), OPENAI_KEY);
        // A value the file has stays.
        assert_eq!(profile.values.post_process_provider_id, "openai");
    }

    #[test]
    fn applications_another_profile_has_are_dropped() {
        let mut s = settings();
        let mut profile = imported("Mail");
        profile.apps = vec![
            "com.apple.mail".to_string(),
            "com.apple.TextEdit".to_string(),
        ];
        let result = apply_import(
            &mut s,
            profile,
            None,
            KeyConflictChoice::Ask,
            DEFAULT_NAME,
            1000,
        );
        assert_eq!(result.dropped_apps, vec!["com.apple.mail".to_string()]);
        assert_eq!(
            result.profile.unwrap().apps,
            vec!["com.apple.TextEdit".to_string()]
        );
    }

    // DanyWhere: the prompt library (`prompt_library`). An exported profile
    // carries the texts of its active prompts; an import reuses a prompt
    // with the same name and text and never overwrites one.

    fn prompt(id: &str, name: &str, text: &str) -> LLMPrompt {
        LLMPrompt {
            id: id.to_string(),
            name: name.to_string(),
            prompt: text.to_string(),
        }
    }

    fn entry(id: &str, active: bool) -> crate::prompt_library::PromptOrderEntry {
        crate::prompt_library::PromptOrderEntry::new(id, active)
    }

    fn active_names(s: &AppSettings, profile: &Profile) -> Vec<String> {
        crate::prompt_library::active_prompts(
            &s.post_process_prompts,
            &profile.values.post_process_prompt_order,
        )
        .iter()
        .map(|p| p.name.clone())
        .collect()
    }

    #[test]
    fn the_active_prompts_travel_with_the_exported_profile() {
        let mut s = settings();
        s.post_process_prompts
            .push(prompt("p2", "Mail", "Make an email."));
        s.post_process_prompts
            .push(prompt("p3", "Kurz", "Make it short."));
        s.post_process_prompt_order =
            vec![entry("p3", true), entry("p1", false), entry("p2", true)];
        let yaml = export(&s, "default", Some("geheim")).expect("export");
        assert!(yaml.contains("Make it short."), "{yaml}");
        assert!(yaml.contains("Make an email."), "{yaml}");
        assert!(!yaml.contains("Clean it up."), "{yaml}");

        // Another computer has another "Mail" and the same "Kurz".
        let mut other = settings();
        other.post_process_prompts = vec![
            prompt("x1", "Mail", "Write a letter."),
            prompt("x2", "Kurz", "Make it short."),
        ];
        other.post_process_prompt_order = vec![entry("x1", true), entry("x2", false)];
        ensure_profiles(&mut other);
        let (mut profile, _) = read_import(&yaml, None).expect("import");
        prepare_import_values(&yaml, &mut profile.values, &other);
        let result = apply_import(
            &mut other,
            profile,
            None,
            KeyConflictChoice::Ask,
            DEFAULT_NAME,
            5,
        );
        let imported = result.profile.expect("imported");
        assert_eq!(imported.name, "Standard (2)");
        let names: Vec<&str> = other
            .post_process_prompts
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(names, vec!["Mail", "Kurz", "Mail · Standard (2)"]);
        assert_eq!(other.post_process_prompts[0].prompt, "Write a letter.");
        assert_eq!(
            active_names(&other, &imported),
            vec!["Kurz".to_string(), "Mail · Standard (2)".to_string()]
        );
        // The profile in use here keeps its own.
        assert_eq!(
            crate::prompt_library::active_prompts(
                &other.post_process_prompts,
                &other.post_process_prompt_order
            )
            .len(),
            1
        );
    }

    #[test]
    fn a_file_from_before_the_library_imports_its_prompts() {
        let yaml = "format: danywhere-profile\nversion: 1\nprofile:\n  id: default\n  name: Alt\n  values:\n    post_process_enabled: true\n    post_process_prompts:\n    - id: p1\n      name: Diktat (DE/EN)\n      prompt: Clean it up.\n    - id: p2\n      name: Mail\n      prompt: Make an email.\n    post_process_selected_prompt_id: p2\n  apps: []\n";
        let mut s = settings();
        // As `import_profile` does: the values the file lacks come from here,
        // but never the prompt order.
        let (mut profile, _) = read_import(yaml, None).expect("import");
        prepare_import_values(yaml, &mut profile.values, &s);
        let result = apply_import(
            &mut s,
            profile,
            None,
            KeyConflictChoice::Ask,
            DEFAULT_NAME,
            5,
        );
        let imported = result.profile.expect("imported");
        let names: Vec<&str> = s
            .post_process_prompts
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(names, vec!["Diktat (DE/EN)", "Mail"]);
        assert_eq!(active_names(&s, &imported), vec!["Mail".to_string()]);
    }

    #[test]
    fn an_export_file_gets_the_yaml_extension() {
        assert_eq!(with_yaml_extension("/tmp/Work"), "/tmp/Work.yaml");
        assert_eq!(with_yaml_extension("/tmp/Work.yaml"), "/tmp/Work.yaml");
        assert_eq!(with_yaml_extension("/tmp/Work.yml"), "/tmp/Work.yml");
        assert_eq!(with_yaml_extension("/tmp/a.b/Work"), "/tmp/a.b/Work.yaml");
    }
}

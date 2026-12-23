//! The workflow as the settings keep it (plan of the workflows, 2a, 2b and
//! 2d): one value `workflow` in the defaults (`default_values`), in each
//! profile that holds its own (`profiles[i].values`, `own` names
//! `workflow`) and in the flat copy of what applies now, inherited as a
//! whole (the user's 518 a): a profile that follows the defaults' workflow
//! stores no copy of it (`workflow` null, [`of_layer`]; review of W9,
//! 2026-12-20: twenty copies made every read of the settings slow), and
//! `profile_layers` neither copies nor routes it.
//!
//! It is what the four lists of shortcuts, the post-processing mode, the
//! hold time, the system and the keyboard library make
//! ([`super::from_lists`]), unless a person changed it on the page
//! "Workflow" (W10, [`edit_layer`]):
//!
//! - Each workflow notes what it was made from (`from_lists`): the SHA-256
//!   of those values ([`checksum`]) and whether the lists say all of it
//!   (`lossless`). A workflow whose checksum is that of its layer's values
//!   now is the stored source and stays as it was read, whatever this
//!   version doesn't know in it (a step, a parameter, a newer form,
//!   [`super::Stored`]), except one noted lossless that isn't what the
//!   lists make in this build, which is stale; one whose checksum isn't (the
//!   lists were changed, here or by an older app, the keyboard library or
//!   the system is another) is made anew from the lists ([`settle`]), as is
//!   a value that can't be read, and one a person changed is kept to
//!   restore.
//! - A change ([`edit_layer`], [`super::edit`]) is checked, then stored at
//!   once ([`store_edited`]): where the lists, changed as the workflow was
//!   (a key renamed, an end or instruction shortcut removed), say all of
//!   it, they are written along and the workflow is theirs; else it is
//!   stored as it is, not lossless, a profile holding it as its own, and
//!   the lists stay at the last state they could say (plan 2d).
//! - A profile holds its own workflow where it holds an own or switched-off
//!   entry of one of the four lists or its own post-processing mode, and
//!   where its workflow says more than the lists can (`lossless` false);
//!   every other profile follows the defaults'. No other value moves:
//!   `own` gains or loses `workflow` only, `own_entries` stay.
//! - The check of the word lists' names is a step of the workflow and a
//!   switch of the layer's values: [`check_names`] keeps the two apart.
//! - The lists and the mode stay in the file and are written as before,
//!   so an older app, which reads no `workflow`, works with them as before
//!   the update.
//! - Every workflow is kept beside the settings in `workflows.json`
//!   ([`Kept`], through the port's `SettingsFile::kept_workflows`), with the
//!   checksum it came from. A layer that comes without a workflow (an older
//!   app wrote the file) gets the kept one back where the checksums match;
//!   else the lists apply, and where the kept one said something else the
//!   core says once that it can be restored ([`to_offer`], [`told`],
//!   [`restore_earlier`]).
//!
//! What runs is the stored workflow ([`runs`]): one the lists say all of
//! where it is what they make, one they can't say where no check finds an
//! error in it and each exit that starts, cuts or ends a recording stands
//! for an entry of the lists (by its id, or the exit it was added like) or
//! starts at rest under a binding of its own ([`super::edit::nameable`]);
//! else the lists' workflow runs, and the log says why. An exit with a
//! step this version doesn't know is an error of the checks
//! (`Problem::UnknownStep`): such a workflow never runs.
//!
//! The starting picture ([`start_over`]) is the defaults' in a profile and
//! the factory's in the defaults.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::checks::{check, errors, CheckContext};
use super::edit::{
    apply, bare, noted_origins, origins_of, with_origins, Edit, EditContext, ListEntry, Refused,
    Told,
};
use super::from_lists::{from_lists, Made, Origin};
use super::model::{Extra, Stored, Workflow};
use crate::append_text::KeyPlatform;
use crate::json_conversion::{JsonConversion, Serde};
use crate::profiles::{Profile, ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, KeyboardImplementation};

/// The serde name of the value in a layer and the flat settings.
pub const FIELD: &str = crate::profiles::WORKFLOW_FIELD;
/// The name of the field of a workflow that says what it was made from.
pub const FROM_LISTS: &str = "from_lists";
/// The file beside the settings that keeps every workflow.
pub const KEPT_FILE: &str = "workflows.json";
/// The version of [`Kept`]'s form.
pub const KEPT_FORMAT: u32 = 1;
/// The lists a profile's own entries make its workflow its own.
pub const LISTS: [&str; 4] = ["start_keys", "hold_keys", "end_keys", "instruction_keys"];

/// What a stored workflow was made from.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FromLists {
    /// [`checksum`] of the values it was made from.
    pub sha256: String,
    /// Whether the lists say all of it: the workflow is what they make.
    #[serde(default)]
    pub lossless: bool,
    /// [`lists_checksum`] of the values a workflow a person changed was
    /// made from: while its lists stay, a change of the hold time, the
    /// system or the keyboard library keeps it ([`current`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lists: String,
    /// In a workflow a person changed: that its steps say which end checks
    /// the names of the word lists, and what the layer's switch said beside
    /// it then ([`check_names`]); `None`: changed before there was the step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names_check: Option<bool>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// The SHA-256, in hex, of the four lists and the post-processing mode of
/// `values` alone: what a workflow a person changed was changed beside.
pub fn lists_checksum(values: &ProfileValues) -> String {
    let made_from = serde_json::json!({
        "start_keys": values.start_keys,
        "hold_keys": values.hold_keys,
        "end_keys": values.end_keys,
        "instruction_keys": values.instruction_keys,
        "post_process_mode": values.post_process_mode,
    });
    let digest = Sha256::digest(made_from.to_string().as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `workflow`, which a person changed, in its file form: noted as made
/// from values of `sha256` ([`changed_checksum`]) whose lists are those of
/// `values`, its steps saying which end checks the names.
pub fn changed_form(workflow: &Workflow, sha256: &str, values: &ProfileValues) -> Value {
    let mut stored = stored_form(workflow, sha256, false);
    if let Some(note) = stored.get_mut(FROM_LISTS).and_then(Value::as_object_mut) {
        note.insert("lists".to_string(), Value::String(lists_checksum(values)));
        note.insert("names_check".to_string(), values.word_list_llm_check.into());
    }
    stored
}

/// `stored`, a workflow a person changed whose lists are those of
/// `values`, noted as made from values of `sha256`, where the hold time,
/// the system or the keyboard library changed; `None` otherwise.
fn renoted(stored: &Value, values: &ProfileValues, sha256: &str) -> Option<Value> {
    let note = from_lists_of(stored)?;
    if note.lossless || note.lists.is_empty() || note.lists != lists_checksum(values) {
        return None;
    }
    if !matches!(Stored::read(stored), Stored::Known(_)) {
        return None;
    }
    let mut stored = stored.clone();
    let note = stored.get_mut(FROM_LISTS)?.as_object_mut()?;
    note.insert("sha256".to_string(), Value::String(sha256.to_string()));
    Some(stored)
}

/// The SHA-256, in hex, of what [`from_lists`] makes a workflow from: the
/// four lists, the post-processing mode, the hold time, the system and the
/// keyboard library, and the switch `word_list_llm_check` where it is on
/// (the step `Action::CheckNames`): left out where it is off, so every
/// note from before the step still reads as made from these values. A
/// workflow a person changed is noted without the switch
/// ([`changed_checksum`]).
pub fn checksum(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> String {
    checksum_of(
        values,
        hold_ms,
        platform,
        library,
        values.word_list_llm_check,
    )
}

/// [`checksum`] as a workflow a person changed notes it: without the switch
/// `word_list_llm_check`, since its steps say which end checks the names.
pub fn changed_checksum(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> String {
    checksum_of(values, hold_ms, platform, library, false)
}

fn checksum_of(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    check_names: bool,
) -> String {
    let mut made_from = serde_json::json!({
        "start_keys": values.start_keys,
        "hold_keys": values.hold_keys,
        "end_keys": values.end_keys,
        "instruction_keys": values.instruction_keys,
        "post_process_mode": values.post_process_mode,
        "hold_ms": hold_ms,
        "system": format!("{platform:?}"),
        "keyboard": library,
    });
    if check_names {
        made_from["word_list_llm_check"] = Value::Bool(true);
    }
    let digest = Sha256::digest(made_from.to_string().as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What `stored` (a workflow's file form) says it was made from; `None`
/// where it says nothing that reads.
pub fn from_lists_of(stored: &Value) -> Option<FromLists> {
    serde_json::from_value(stored.get(FROM_LISTS)?.clone()).ok()
}

/// `workflow` in its file form, noted as made from values of `sha256`.
pub fn stored_form(workflow: &Workflow, sha256: &str, lossless: bool) -> Value {
    with_note(workflow, sha256, lossless).to_json()
}

/// `workflow` noted as made from values of `sha256`.
fn with_note(workflow: &Workflow, sha256: &str, lossless: bool) -> Workflow {
    let mut workflow = workflow.clone();
    let note = FromLists {
        sha256: sha256.to_string(),
        lossless,
        lists: String::new(),
        names_check: None,
        extra: Extra::new(),
    };
    workflow.extra.insert(
        FROM_LISTS.to_string(),
        serde_json::to_value(note).unwrap_or(Value::Null),
    );
    workflow
}

/// `workflow` without its note of what it was made from.
fn body(workflow: &Workflow) -> Workflow {
    let mut workflow = workflow.clone();
    workflow.extra.remove(FROM_LISTS);
    workflow
}

/// Whether `stored` is noted as made from values of `sha256`.
fn made_from(stored: &Value, sha256: &str) -> bool {
    from_lists_of(stored).is_some_and(|note| note.sha256 == sha256)
}

/// `stored` noted as made from no layer's values here and not lossless:
/// a workflow from elsewhere (a profile's file), which [`settle`] replaces
/// with the lists' and keeps to restore.
pub fn made_from_nothing_here(mut stored: Value) -> Value {
    let names_check = from_lists_of(&stored).and_then(|note| note.names_check);
    if let Some(map) = stored.as_object_mut() {
        let note = FromLists {
            sha256: String::new(),
            lossless: false,
            lists: String::new(),
            names_check,
            extra: Extra::new(),
        };
        map.insert(
            FROM_LISTS.to_string(),
            serde_json::to_value(note).unwrap_or(Value::Null),
        );
    }
    stored
}

/// Whether the lists say all of `stored`.
pub(crate) fn lossless(stored: &Value) -> bool {
    from_lists_of(stored).is_some_and(|note| note.lossless)
}

/// Every workflow kept beside the settings (`workflows.json`), by layer:
/// `default` for the defaults, a profile's id for its own.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Kept {
    #[serde(default)]
    pub format: u32,
    #[serde(default)]
    pub layers: BTreeMap<String, KeptLayer>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// One layer's kept workflow.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct KeptLayer {
    /// The workflow, as the settings hold it.
    pub workflow: Value,
    /// [`checksum`] of the layer's values it belongs to.
    pub sha256: String,
    /// A workflow the lists replaced that said something else, which can
    /// be restored ([`restore_earlier`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earlier: Option<Earlier>,
    /// The workflows replaced before `earlier`, newest first, at most
    /// [`OLDER_KEPT`]: a replacement never takes one that is kept to
    /// restore; [`restore_earlier`] offers the newest of them next.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub older: Vec<Earlier>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// How many workflows replaced before the newest one a layer keeps.
pub const OLDER_KEPT: usize = 4;

/// A workflow the lists replaced.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Earlier {
    pub workflow: Value,
    /// Whether the person was told that it can be restored.
    #[serde(default)]
    pub told: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Kept {
    /// The kept workflows of `value` (the file's content); `None` for a
    /// file that doesn't read, which the next write replaces.
    pub fn read(value: &Value) -> Option<Self> {
        match serde_json::from_value(value.clone()) {
            Ok(kept) => Some(kept),
            Err(_) => {
                log::warn!("{KEPT_FILE} doesn't read; it is written anew");
                None
            }
        }
    }

    /// Its file form.
    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// What [`settle`] did.
#[derive(Debug, Clone, PartialEq)]
pub struct Settled {
    /// It changed the settings.
    pub changed: bool,
    /// The workflows to keep beside them now.
    pub kept: Kept,
}

/// The facts a layer's workflow is made with, and the workflows made so
/// far by their [`checksum`]: layers with the same lists make the same
/// workflow, made once (twenty profiles copied from one make it once).
struct Making<J = Serde> {
    /// What the workflows are read and written through.
    json: J,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    made: std::cell::RefCell<BTreeMap<String, Value>>,
}

impl Making {
    fn of(settings: &AppSettings, platform: KeyPlatform) -> Self {
        Self::through(Serde, settings, platform)
    }
}

impl<J: JsonConversion> Making<J> {
    fn through(json: J, settings: &AppSettings, platform: KeyPlatform) -> Self {
        Self {
            json,
            hold_ms: settings.hold_threshold_ms,
            platform,
            library: settings.keyboard_implementation,
            made: std::cell::RefCell::new(BTreeMap::new()),
        }
    }

    fn checksum(&self, values: &ProfileValues) -> String {
        checksum(values, self.hold_ms, self.platform, self.library)
    }

    /// The workflow the lists of `values` make, in its file form.
    fn made(&self, values: &ProfileValues, sha256: &str) -> Value {
        if let Some(made) = self.made.borrow().get(sha256) {
            return made.clone();
        }
        let made = from_lists(values, self.hold_ms, self.platform, self.library);
        let made = self
            .json
            .write(&with_note(&made.workflow, sha256, true))
            .unwrap_or(Value::Null);
        self.made
            .borrow_mut()
            .insert(sha256.to_string(), made.clone());
        made
    }
}

/// One layer's workflow after [`settle`] (`None` for a profile that
/// follows the defaults'), and the workflow it replaced where that said
/// something else.
struct Layer {
    workflow: Option<Value>,
    sha256: String,
    earlier: Option<Value>,
}

/// The workflow a layer with `values` holds, with the check of the names as
/// its steps say it ([`check_names::moved_in`]): its own where it is noted as
/// made from them, else the one `kept` keeps for them where the layer
/// comes without one; `None` where neither is so, and where one the lists
/// say all of isn't what they make in this build (review of W9:
/// it would stay stale in the file).
/// That last comparison runs only where `compare_lossless`: a read of the
/// file, not a change this build made ([`settle_after_change`]).
fn current(
    making: &Making<impl JsonConversion>,
    values: &ProfileValues,
    kept: Option<&KeptLayer>,
    compare_lossless: bool,
) -> Option<Value> {
    let found = current_noted(making, values, kept)?;
    // A changed workflow that doesn't note the entries its exits stand
    // for (the first part of W10 stored them so) would stand for whatever
    // the lists' numbering gives its exits' ids now: made anew, and kept
    // to restore ([`made_anew`]).
    if !lossless(&found) {
        if let Stored::Known(workflow) = Stored::read_through(making.json, &found) {
            noted_origins(&workflow)?;
        }
    }
    if compare_lossless && lossless(&found) {
        let made = making.made(values, &making.checksum(values));
        let same = matches!(
            (
                Workflow::from_json_through(making.json, &found),
                Workflow::from_json_through(making.json, &made),
            ),
            (Ok(found), Ok(made)) if body(&found) == body(&made)
        );
        if !same {
            return None;
        }
    }
    Some(check_names::moved_in(found, values.word_list_llm_check))
}

/// [`current`] by the notes alone.
fn current_noted(
    making: &Making<impl JsonConversion>,
    values: &ProfileValues,
    kept: Option<&KeptLayer>,
) -> Option<Value> {
    let is_theirs = |stored: &Value| made_from(stored, &making.checksum_for(stored, values));
    match &values.workflow {
        // A value that doesn't read is made anew, whatever it notes.
        Some(stored)
            if is_theirs(stored)
                && !matches!(
                    Stored::read_through(making.json, stored),
                    Stored::Unreadable { .. }
                ) =>
        {
            Some(stored.clone())
        }
        Some(stored) => renoted(stored, values, &making.changed_checksum(values)),
        None => kept
            .filter(|kept| made_from(&kept.workflow, &kept.sha256) && is_theirs(&kept.workflow))
            .map(|kept| {
                check_names::after_an_older_app(kept.workflow.clone(), values.word_list_llm_check)
            }),
    }
}

/// The workflow the lists make for a layer that holds no current one, and
/// what it replaced where that said something the lists don't: a
/// workflow the lists couldn't say, one that doesn't read or is of a newer
/// form; for a layer an older app wrote without one, the one `kept` keeps,
/// where it is such. One the old lists said all of is what they said: the
/// lists as they are now replace it, as a change of them here does.
fn made_anew(
    making: &Making<impl JsonConversion>,
    values: &ProfileValues,
    kept: Option<&KeptLayer>,
) -> Layer {
    let sha256 = making.checksum(values);
    let workflow = making.made(values, &sha256);
    let same = |other: &Value| match (
        Workflow::from_json_through(making.json, other),
        Workflow::from_json_through(making.json, &workflow),
    ) {
        (Ok(other), Ok(made)) => bare(&other) == bare(&made),
        _ => false,
    };
    let says_more = |stored: &Value| {
        !matches!(Stored::read_through(making.json, stored), Stored::Known(_)) || !lossless(stored)
    };
    let earlier = match &values.workflow {
        Some(stored) => Some(stored),
        None => kept.map(|kept| &kept.workflow),
    }
    .filter(|stored| says_more(stored) && !same(stored))
    .cloned();
    Layer {
        workflow: Some(workflow),
        sha256,
        earlier,
    }
}

/// The workflows of a stored value, set aside while the settings are
/// completed and migrated (`settings::migrations`): nothing there reads
/// them, and parsing, cloning and coupling them took most of a read of
/// settings that hold several (review of W9, 2026-12-20). [`settle`] alone
/// decides about them, after they are put back.
#[derive(Debug, Default)]
pub struct Aside {
    flat: Option<Value>,
    defaults: Option<Value>,
    profiles: Vec<(String, Value)>,
}

impl Aside {
    /// Takes every `workflow` out of `stored` (the settings as JSON),
    /// leaving null in its place, so that a key that was there still is.
    pub fn take(stored: &mut Value) -> Self {
        fn take_from(values: Option<&mut Value>) -> Option<Value> {
            let slot = values?.as_object_mut()?.get_mut(FIELD)?;
            Some(std::mem::take(slot)).filter(|value| !value.is_null())
        }
        let flat = take_from(Some(&mut *stored));
        let defaults = take_from(stored.get_mut("default_values"));
        let mut profiles = Vec::new();
        if let Some(stored_profiles) = stored.get_mut("profiles").and_then(Value::as_array_mut) {
            for profile in stored_profiles {
                let id = profile
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if let (Some(id), Some(workflow)) = (id, take_from(profile.get_mut("values"))) {
                    profiles.push((id, workflow));
                }
            }
        }
        Self {
            flat,
            defaults,
            profiles,
        }
    }

    /// Puts what [`take`](Self::take) took back into `settings`, each
    /// profile's by its id; what a profile gone since held goes with it.
    pub fn put_back(self, settings: &mut AppSettings) {
        if self.flat.is_some() {
            settings.workflow = self.flat;
        }
        if let (Some(defaults), Some(workflow)) = (settings.default_values.as_mut(), self.defaults)
        {
            defaults.workflow = Some(workflow);
        }
        // Each profile's by its id, and of two of one id (a file edited by
        // hand) each its own in their order (review of W9).
        let mut given: Vec<usize> = Vec::new();
        for (id, workflow) in self.profiles {
            let index = settings
                .profiles
                .iter()
                .enumerate()
                .position(|(index, p)| p.id == id && !given.contains(&index));
            if let Some(index) = index {
                given.push(index);
                settings.profiles[index].values.workflow = Some(workflow);
            }
        }
    }
}

/// The workflow layer `id` (`default` or a profile's id) holds: a
/// profile's own, else the defaults', which a profile that follows them
/// doesn't store a copy of; `None` for a layer that isn't there.
pub fn of_layer<'a>(settings: &'a AppSettings, id: &str) -> Option<&'a Value> {
    let defaults = || {
        settings
            .default_values
            .as_ref()
            .and_then(|values| values.workflow.as_ref())
    };
    if id == DEFAULT_PROFILE_ID {
        return defaults();
    }
    let profile = settings.profiles.iter().find(|profile| profile.id == id)?;
    match &profile.values.workflow {
        Some(own) if profile.own.contains(FIELD) => Some(own),
        _ => defaults(),
    }
}

/// `values` with the defaults' workflow where they hold none: those of a
/// profile that follows the defaults' workflow, which holds no copy of it.
pub fn followed(settings: &AppSettings, mut values: ProfileValues) -> ProfileValues {
    if values.workflow.is_none() {
        values.workflow = settings
            .default_values
            .as_ref()
            .and_then(|defaults| defaults.workflow.clone());
    }
    values
}

/// Whether profile `profile`'s lists or mode are its own: then its
/// workflow is.
fn lists_own(profile: &Profile) -> bool {
    profile.own.contains("post_process_mode")
        || LISTS.iter().any(|list| {
            profile
                .own_entries
                .get(*list)
                .is_some_and(|entries| !entries.is_empty())
        })
}

/// Whether profile `profile`'s switch of the names' check is another than
/// the defaults', `defaults`: then its workflow is its own too, since the
/// check is a step of it.
fn switch_own(profile: &Profile, defaults: bool) -> bool {
    profile.own.contains(check_names::CHECK_SWITCH)
        && profile.values.word_list_llm_check != defaults
}

/// Brings every layer's workflow in line with its lists (module comment):
/// keeps what is current, restores from `kept` what an older app dropped,
/// makes anew what isn't, follows the lists' coupling, and sets the flat
/// copy. Returns whether the settings changed, and the workflows to keep.
pub fn settle(settings: &mut AppSettings, platform: KeyPlatform, kept: Option<&Kept>) -> Settled {
    settle_through(Serde, settings, platform, kept)
}

/// [`settle`] with the workflows converted through `json`.
pub(crate) fn settle_through(
    json: impl JsonConversion,
    settings: &mut AppSettings,
    platform: KeyPlatform,
    kept: Option<&Kept>,
) -> Settled {
    settle_with(json, settings, platform, kept, true)
}

/// [`settle`] after a change this build made to settings it read and
/// settled before (`settings::update`): a workflow noted lossless there
/// is the one this build makes, so it isn't made again to be compared,
/// which kept every change of the settings at the cost it had before the
/// comparison; a read of the file compares ([`settle`]).
pub fn settle_after_change(
    settings: &mut AppSettings,
    platform: KeyPlatform,
    kept: Option<&Kept>,
) -> Settled {
    settle_with(Serde, settings, platform, kept, false)
}

fn settle_with(
    json: impl JsonConversion,
    settings: &mut AppSettings,
    platform: KeyPlatform,
    kept: Option<&Kept>,
    compare_lossless: bool,
) -> Settled {
    let making = Making::through(json, settings, platform);
    let kept_layer = |id: &str| kept.and_then(|kept| kept.layers.get(id));
    let mut layers: BTreeMap<String, Layer> = BTreeMap::new();
    let mut changed = false;
    let kept_default = kept_layer(DEFAULT_PROFILE_ID);

    let Some(defaults) = settings.default_values.as_ref() else {
        return Settled {
            changed: false,
            kept: kept.cloned().unwrap_or_default(),
        };
    };
    // The defaults' changed workflow as it stands, for a profile that
    // followed it with another switch ([`check_names::as_own`]).
    let followed_until_now = defaults.workflow.clone();
    let found = current(&making, defaults, kept_default, compare_lossless);
    if found.is_none() {
        let switch = check_names::switch_for_anew(defaults, kept_default);
        changed |= switch != defaults.word_list_llm_check;
        check_names::set_switch(settings, DEFAULT_PROFILE_ID, switch);
    }
    // Sets `slot` to `workflow` where it holds something else; compared in
    // place rather than cloned before and after, since every change of the
    // settings settles them.
    let mut put = |slot: &mut Option<Value>, workflow: Option<&Value>| {
        if slot.as_ref() != workflow {
            *slot = workflow.cloned();
            changed = true;
        }
    };
    let mut own_changed = false;
    let mut defaults_workflow = Value::Null;
    let mut defaults_switch = false;
    if let Some(defaults) = settings.default_values.as_mut() {
        let layer = match found {
            Some(workflow) => Layer {
                sha256: making.checksum_for(&workflow, defaults),
                workflow: Some(workflow),
                earlier: None,
            },
            None => made_anew(&making, defaults, kept_default),
        };
        put(&mut defaults.workflow, layer.workflow.as_ref());
        defaults_workflow = layer.workflow.clone().unwrap_or(Value::Null);
        defaults_switch = defaults.word_list_llm_check;
        layers.insert(DEFAULT_PROFILE_ID.to_string(), layer);
    }

    for profile in settings.profiles.iter_mut() {
        let kept = kept_layer(&profile.id);
        let found = current(&making, &profile.values, kept, compare_lossless);
        // A workflow of its own the lists replace: an end it took the
        // check from never gets it back, neither from its lists nor from
        // the defaults' workflow it follows from now on.
        let had_own = profile.own.contains(FIELD) || profile.values.workflow.is_none();
        if found.is_none() && had_own {
            let switch = check_names::switch_for_anew(&profile.values, kept);
            if switch != profile.values.word_list_llm_check {
                profile.values.word_list_llm_check = switch;
                profile.own.insert(check_names::CHECK_SWITCH.to_string());
                own_changed = true;
            }
        }
        let own = lists_own(profile)
            || switch_own(profile, defaults_switch)
            || found.as_ref().is_some_and(|workflow| !lossless(workflow));
        let layer = if !own {
            // The lists follow the defaults, and so does the workflow:
            // the same values make the same one, which the profile holds
            // no copy of (the defaults' applies, `of_layer`). What it
            // replaced that the lists couldn't say stays restorable.
            let earlier = match &profile.values.workflow {
                Some(stored) if !lossless(stored) && *stored != defaults_workflow => {
                    Some(stored.clone())
                }
                _ => None,
            };
            own_changed |= profile.own.remove(FIELD);
            Layer {
                workflow: None,
                sha256: making.checksum(&profile.values),
                earlier,
            }
        } else {
            own_changed |= profile.own.insert(FIELD.to_string());
            // One that followed the defaults' changed workflow until now
            // and checks the names otherwise goes on with its keys and
            // steps.
            let followed = found.is_none()
                && !lists_own(profile)
                && profile.values.workflow.is_none()
                && kept.is_none_or(|kept| kept.workflow.is_null());
            let found = found.or_else(|| {
                let stored = followed_until_now.as_ref().filter(|_| followed)?;
                check_names::as_own(&making, &profile.values, stored)
            });
            match found {
                Some(workflow) => Layer {
                    sha256: making.checksum_for(&workflow, &profile.values),
                    workflow: Some(workflow),
                    earlier: None,
                },
                None => made_anew(&making, &profile.values, kept),
            }
        };
        put(&mut profile.values.workflow, layer.workflow.as_ref());
        layers.insert(profile.id.clone(), layer);
    }

    let in_use = layers
        .get(&settings.active_profile_id)
        .or_else(|| layers.get(DEFAULT_PROFILE_ID))
        .and_then(|layer| layer.workflow.as_ref())
        .unwrap_or(&defaults_workflow);
    put(&mut settings.workflow, Some(in_use));
    let mut changed = changed || own_changed;
    // The flat copy of the switch is the layer's in use.
    if let Some(switch) = check_names::in_use(settings) {
        changed |= settings.word_list_llm_check != switch;
        settings.word_list_llm_check = switch;
    }
    Settled {
        changed,
        kept: kept_now(kept, layers),
    }
}

/// The workflows to keep after [`settle`]: each layer's that holds its
/// own, with what it replaced, or what was restorable before until it is
/// replaced; a profile that follows the defaults' keeps nothing but what
/// it replaced (its `workflow` null), since there is nothing of its own to
/// bring back.
fn kept_now(kept: Option<&Kept>, layers: BTreeMap<String, Layer>) -> Kept {
    let mut now = Kept {
        format: KEPT_FORMAT,
        layers: BTreeMap::new(),
        extra: kept.map(|kept| kept.extra.clone()).unwrap_or_default(),
    };
    for (id, layer) in layers {
        let before = kept.and_then(|kept| kept.layers.get(&id));
        if layer.workflow.is_none()
            && layer.earlier.is_none()
            && before.is_none_or(|b| b.earlier.is_none() && b.older.is_empty())
        {
            continue;
        }
        let mut older = before.map(|b| b.older.clone()).unwrap_or_default();
        let earlier = match layer.earlier {
            Some(workflow) => {
                log::info!("The workflow of layer {id} follows its lists; the one before is kept to restore");
                // The one kept before stays restorable behind it.
                if let Some(previous) = before.and_then(|before| before.earlier.clone()) {
                    if previous.workflow != workflow {
                        older.insert(0, previous);
                    }
                }
                older.retain(|kept| kept.workflow != workflow);
                older.truncate(OLDER_KEPT);
                Some(Earlier {
                    workflow,
                    told: false,
                    extra: Extra::new(),
                })
            }
            None => before.and_then(|before| before.earlier.clone()),
        };
        now.layers.insert(
            id,
            KeptLayer {
                workflow: layer.workflow.unwrap_or(Value::Null),
                sha256: layer.sha256,
                earlier,
                older,
                extra: before
                    .map(|before| before.extra.clone())
                    .unwrap_or_default(),
            },
        );
    }
    // A layer the settings don't hold (now): what a person changed of it,
    // or replaced it with, stays (review of W9: a settings file
    // that couldn't be read is set aside and the next read starts from the
    // factory's, and workflows.json would lose the only copy).
    if let Some(kept) = kept {
        for (id, layer) in &kept.layers {
            let said_more = !layer.workflow.is_null() && !lossless(&layer.workflow);
            let restorable = layer.earlier.is_some() || !layer.older.is_empty();
            if !now.layers.contains_key(id) && (said_more || restorable) {
                now.layers.insert(id.clone(), layer.clone());
            }
        }
    }
    now
}

/// The layers whose earlier workflow can be restored and of which the
/// person wasn't told yet: the core says it once.
pub fn to_offer(kept: &Kept) -> Vec<String> {
    kept.layers
        .iter()
        .filter(|(_, layer)| layer.earlier.as_ref().is_some_and(|earlier| !earlier.told))
        .map(|(id, _)| id.clone())
        .collect()
}

/// Notes that the person was told of layer `id`'s earlier workflow;
/// returns whether that changed anything.
pub fn told(kept: &mut Kept, id: &str) -> bool {
    match kept
        .layers
        .get_mut(id)
        .and_then(|layer| layer.earlier.as_mut())
    {
        Some(earlier) if !earlier.told => {
            earlier.told = true;
            true
        }
        _ => false,
    }
}

/// Puts layer `id`'s earlier workflow back in place of the lists' (a
/// profile then holds it as its own), noted as made from the layer's
/// values now, and lossless only where it is what they make. The kept
/// earlier one goes, and the one replaced before it
/// ([`KeptLayer::older`]) is offered next. Fails where nothing is kept
/// for `id`, the layer is gone, the earlier one notes no entries its exits
/// stand for and the lists are no longer those it was made from, or one
/// of its keys went to another shortcut since (`key-of-shortcut:…`, as on
/// the page); nothing changes then.
pub fn restore_earlier(
    original: &mut AppSettings,
    kept: &mut Kept,
    id: &str,
    platform: KeyPlatform,
) -> Result<(), String> {
    let mut next = original.clone();
    let settings = &mut next;
    let making = Making::of(settings, platform);
    let earlier = kept
        .layers
        .get(id)
        .and_then(|layer| layer.earlier.clone())
        .ok_or_else(|| format!("workflow-nothing-to-restore:{id}"))?;
    let restore = |values: &mut ProfileValues| {
        let sha256 = making.changed_checksum(values);
        let made = from_lists(values, making.hold_ms, making.platform, making.library);
        let stored = check_names::moved_in(earlier.workflow.clone(), values.word_list_llm_check);
        let workflow = match Workflow::from_json(&stored) {
            // Its exits stand for the entries it notes, whatever the
            // lists' numbering is now; one that notes none, by their ids,
            // only in the lists it was made from: in others the same id
            // may be another entry's exit.
            Ok(workflow) if bare(&workflow) == bare(&made.workflow) => {
                stored_form(&made.workflow, &making.checksum(values), true)
            }
            Ok(workflow)
                if noted_origins(&workflow).is_none()
                    && from_lists_of(&earlier.workflow)
                        .is_none_or(|note| note.sha256 != sha256) =>
            {
                return Err(format!("workflow-earlier-stands-for-nothing:{id}"));
            }
            Ok(workflow) => changed_form(&with_origins(&body(&workflow), &made), &sha256, values),
            // Of a newer form or unreadable: as it was, never run.
            Err(_) => {
                let mut value = earlier.workflow.clone();
                if let Some(map) = value.as_object_mut() {
                    let note = FromLists {
                        sha256: sha256.clone(),
                        lossless: false,
                        lists: String::new(),
                        names_check: from_lists_of(&stored).and_then(|note| note.names_check),
                        extra: Extra::new(),
                    };
                    map.insert(
                        FROM_LISTS.to_string(),
                        serde_json::to_value(note).unwrap_or(Value::Null),
                    );
                }
                value
            }
        };
        values.workflow = Some(workflow.clone());
        let sha256 = making.checksum_for(&workflow, values);
        Ok((workflow, sha256))
    };
    let (workflow, sha256) = if id == DEFAULT_PROFILE_ID {
        let defaults = settings
            .default_values
            .as_mut()
            .ok_or_else(|| "workflow-no-defaults".to_string())?;
        restore(defaults)?
    } else {
        let profile = settings
            .profiles
            .iter_mut()
            .find(|profile| profile.id == id)
            .ok_or_else(|| format!("workflow-profile-gone:{id}"))?;
        let restored = restore(&mut profile.values)?;
        profile.own.insert(FIELD.to_string());
        restored
    };
    // Its keys may have gone to another shortcut since it was replaced:
    // checked as a change on the page is ([`keys_beside_layers`]), against
    // the workflow the layer runs now.
    if let (Ok(before), Ok(restored)) = (
        Workflow::from_json(of_layer(original, id).unwrap_or(&Value::Null)),
        Workflow::from_json(&workflow),
    ) {
        keys_beside_layers(settings, id, &body(&before), &body(&restored))
            .map_err(|refused| refused.code)?;
    }
    if let Some(layer) = kept.layers.get_mut(id) {
        layer.workflow = workflow;
        layer.sha256 = sha256;
        // The one replaced before it is offered next.
        layer.earlier = (!layer.older.is_empty()).then(|| layer.older.remove(0));
    }
    // Profiles that follow the defaults follow a restored one too; the
    // flat copy is the layer's in use.
    let settled = settle(settings, platform, Some(kept));
    *kept = settled.kept;
    *original = next;
    Ok(())
}

/// Where the workflow that runs came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The layer's stored workflow, which is what its lists make.
    Stored,
    /// The lists: no stored workflow of these values, or one they can't
    /// say, which doesn't run yet.
    Lists,
}

/// The workflow that runs for `values` on `platform` with `library` and
/// hold time `hold_ms`: the stored one where it is noted as made from
/// these very values (a changed one without the switch of the names' check,
/// [`changed_checksum`]), with the entries of the lists its exits stand for
/// ([`super::edit::origins_of`]); else what the lists make. A stored one
/// the lists say all of runs only where it is what they make in this build
/// (else it is stale, and [`settle`] makes it anew); one they can't say
/// (a person changed it, W10) runs where no check finds an error in it and
/// the app can carry out every exit ([`super::edit::nameable`]).
pub fn runs(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> (Made, Source) {
    let made = from_lists(values, hold_ms, platform, library);
    let Some(stored) = &values.workflow else {
        return (made, Source::Lists);
    };
    let noted = if lossless(stored) {
        checksum(values, hold_ms, platform, library)
    } else {
        changed_checksum(values, hold_ms, platform, library)
    };
    if !made_from(stored, &noted) {
        return (made, Source::Lists);
    }
    let Ok(workflow) = Workflow::from_json(stored) else {
        return (made, Source::Lists);
    };
    let workflow = body(&workflow);
    if lossless(stored) {
        if workflow == made.workflow {
            return (Made { workflow, ..made }, Source::Stored);
        }
        log::info!("The stored workflow is not what the lists make in this build; the lists' runs");
        return (made, Source::Lists);
    }
    if noted_origins(&workflow).is_none() {
        log::warn!("The stored workflow doesn't say what its exits stand for; the lists' runs");
        return (made, Source::Lists);
    }
    let mut context = CheckContext::new(platform, library);
    context.never_post_processes =
        values.post_process_mode == crate::settings::PostProcessMode::Never;
    let problems = check(&workflow, &context);
    let found = errors(&problems);
    if !found.is_empty() {
        log::warn!(
            "The stored workflow has errors and doesn't run; the lists' runs: {:?}",
            found
                .iter()
                .map(|problem| problem.code())
                .collect::<Vec<_>>()
        );
        return (made, Source::Lists);
    }
    if let Err(exit) = super::edit::keys_taken(&workflow, &made, library) {
        log::warn!(
            "The stored workflow's exit {exit} has a key the keyboard library doesn't take; the lists' runs"
        );
        return (made, Source::Lists);
    }
    if let Err(code) = super::edit::carried_out(&workflow, &made, context.never_post_processes) {
        log::warn!(
            "The stored workflow says what its end doesn't carry out ({code}); the lists' runs"
        );
        return (made, Source::Lists);
    }
    match super::edit::nameable(&workflow, &made) {
        Ok(own) => (own, Source::Stored),
        Err(unnamed) => {
            log::warn!(
                "The stored workflow's exit {} stands for nothing the app can carry out; the lists' runs",
                unnamed.exit
            );
            (made, Source::Lists)
        }
    }
}

/// The steps a dictation's end `choice` takes where `values`' stored
/// workflow was changed (W10) and runs: those of the exit that stands for
/// that end and whose steps or pieces differ from the exit of the same id
/// the lists make, the first in the order of the circles, without the
/// reveal a secret recording's exit begins with; `None` where no such
/// exit differs, the workflow is the lists' or doesn't run, so the end
/// reads its values as it always did (`end_steps::ExitSteps::of_end`).
/// Several exits may stand for one end: out of a text recording (a secret
/// recording's too), and, read with `spoken` (an end after a spoken
/// instruction, an instruction shortcut's always), out of a recording of
/// the spoken instruction as the entry after an instruction key
/// (`edit::read_as`), so a change of one counts only for the ends of its
/// phase; within a phase the run doesn't hand over which one it took, so
/// a change counts for every way to that end there, and a workflow runs
/// only where all those exits take the same steps (`edit::carried_out`,
/// `end-steps-differ`).
pub fn end_steps(
    values: &ProfileValues,
    choice: &crate::end_keys::EndChoice,
    spoken: bool,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Option<crate::end_steps::ExitSteps> {
    // Cheap first: only a stored workflow the lists can't say is looked at.
    let stored = values.workflow.as_ref()?;
    if from_lists_of(stored).is_none_or(|note| note.lossless) {
        return None;
    }
    let (made, source) = runs(values, hold_ms, platform, library);
    if source != Source::Stored {
        return None;
    }
    changed_steps(&made, values, choice, spoken, hold_ms, platform, library)
}

/// The workflow `values` hold where a person changed it (the lists can't
/// say it) and it runs; `None` where the lists' workflow runs, which says
/// what the lists say.
pub fn changed_that_runs(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Option<Workflow> {
    let stored = values.workflow.as_ref()?;
    if from_lists_of(stored).is_none_or(|note| note.lossless) {
        return None;
    }
    if runs(values, hold_ms, platform, library).1 != Source::Stored {
        return None;
    }
    match Stored::read(stored) {
        Stored::Known(workflow) => Some(workflow),
        _ => None,
    }
}

/// [`end_steps`] in the workflow `kept` that a recording followed until
/// its end ([`super::Followed`]), as it was made then: the dictation's end
/// reads the steps of the workflow the run ended in, not one the settings
/// hold since (a change during the recording waits for rest).
pub fn end_steps_in(
    kept: &super::Kept,
    choice: &crate::end_keys::EndChoice,
    spoken: bool,
) -> Option<crate::end_steps::ExitSteps> {
    let (hold_ms, platform, library) = kept.made_with?;
    if !kept.runs || kept.made.origins.is_empty() {
        return None;
    }
    let stored = kept.values.workflow.as_ref()?;
    if from_lists_of(stored).is_none_or(|note| note.lossless) {
        return None;
    }
    changed_steps(
        &kept.made,
        &kept.values,
        choice,
        spoken,
        hold_ms,
        platform,
        library,
    )
}

/// Whether the end shortcut `id` ends a recording in the workflow `kept`
/// out of a circle where the spoken instruction is recorded (`spoken`), or
/// out of any other circle.
pub fn ends_out_of(kept: &super::Kept, id: &str, spoken: bool) -> bool {
    let key = crate::end_keys::EndChoice::Key(id.to_string());
    let phases = super::checks::phases_of(&kept.made.workflow);
    kept.made.workflow.exits.iter().any(|exit| {
        let phase = phases.get(&exit.from);
        let read = |end| super::edit::read_as(end, phase);
        match kept.made.origins.get(&exit.id) {
            Some(Origin::Ends(end)) => read(end) == read(&key) && read(end).1 == spoken,
            _ => false,
        }
    })
}

/// The steps of the exit of `made`, the stored workflow that runs, that
/// stands for `choice` and differs from the lists' ([`end_steps`]).
fn changed_steps(
    made: &Made,
    values: &ProfileValues,
    choice: &crate::end_keys::EndChoice,
    spoken: bool,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Option<crate::end_steps::ExitSteps> {
    let lists = from_lists(values, hold_ms, platform, library);
    let phases = super::checks::phases_of(&made.workflow);
    let listed_phases = super::checks::phases_of(&lists.workflow);
    // The end as it reads: an instruction shortcut's end always after its
    // spoken instruction, any other after one where `spoken` says so.
    let spoken = spoken || matches!(choice, crate::end_keys::EndChoice::Instruction(_));
    let read = super::edit::read_as(choice, spoken.then_some(&super::checks::Phase::Instruction));
    let stands_for = |exit: &super::model::Exit| match made.origins.get(&exit.id) {
        Some(Origin::Ends(end)) => super::edit::read_as(end, phases.get(&exit.from)) == read,
        _ => false,
    };
    let mut exits: Vec<_> = made
        .workflow
        .exits
        .iter()
        .filter(|exit| stands_for(exit))
        .collect();
    exits.sort_by_key(|exit| exit.from);
    // An exit differs where no exit of the lists for the same entry, out
    // of a circle of the same phase, takes the same steps (the lists'
    // numbers may be others').
    let origin = |exit: &super::model::Exit| made.origins.get(&exit.id);
    exits
        .into_iter()
        .find(|exit| {
            !lists.workflow.exits.iter().any(|listed| {
                lists.origins.get(&listed.id) == origin(exit)
                    && listed_phases.get(&listed.from) == phases.get(&exit.from)
                    && listed.steps == exit.steps
                    && listed.pieces == exit.pieces
            })
        })
        .map(|exit| crate::end_steps::ExitSteps {
            steps: super::edit::as_carried_out(&exit.steps).to_vec(),
            pieces: exit.pieces.clone(),
        })
}

/// The values of layer `id` (`default` or a profile's id), with the
/// workflow it holds ([`of_layer`]).
fn layer_values(settings: &AppSettings, id: &str) -> Result<ProfileValues, Refused> {
    let not_found = || Refused::new(format!("layer-not-found:{id}"));
    let mut values = if id == DEFAULT_PROFILE_ID {
        settings.default_values.clone().ok_or_else(not_found)?
    } else {
        settings
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .map(|profile| profile.values.clone())
            .ok_or_else(not_found)?
    };
    values.workflow = of_layer(settings, id).cloned();
    Ok(values)
}

/// What a change of a layer's workflow did ([`edit_layer`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    /// What to tell the person.
    pub told: Told,
    /// The change that undoes it; `None` where nothing changed.
    pub undo: Option<Edit>,
}

/// Changes layer `id`'s workflow by `edit` (W10), checked
/// ([`super::edit::apply`]), and stores it ([`store_edited`]); nothing
/// changes where it is refused. Called under `update_settings`' lock, so
/// every valid change is stored at once; `settings::update` then settles
/// every layer ([`settle`]) with the workflows kept beside the settings.
pub fn edit_layer(
    settings: &mut AppSettings,
    id: &str,
    edit: &Edit,
    platform: KeyPlatform,
) -> Result<Done, Refused> {
    let mut next = settings.clone();
    let put_back = match edit {
        Edit::Replace { entries, .. } => entries.as_slice(),
        _ => &[],
    };
    put_entries_back(&mut next, id, put_back)?;
    let values = layer_values(&next, id)?;
    let stored = values.workflow.clone();
    let stored = stored.map(|stored| check_names::moved_in(stored, values.word_list_llm_check));
    let workflow = match stored.as_ref().map(Stored::read) {
        Some(Stored::Known(workflow)) => body(&workflow),
        _ => return Err(Refused::new("not-editable")),
    };
    let making = Making::of(&next, platform);
    let lists = from_lists(&values, making.hold_ms, platform, making.library);
    let mut checks = CheckContext::new(platform, making.library);
    checks.never_post_processes =
        values.post_process_mode == crate::settings::PostProcessMode::Never;
    let edited = apply(
        &workflow,
        edit,
        &EditContext {
            checks,
            lists: &lists,
        },
    )?;
    keys_beside_layers(&next, id, &workflow, &edited.workflow)?;
    if edited.told == Told::Unchanged && put_back.is_empty() {
        return Ok(Done {
            told: Told::Unchanged,
            undo: None,
        });
    }
    let before = with_origins(&workflow, &lists).to_json();
    store_edited(&mut next, id, &edited.workflow, platform)?;
    let mut taken = taken_away(&values, &layer_values(&next, id)?);
    held_as(settings, id, &mut taken);
    *settings = next;
    Ok(Done {
        told: match edited.told {
            Told::Unchanged => Told::Changed,
            told => told,
        },
        undo: Some(Edit::Replace {
            workflow: before,
            entries: taken,
        }),
    })
}

/// The shortcuts beside a layer's workflow that a press of an exit's key
/// must never fire too: the whole app's (`app_keys`) and the layer's own
/// bindings, cancel among them; each by its binding id with its keys.
fn shortcuts_beside(settings: &AppSettings, values: &ProfileValues) -> Vec<(String, String)> {
    let mut beside: Vec<(String, String)> = settings
        .bindings
        .iter()
        .filter(|(id, _)| crate::app_keys::is_app_binding(id))
        .chain(
            values
                .bindings
                .iter()
                .filter(|(id, _)| !crate::app_keys::is_app_binding(id)),
        )
        .map(|(id, binding)| (id.clone(), binding.current_binding.trim().to_string()))
        .filter(|(_, keys)| !keys.is_empty())
        .collect();
    beside.sort();
    beside
}

/// Each exit of `workflow` whose key shares a press with one of `beside`
/// (`key_sides::same_press`): the shortcut's id, the exit's id and key.
fn on_keys_beside<'a>(
    workflow: &'a Workflow,
    beside: &'a [(String, String)],
) -> Vec<(&'a str, &'a str, &'a str)> {
    let mut found = Vec::new();
    for exit in &workflow.exits {
        if exit.on == super::model::On::Command {
            continue;
        }
        let Some(keys) = exit.keys.as_deref() else {
            continue;
        };
        if keys == super::model::OTHER_KEY {
            continue;
        }
        for (id, theirs) in beside {
            if crate::key_sides::same_press(theirs, keys) {
                found.push((id.as_str(), exit.id.as_str(), keys));
            }
        }
    }
    found
}

/// Refuses `changed` where one of its keys shares a press with a whole
/// app's shortcut or one of the layer's own bindings (cancel) that the
/// same exit of `before` didn't share a press with by the same keys: the
/// page checks every key it brings as a change of the lists checks it
/// (`profile_layers`, `start_keys::check_combination`), so one press never
/// fires a dictation's key and another shortcut together
/// (`key-of-shortcut:<binding id>:<exit>`, and `@<profile id>` after it
/// for a profile's own binding where `profile` names it). What an older
/// file already had stays as it is, but no other exit joins it there.
fn keys_beside(
    settings: &AppSettings,
    values: &ProfileValues,
    before: &Workflow,
    changed: &Workflow,
    profile: Option<&str>,
) -> Result<(), Refused> {
    let beside = shortcuts_beside(settings, values);
    let had = on_keys_beside(before, &beside);
    match on_keys_beside(changed, &beside)
        .into_iter()
        .find(|(id, exit, keys)| {
            !had.iter().any(|(had_id, had_exit, had_keys)| {
                had_id == id
                    && had_exit == exit
                    && crate::key_sides::identical_press(had_keys, keys)
            })
        }) {
        Some((id, exit, _)) => Err(Refused::new(match profile {
            Some(profile) if !crate::app_keys::is_app_binding(id) => {
                format!("key-of-shortcut:{id}:{exit}@{profile}")
            }
            _ => format!("key-of-shortcut:{id}:{exit}"),
        })),
        None => Ok(()),
    }
}

/// [`keys_beside`] for layer `id` and, where it is the defaults, for
/// every profile that follows their workflow ([`of_layer`]): a key the
/// defaults' workflow takes is one in each such profile too, beside its
/// own cancel.
fn keys_beside_layers(
    settings: &AppSettings,
    id: &str,
    before: &Workflow,
    changed: &Workflow,
) -> Result<(), Refused> {
    let values = layer_values(settings, id)?;
    keys_beside(settings, &values, before, changed, None)?;
    if id != DEFAULT_PROFILE_ID {
        return Ok(());
    }
    for profile in &settings.profiles {
        let follows = !(profile.own.contains(FIELD) && profile.values.workflow.is_some());
        if follows {
            keys_beside(
                settings,
                &profile.values,
                before,
                changed,
                Some(&profile.id),
            )?;
        }
    }
    Ok(())
}

/// The workflow layer `id` of `next` runs once [`settle`] brought it in
/// line, as far as the lists and notes tell without the system: a changed
/// workflow ([`lossless`] not) stays only where it still stands for its
/// layer's lists (they are unchanged since `before`, or noted as these),
/// else the lists make it anew and it holds nothing beyond them (`None`);
/// a profile whose lists no longer are its own and whose workflow so
/// stays no longer follows the defaults' workflow as it is then. A
/// profile that takes its own ends back so comes to follow a changed
/// workflow of the defaults, and its own bindings meet that one's keys;
/// a change of the defaults' lists or mode replaces their changed
/// workflow, and a profile's own changed one whose lists follow them, so
/// neither is checked any more.
fn settled_of_layer<'a>(
    before: &AppSettings,
    next: &'a AppSettings,
    id: &str,
) -> Option<&'a Value> {
    let stays = |stored: &'a Value, values: &ProfileValues, then: Option<&ProfileValues>| {
        if lossless(stored) {
            return Some(stored);
        }
        let lists_now = lists_checksum(values);
        let lists_unchanged = then.is_some_and(|then| lists_checksum(then) == lists_now);
        let noted_as_these = from_lists_of(stored).is_some_and(|note| note.lists == lists_now);
        (lists_unchanged || noted_as_these).then_some(stored)
    };
    let defaults = || {
        let values = next.default_values.as_ref()?;
        stays(
            values.workflow.as_ref()?,
            values,
            before.default_values.as_ref(),
        )
    };
    if id == DEFAULT_PROFILE_ID {
        return defaults();
    }
    let profile = next.profiles.iter().find(|profile| profile.id == id)?;
    let defaults_switch = next.default_values.as_ref()?.word_list_llm_check;
    let holds_own = lists_own(profile) || switch_own(profile, defaults_switch);
    let own = match &profile.values.workflow {
        Some(own) if profile.own.contains(FIELD) => own,
        // Lists of its own and no workflow noted yet (an import): it runs
        // the one made from them, which has no exit but its lists' own and
        // is settled afterwards, never the defaults' changed one.
        _ if holds_own => return None,
        _ => return defaults(),
    };
    let then = before
        .profiles
        .iter()
        .find(|profile| profile.id == id)
        .map(|profile| &profile.values);
    if holds_own {
        return stays(own, &profile.values, then);
    }
    match stays(own, &profile.values, then) {
        Some(own) if !lossless(own) => Some(own),
        _ => defaults(),
    }
}

/// Refuses a change of the settings from `before` to `next` that puts one
/// of a layer's own bindings (cancel) onto a key of the workflow it runs,
/// a changed one ([`lossless`] not), that it didn't share before: the way
/// back of [`keys_beside`], since a list's keys are checked against the
/// bindings by the lists' own checks, but a changed workflow may have keys
/// no list has (`conflict:workflow:<exit>@<layer>`, as `app_keys` names
/// one of the whole app's shortcuts on such a key). Called by every change
/// of the layers (`profile_layers::commit`).
pub fn bindings_beside_workflows(before: &AppSettings, next: &AppSettings) -> Result<(), String> {
    type Bindings = std::collections::HashMap<String, crate::settings::ShortcutBinding>;
    let layer_ids = std::iter::once(DEFAULT_PROFILE_ID.to_string())
        .chain(next.profiles.iter().map(|profile| profile.id.clone()));
    for id in layer_ids {
        let Some(stored) = settled_of_layer(before, next, &id) else {
            continue;
        };
        if lossless(stored) {
            continue;
        }
        let bindings_of = |settings: &AppSettings| {
            if id == DEFAULT_PROFILE_ID {
                settings
                    .default_values
                    .as_ref()
                    .map(|values| values.bindings.clone())
            } else {
                settings
                    .profiles
                    .iter()
                    .find(|profile| profile.id == id)
                    .map(|profile| profile.values.bindings.clone())
            }
        };
        let now = bindings_of(next);
        let then = bindings_of(before);
        let unchanged = |a: &Option<Bindings>, b: &Option<Bindings>| match (a, b) {
            (Some(a), Some(b)) => {
                a.len() == b.len()
                    && a.iter().all(|(key, binding)| {
                        b.get(key)
                            .is_some_and(|other| other.current_binding == binding.current_binding)
                    })
            }
            _ => false,
        };
        if unchanged(&now, &then) && of_layer(before, &id) == Some(stored) {
            continue;
        }
        let Ok(workflow) = Workflow::from_json(stored) else {
            continue;
        };
        let own = |bindings: Option<Bindings>| {
            let mut own: Vec<(String, String)> = bindings
                .unwrap_or_default()
                .into_iter()
                .filter(|(binding, _)| !crate::app_keys::is_app_binding(binding))
                .map(|(binding, shortcut)| (binding, shortcut.current_binding.trim().to_string()))
                .filter(|(_, keys)| !keys.is_empty())
                .collect();
            own.sort();
            own
        };
        let own_now = own(now);
        let own_then = own(then);
        let before_workflow =
            of_layer(before, &id).and_then(|value| Workflow::from_json(value).ok());
        let had = before_workflow
            .as_ref()
            .map(|workflow| on_keys_beside(workflow, &own_then))
            .unwrap_or_default();
        if let Some((_, exit, _)) =
            on_keys_beside(&workflow, &own_now)
                .into_iter()
                .find(|(binding, exit, keys)| {
                    !had.iter().any(|(had_binding, had_exit, had_keys)| {
                        had_binding == binding
                            && had_exit == exit
                            && crate::key_sides::identical_press(had_keys, keys)
                    })
                })
        {
            return Err(format!("conflict:workflow:{exit}@{id}"));
        }
    }
    Ok(())
}

/// The entries of the lists that `before` has and `after` lacks, by
/// their id, each with its place in `before`.
fn taken_away(before: &ProfileValues, after: &ProfileValues) -> Vec<ListEntry> {
    let (Ok(before), Ok(after)) = (serde_json::to_value(before), serde_json::to_value(after))
    else {
        return Vec::new();
    };
    let id_of = |entry: &Value| entry.get("id").and_then(Value::as_str).map(str::to_string);
    let mut taken = Vec::new();
    for list in LISTS {
        let now: Vec<Option<String>> = after[list]
            .as_array()
            .map(|entries| entries.iter().map(id_of).collect())
            .unwrap_or_default();
        for (index, entry) in before[list].as_array().into_iter().flatten().enumerate() {
            if !now.contains(&id_of(entry)) {
                taken.push(ListEntry {
                    list: list.to_string(),
                    index,
                    entry: entry.clone(),
                    followed: false,
                    off_in: Vec::new(),
                });
            }
        }
    }
    taken
}

/// Notes how the layers held each of `taken` before the change of layer
/// `id` (`settings` as they were): in a profile, whether it followed the
/// defaults' entry; in the defaults, the profiles that had it switched off.
fn held_as(settings: &AppSettings, id: &str, taken: &mut [ListEntry]) {
    let entry_id = |entry: &ListEntry| {
        entry
            .entry
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    if id == DEFAULT_PROFILE_ID {
        for entry in taken.iter_mut() {
            let Some(entry_id) = entry_id(entry) else {
                continue;
            };
            entry.off_in = settings
                .profiles
                .iter()
                .filter(|profile| {
                    profile
                        .own_entries
                        .get(&entry.list)
                        .is_some_and(|held| held.off.contains(&entry_id))
                })
                .map(|profile| profile.id.clone())
                .collect();
        }
        return;
    }
    let Some(profile) = settings.profiles.iter().find(|profile| profile.id == id) else {
        return;
    };
    let Ok(defaults) = serde_json::to_value(crate::profiles::default_values(settings)) else {
        return;
    };
    for entry in taken.iter_mut() {
        let Some(entry_id) = entry_id(entry) else {
            continue;
        };
        let in_defaults = defaults[entry.list.as_str()]
            .as_array()
            .is_some_and(|list| list.iter().any(|e| e.get("id") == entry.entry.get("id")));
        let own = profile
            .own_entries
            .get(&entry.list)
            .is_some_and(|held| held.own.contains(&entry_id));
        entry.followed = in_defaults && !own;
    }
}

/// Puts `entries` back into layer `id`'s lists, each at its place, through
/// the layers' own way of changing a list (`profile_layers::set_value`,
/// with its checks); an entry whose id the list has again stays out. Each
/// comes back held as it was ([`held_as`]): one a profile followed
/// follows the defaults again, and one the defaults get back stays
/// switched off in the profiles that had switched it off.
fn put_entries_back(
    settings: &mut AppSettings,
    id: &str,
    entries: &[ListEntry],
) -> Result<(), Refused> {
    if entries.is_empty() {
        return Ok(());
    }
    if entries
        .iter()
        .any(|entry| !LISTS.contains(&entry.list.as_str()))
    {
        return Err(Refused::new("entries-not-back:list"));
    }
    let scope = if id == DEFAULT_PROFILE_ID {
        crate::profile_layers::Scope::Defaults
    } else {
        crate::profile_layers::Scope::Profile { id: id.to_string() }
    };
    let values = serde_json::to_value(layer_values(settings, id)?)
        .map_err(|e| Refused::new(format!("unreadable:{e}")))?;
    for list in LISTS {
        let mut back: Vec<&ListEntry> = entries.iter().filter(|e| e.list == list).collect();
        if back.is_empty() {
            continue;
        }
        back.sort_by_key(|entry| entry.index);
        let mut now = values[list].as_array().cloned().unwrap_or_default();
        for entry in back {
            let id = entry.entry.get("id");
            if now.iter().any(|other| other.get("id") == id) {
                continue;
            }
            now.insert(entry.index.min(now.len()), entry.entry.clone());
        }
        crate::profile_layers::set_value(settings, &scope, list, Value::Array(now))
            .map_err(|reason| Refused::new(format!("entries-not-back:{reason}")))?;
    }
    let not_back = |reason: String| Refused::new(format!("entries-not-back:{reason}"));
    for entry in entries {
        let Some(entry_id) = entry.entry.get("id").and_then(Value::as_str) else {
            continue;
        };
        if entry.followed && id != DEFAULT_PROFILE_ID {
            crate::profile_layers::reset_entry(settings, id, &entry.list, entry_id)
                .map_err(not_back)?;
        }
        for profile in &entry.off_in {
            let has_it = settings.profiles.iter().any(|p| {
                &p.id == profile
                    && serde_json::to_value(&p.values).is_ok_and(|values| {
                        values[entry.list.as_str()].as_array().is_some_and(|list| {
                            list.iter().any(|e| e.get("id") == entry.entry.get("id"))
                        })
                    })
            });
            if has_it {
                crate::profile_layers::remove_entry(
                    settings,
                    &crate::profile_layers::Scope::Profile {
                        id: profile.clone(),
                    },
                    &entry.list,
                    entry_id,
                )
                .map_err(not_back)?;
            }
        }
    }
    Ok(())
}

/// Stores `workflow` as layer `id`'s, noted as made from the layer's
/// values: where the lists say all of it, as they make it (`lossless`);
/// where lists changed as the workflow was can say it (a key renamed, an
/// end or instruction shortcut removed), with those lists written along
/// (plan 2d), so an older app and the registration of the keys work with
/// them; else as it is, the lists staying at the last state they could
/// say, and a profile holding it as its own. Returns whether the lists say
/// all of it.
pub fn store_edited(
    settings: &mut AppSettings,
    id: &str,
    workflow: &Workflow,
    platform: KeyPlatform,
) -> Result<bool, Refused> {
    let making = Making::of(settings, platform);
    let values = layer_values(settings, id)?;
    let sha256 = making.checksum(&values);
    let made = from_lists(&values, making.hold_ms, platform, making.library);
    let lossless = if same_shape(workflow, &made.workflow) {
        put_layer(
            settings,
            id,
            stored_form(&made.workflow, &sha256, true),
            false,
        );
        true
    } else if let Some(next) = written_back(settings, id, workflow, &made, platform) {
        *settings = next;
        true
    } else {
        let sha256 = making.changed_checksum(&values);
        put_layer(settings, id, changed_form(workflow, &sha256, &values), true);
        false
    };
    // Not settled here: `settings::update` settles every layer once the
    // change is made, with the workflows kept beside the settings, so a
    // changed workflow of another layer that this change replaces (the
    // defaults' lists a profile is coupled to) stays restorable.
    Ok(lossless)
}

/// Puts `stored` into layer `id`; a profile holds it as its own where
/// `own` (else [`settle`] decides by its lists).
fn put_layer(settings: &mut AppSettings, id: &str, stored: Value, own: bool) {
    if id == DEFAULT_PROFILE_ID {
        if let Some(defaults) = settings.default_values.as_mut() {
            defaults.workflow = Some(stored);
        }
    } else if let Some(profile) = settings.profiles.iter_mut().find(|p| p.id == id) {
        profile.values.workflow = Some(stored);
        if own {
            profile.own.insert(FIELD.to_string());
        }
    }
}

/// Whether `a` and `b` are one workflow, whatever their exits and circles
/// are called and in whichever order they come, and however their keys
/// are written ([`canonical`]).
fn same_shape(a: &Workflow, b: &Workflow) -> bool {
    a.hold_ms == b.hold_ms && a.defaults == b.defaults && canonical(a) == canonical(b)
}

/// A key written one way: its parts in lower case, sorted.
fn key_form(keys: &Option<String>) -> String {
    let mut parts: Vec<String> = keys
        .as_deref()
        .unwrap_or_default()
        .split('+')
        .map(|part| part.trim().to_lowercase())
        .collect();
    parts.sort();
    parts.join("+")
}

/// `workflow`'s exits from rest on, each circle numbered in the order a
/// walk from rest finds it, each circle's exits in the order of their
/// event, key, steps and rules: the same for two workflows that differ in
/// names and order only.
fn canonical(workflow: &Workflow) -> Vec<(usize, String, String, usize)> {
    let mut numbers: BTreeMap<u32, usize> = BTreeMap::from([(super::model::REST, 0)]);
    let mut queue = std::collections::VecDeque::from([super::model::REST]);
    let mut out = Vec::new();
    while let Some(circle) = queue.pop_front() {
        let mut exits: Vec<(String, String, String, u32)> = workflow
            .exits_from(circle)
            .map(|exit| {
                let rest = serde_json::json!([exit.steps, exit.pieces, exit.ms]).to_string();
                (
                    exit.on.name().to_string(),
                    key_form(&exit.keys),
                    rest,
                    exit.to,
                )
            })
            .collect();
        exits.sort();
        for (on, keys, rest, to) in exits {
            let next = numbers.len();
            let to = *numbers.entry(to).or_insert_with(|| {
                queue.push_back(to);
                next
            });
            out.push((numbers[&circle], format!("{on} {keys}"), rest, to));
        }
    }
    out
}

/// Settings whose lists of layer `id` say all of `workflow`, changed from
/// the lists that made `made` as the workflow was: each combination an
/// exit of the lists now has another of, renamed in every entry, and each
/// end or instruction shortcut whose exits are all gone removed, through
/// the layers' own way of changing a list (`profile_layers::set_value`,
/// with its checks); `None` where that doesn't make `workflow`.
fn written_back(
    settings: &AppSettings,
    id: &str,
    workflow: &Workflow,
    made: &Made,
    platform: KeyPlatform,
) -> Option<AppSettings> {
    // Exits are paired by their id where it stands for the same entry in
    // both (the workflow's ids may be another numbering's).
    let origins = origins_of(workflow, made);
    let mut renames: Vec<(String, String)> = Vec::new();
    for exit in &made.workflow.exits {
        if exit.on == super::model::On::Command {
            continue;
        }
        let now = workflow.exits.iter().find(|other| {
            other.id == exit.id && origins.get(&other.id) == made.origins.get(&exit.id)
        });
        if let (Some(old), Some(new)) = (&exit.keys, now.and_then(|now| now.keys.as_ref())) {
            if !crate::key_sides::identical_press(old, new)
                && !renames
                    .iter()
                    .any(|(from, _)| crate::key_sides::identical_press(from, old))
            {
                renames.push((old.clone(), new.clone()));
            }
        }
    }
    let still = |origin: &Origin| origins.values().any(|other| other == origin);
    let mut removed: Vec<String> = Vec::new();
    for origin in made.origins.values() {
        let entry = match origin {
            Origin::Ends(crate::end_keys::EndChoice::Key(id)) => id,
            Origin::Instructs { id } => id,
            _ => continue,
        };
        if !still(origin) && !removed.contains(entry) {
            removed.push(entry.clone());
        }
    }
    if renames.is_empty() && removed.is_empty() {
        return None;
    }
    let scope = if id == DEFAULT_PROFILE_ID {
        crate::profile_layers::Scope::Defaults
    } else {
        crate::profile_layers::Scope::Profile { id: id.to_string() }
    };
    let mut next = settings.clone();
    let values = serde_json::to_value(layer_values(&next, id).ok()?).ok()?;
    for list in LISTS {
        let Some(entries) = values.get(list).and_then(Value::as_array) else {
            continue;
        };
        let mut changed = false;
        let mut now: Vec<Value> = Vec::new();
        for entry in entries {
            let entry_id = entry.get("id").and_then(Value::as_str).unwrap_or_default();
            if (list == "end_keys" || list == "instruction_keys")
                && removed.iter().any(|gone| gone == entry_id)
            {
                changed = true;
                continue;
            }
            let mut entry = entry.clone();
            let shortcut = entry
                .get("shortcut")
                .and_then(Value::as_str)
                .map(str::to_string);
            if let Some(shortcut) = shortcut {
                if let Some((_, to)) = renames
                    .iter()
                    .find(|(from, _)| crate::key_sides::identical_press(from, &shortcut))
                {
                    entry["shortcut"] = Value::String(to.clone());
                    changed = true;
                }
            }
            now.push(entry);
        }
        if changed {
            crate::profile_layers::set_value(&mut next, &scope, list, Value::Array(now)).ok()?;
        }
    }
    let making = Making::of(&next, platform);
    let values = layer_values(&next, id).ok()?;
    let sha256 = making.checksum(&values);
    let made = from_lists(&values, making.hold_ms, platform, making.library);
    if !same_shape(workflow, &made.workflow) {
        return None;
    }
    put_layer(
        &mut next,
        id,
        stored_form(&made.workflow, &sha256, true),
        false,
    );
    Some(next)
}

/// `settings` as the window may see them: without the workflow, which it
/// knows only through the page "Workflow" (`get_workflow_view`), and
/// without `workflow` among a profile's own values, which it would count.
pub fn for_window(settings: &mut AppSettings) {
    settings.workflow = None;
    if let Some(defaults) = settings.default_values.as_mut() {
        defaults.workflow = None;
    }
    for profile in settings.profiles.iter_mut() {
        profile_for_window(profile);
    }
}

/// The profile fields the window sees (`profile_layers::fields`): without
/// the workflow, which it knows only through the page "Workflow".
pub fn window_fields() -> Vec<crate::profile_layers::ProfileField> {
    crate::profile_layers::fields()
        .into_iter()
        .filter(|field| field.name != FIELD)
        .collect()
}

/// A profile as the window may see it ([`for_window`]).
pub fn profile_for_window(profile: &mut Profile) {
    profile.values.workflow = None;
    profile.own.remove(FIELD);
}

pub mod check_names;
mod start_over;
mod template;
pub use start_over::start_over;
pub use template::{apply_template, undo_template, TemplateUndo};

#[cfg(test)]
mod tests;

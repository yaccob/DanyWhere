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
//!   the system is another) is made anew from the lists ([`settle`]), and
//!   one a person changed is kept to restore. One a person changed whose note
//!   is missing or doesn't read stays and is noted anew ([`stands`]); a value
//!   that doesn't read is kept beside the settings, and its layer goes on as
//!   one that came without a workflow (below). Where only the hold time, the library
//!   or the system is another, one a person changed stays, noted anew
//!   ([`beside_lists_of`]): back there it is byte for byte what it was. A
//!   change of the lists made here never makes it anew: what they say
//!   otherwise goes into it ([`keep_changed`], [`told_by_lists`]), and a
//!   change that can't be said in it isn't made ([`refusal`]).
//! - A change ([`edit_layer`], [`super::edit`]) is checked, then stored at
//!   once ([`store_edited`]): where the lists, changed as the workflow was
//!   (a key renamed, an end or instruction shortcut removed), say all of
//!   it, they are written along and the workflow is theirs; else it is
//!   stored as it is, not lossless, a profile holding it as its own, and
//!   the lists stay at the last state they could say (plan 2d). In a
//!   profile whose lists follow the defaults' it is stored so too where the
//!   lists say all of it ([`put_as_lists_say`]): what a person set there
//!   stays, whatever the defaults' workflow is or becomes.
//! - A profile holds its own workflow where it holds an own or switched-off
//!   entry of one of the four lists, its own post-processing mode or
//!   another switch of the names' check than the defaults'
//!   ([`keep_own`] keeps it once a change of theirs leaves none of it), and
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
//!   app wrote the file, or what stood there doesn't read) gets the kept one
//!   back where the checksums match; else the lists apply, and where the kept
//!   one said something else it can be brought back.
//! - The state before each change of a layer's workflow is kept there too,
//!   with its lists and the time ([`note_changes`]), and the page brings
//!   the newest back ([`previous`](previous()), [`restore`]).
//!
//! What runs is the stored workflow ([`runs`]): one the lists say all of
//! where it is what they make, one they can't say wherever it notes what its
//! exits stand for; else the lists' workflow runs, and the log says why. A box
//! that can't run as it stands, since it has a step this version doesn't know or
//! starts, cuts or ends a recording and stands for nothing, doesn't
//! ([`super::edit::named`]), and every other one does.
//!
//! A workflow of an older file is completed as it is read
//! ([`super::complete`]): here ([`completed`], [`edit_layer`]) and where it is
//! asked what runs ([`runs`]). A read never writes it back so; the next
//! change a person makes stores it complete, and its undo the older one.
//! Only where the run by the rules decides (`complete::switched_on`).
//!
//! The starting picture ([`start_over`]) is the defaults' in a profile and
//! the factory's in the defaults.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::checks::CheckContext;
use super::complete::changing::puts_back;
use super::complete::{anew, whole};
use super::edit::{
    bare, keep_origins_of_its_exits, noted_origins, origins_of, with_origins, Edit, EditContext,
    Edited, ListEntry, Refused, Told,
};
use super::from_lists::{from_lists, Made, Origin};
use super::model::{Extra, Stored, Workflow};
use super::numbers::{drawn, is_factory_of_before, same_but_for_numbers};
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
    let mut stored = workflow.to_json();
    note_changed(&mut stored, sha256, values);
    stored
}

/// Notes `stored` as [`changed_form`] does, whatever it noted before.
fn note_changed(stored: &mut Value, sha256: &str, values: &ProfileValues) {
    let note = FromLists {
        sha256: sha256.to_string(),
        lossless: false,
        lists: lists_checksum(values),
        names_check: Some(values.word_list_llm_check),
        extra: Extra::new(),
    };
    if let Some(stored) = stored.as_object_mut() {
        let note = serde_json::to_value(note).unwrap_or(Value::Null);
        stored.insert(FROM_LISTS.to_string(), note);
    }
}

/// Whether `stored`, a workflow a person changed, was changed beside the
/// lists and the mode of `values`, whatever the hold time, the system and
/// the keyboard library are now. One that notes no lists (a build before
/// [`FromLists::lists`] stored it) is known by its checksum, tried with
/// every system and library, at the hold time `hold_ms` only.
fn beside_lists_of(stored: &Value, values: &ProfileValues, hold_ms: u64) -> bool {
    let Some(note) = from_lists_of(stored).filter(|note| !note.lossless) else {
        return false;
    };
    if !note.lists.is_empty() && note.lists == lists_checksum(values) {
        return true;
    }
    let systems = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];
    let libraries = [
        KeyboardImplementation::HandyKeys,
        KeyboardImplementation::Tauri,
        KeyboardImplementation::None,
    ];
    systems.into_iter().any(|system| {
        libraries
            .into_iter()
            .any(|library| note.sha256 == changed_checksum(values, hold_ms, system, library))
    })
}

/// `stored`, a workflow a person changed beside the lists of `values`
/// ([`beside_lists_of`]), noted as made from values of `sha256`, where the
/// hold time, the system or the keyboard library changed; one without a note
/// that reads is noted as changed beside them now. `None` otherwise.
fn renoted(stored: &Value, values: &ProfileValues, hold_ms: u64, sha256: &str) -> Option<Value> {
    let noted = from_lists_of(stored).is_some();
    if noted && !beside_lists_of(stored, values, hold_ms) {
        return None;
    }
    if !matches!(Stored::read(stored), Stored::Known(_)) {
        return None;
    }
    let mut stored = stored.clone();
    if !noted {
        note_changed(&mut stored, sha256, values);
        return Some(stored);
    }
    let note = stored.get_mut(FROM_LISTS)?.as_object_mut()?;
    note.insert("sha256".to_string(), Value::String(sha256.to_string()));
    Some(stored)
}

/// Every key `exit` names, as its file has it.
fn keys_in_file(exit: &mut Value) -> impl Iterator<Item = &mut Value> {
    let fields = exit.as_object_mut().into_iter().flatten();
    let named = fields.filter(|(field, _)| matches!(field.as_str(), "keys" | "more_keys"));
    named.flat_map(|(_, keys)| match keys {
        Value::Array(keys) => keys.iter_mut(),
        one => std::slice::from_mut(one).iter_mut(),
    })
}

/// `stored`, a workflow a person changed, with its exits' keys renamed by
/// `rename`: the same keys under other names. `lists`: the values of its
/// layer before and after the same renaming, where that changed them; one
/// changed beside those lists is noted beside them now, so that [`settle`]
/// keeps it. One the lists say all of they make anew, and find each circle by
/// the keys that lead there, by their new names. `None` where nothing changes.
pub(crate) fn with_renamed_keys(
    stored: &Value,
    lists: Option<(&ProfileValues, &ProfileValues)>,
    (hold_ms, platform, library): (u64, KeyPlatform, KeyboardImplementation),
    rename: &dyn Fn(&str) -> Option<String>,
) -> Option<Value> {
    let (mut now, mut renames) = (stored.clone(), false);
    let exits = now.get_mut("exits").and_then(Value::as_array_mut);
    for keys in exits.into_iter().flatten().flat_map(keys_in_file) {
        if let Some(to) = keys.as_str().and_then(rename) {
            *keys = Value::String(to);
            renames = true;
        }
    }
    let beside = |before| !lossless(stored) && beside_lists_of(stored, before, hold_ms);
    let noted = lists.filter(|(before, _)| beside(before));
    if !renames && noted.is_none() {
        return None;
    }
    if renames {
        keep_numbers(stored, &mut now);
    }
    if let Some((_, after)) = noted {
        let note = now.get_mut(FROM_LISTS)?.as_object_mut()?;
        let sha256 = changed_checksum(after, hold_ms, platform, library);
        note.insert("sha256".to_string(), Value::String(sha256));
        note.insert("lists".to_string(), Value::String(lists_checksum(after)));
    }
    Some(now)
}

/// Leaves the states of `now`, `was` with its keys under other names, the
/// numbers the picture showed them by ([`drawn::keep_seen`]).
fn keep_numbers(was: &Value, now: &mut Value) {
    let (Ok(was), Ok(renamed)) = (Workflow::from_json(was), Workflow::from_json(now)) else {
        return;
    };
    let mut shown = whole(&renamed);
    drawn::keep_seen(&whole(&was), &mut shown);
    let Some(fields) = now.as_object_mut() else {
        return;
    };
    match shown.extra.remove(drawn::DRAWN) {
        Some(note) => fields.insert(drawn::DRAWN.to_string(), note),
        None => fields.remove(drawn::DRAWN),
    };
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

/// Whether `stored` is the workflow of a layer with `values` here: the one that
/// stays in the file ([`settle`]) and runs ([`runs`]); else the lists make one.
/// It is unless a note that reads says that it was made from other values.
fn stands(
    stored: &Value,
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> bool {
    match from_lists_of(stored) {
        None => true,
        Some(note) if note.lossless => note.sha256 == checksum(values, hold_ms, platform, library),
        Some(_) => beside_lists_of(stored, values, hold_ms),
    }
}

/// `stored` noted as made from no layer's values here and not lossless,
/// so that [`settle`] replaces it with the lists' and keeps it to restore
/// ([`couple`]).
fn made_from_nothing_here(mut stored: Value) -> Value {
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
    /// be brought back ([`previous`](previous()), [`restore`]).
    #[serde(
        default,
        deserialize_with = "previous::readable_one",
        skip_serializing_if = "Option::is_none"
    )]
    pub earlier: Option<Earlier>,
    /// The workflows replaced before `earlier`, newest first, at most
    /// [`OLDER_KEPT`]: a replacement never takes one that is kept to
    /// restore.
    #[serde(
        default,
        deserialize_with = "previous::readable",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub older: Vec<Earlier>,
    /// The layer's states before its last changes, newest first
    /// ([`note_changes`]).
    #[serde(
        default,
        deserialize_with = "previous::readable",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub before: Vec<StateBefore>,
    /// Whose `workflow` is ([`whose`]).
    #[serde(
        default,
        deserialize_with = "previous::readable_one",
        skip_serializing_if = "Option::is_none"
    )]
    pub whose_now: Option<WhoseNow>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// How many workflows replaced before the newest one a layer keeps.
pub const OLDER_KEPT: usize = 4;

/// A workflow the lists replaced.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Earlier {
    pub workflow: Value,
    /// When the lists replaced it, in milliseconds since the epoch; `None`
    /// where an older version kept it.
    #[serde(default)]
    pub at_ms: Option<i64>,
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

/// The keyboard library the workflows of `settings` are stored for, and the
/// page draws and changes them with: the one in use; with Keyboard
/// Implementation on None, whose lists make the commands from outside
/// alone, the system's factory one. A command changed there then changes a
/// workflow with the person's keys, which are all there once a library is
/// chosen again.
pub fn library_stored_for(settings: &AppSettings, platform: KeyPlatform) -> KeyboardImplementation {
    match settings.keyboard_implementation {
        KeyboardImplementation::None => KeyboardImplementation::factory_on(platform),
        library => library,
    }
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
            library: library_stored_for(settings, platform),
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
        let made = lists_make(values, self.hold_ms, self.platform, self.library);
        let made = self.in_file_form(&made, sha256);
        self.made
            .borrow_mut()
            .insert(sha256.to_string(), made.clone());
        made
    }

    /// `made` in its file form, noted as what the lists of `sha256` make.
    fn in_file_form(&self, made: &Made, sha256: &str) -> Value {
        self.json
            .write(&with_note(&made.workflow, sha256, true))
            .unwrap_or(Value::Null)
    }

    /// What the lists of `values` make after the stored workflow `was`
    /// ([`lists_make_after`]).
    fn made_after(&self, values: &ProfileValues, was: Option<&Value>) -> Made {
        let was = was.and_then(|was| Workflow::from_json_through(self.json, was).ok());
        let (platform, library) = (self.platform, self.library);
        lists_make_after(values, self.hold_ms, platform, library, was.as_ref())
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
/// Which numbers its circles have is no part of that comparison
/// ([`super::numbers`]).
/// It runs only where `compare_lossless`: a read of the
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
    // The factory's, in the numbers it had before: those of its picture now.
    if lossless(&found) && is_factory_of_before(&found) {
        return None;
    }
    if compare_lossless && lossless(&found) {
        let made = making.made(values, &making.checksum(values));
        let same = matches!(
            (
                Workflow::from_json_through(making.json, &found),
                Workflow::from_json_through(making.json, &made),
            ),
            (Ok(found), Ok(made)) if same_but_for_numbers(&whole(&body(&found)), &whole(&body(&made)))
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
        Some(stored) => {
            let (hold_ms, sha256) = (making.hold_ms, making.changed_checksum(values));
            stands(stored, values, hold_ms, making.platform, making.library).then(|| {
                renoted(stored, values, hold_ms, &sha256).unwrap_or_else(|| stored.clone())
            })
        }
        None => kept
            .filter(|kept| made_from(&kept.workflow, &kept.sha256) && is_theirs(&kept.workflow))
            .map(|kept| {
                check_names::after_an_older_app(kept.workflow.clone(), values.word_list_llm_check)
            }),
    }
}

/// The workflow the lists make for a layer that holds no current one, and
/// what it replaced where that said something the lists don't: a
/// workflow the lists couldn't say or one of a newer form; for a layer that
/// came without one that reads, the one `kept` keeps, where it is such. One
/// the old lists said all of is what they said: the lists as they are now
/// replace it, as a change of them here does. Its circles keep the numbers
/// they had in the workflow before, `followed` for a profile that followed
/// the defaults' until now ([`lists_make_after`]).
fn made_anew(
    making: &Making<impl JsonConversion>,
    values: &ProfileValues,
    kept: Option<&KeptLayer>,
    followed: Option<&Value>,
) -> Layer {
    let sha256 = making.checksum(values);
    // The one before it: the layer's own, else the one it had when an older
    // app dropped it, or the defaults' it followed until now.
    let left = kept
        .map(|kept| &kept.workflow)
        .filter(|left| !left.is_null());
    let was = values.workflow.as_ref().or(left).or(followed);
    // One that comes back has the numbers it had, also those of the states
    // the one in between was without.
    let back = kept.and_then(|kept| {
        let made = making.made_after(values, None).workflow;
        let mut before = kept.before.iter().filter_map(|state| {
            let stored = previous::read_state(&state.state)?.workflow?;
            let workflow = Workflow::from_json_through(making.json, &stored).ok()?;
            Some((stored, whole(&bare(&workflow))))
        });
        before.find(|(_, before)| same_but_for_numbers(before, &made))
    });
    let was = back.as_ref().map(|(stored, _)| stored).or(was);
    let workflow = match was {
        Some(_) => making.in_file_form(&making.made_after(values, was), &sha256),
        None => making.made(values, &sha256),
    };
    let same = |other: &Value| match (
        Workflow::from_json_through(making.json, other),
        Workflow::from_json_through(making.json, &workflow),
    ) {
        (Ok(other), Ok(made)) => same_but_for_numbers(&whole(&bare(&other)), &whole(&bare(&made))),
        _ => false,
    };
    let says_more = |stored: &Value| {
        !matches!(Stored::read_through(making.json, stored), Stored::Known(_)) || !lossless(stored)
    };
    let earlier = match &values.workflow {
        Some(stored) => Some(stored),
        // Null for a profile that followed the defaults'.
        None => kept
            .map(|kept| &kept.workflow)
            .filter(|workflow| !workflow.is_null()),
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
/// settings that hold several (review of W9, 2026-12-20). One the lists
/// don't say all of leaves a note that says only so, since a profile's
/// lists stay as they are read beside it (`profile_layers::own_keys`).
/// [`settle`] alone decides about them, after they are put back.
#[derive(Debug, Default)]
pub struct Aside {
    flat: Option<Value>,
    defaults: Option<Value>,
    profiles: Vec<(String, Value)>,
}

impl Aside {
    /// Takes every `workflow` out of `stored` (the settings as JSON),
    /// leaving null in its place, so that a key that was there still is, or
    /// the note that the lists don't say all of it.
    pub fn take(stored: &mut Value) -> Self {
        fn take_from(values: Option<&mut Value>) -> Option<Value> {
            let slot = values?.as_object_mut()?.get_mut(FIELD)?;
            let left = match slot.is_null() || lossless(slot) {
                true => Value::Null,
                false => Aside::beside_lists(),
            };
            Some(std::mem::replace(slot, left)).filter(|value| !value.is_null())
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

    /// What [`take`](Self::take) leaves of a workflow a person changed.
    fn beside_lists() -> Value {
        serde_json::json!({ FROM_LISTS: { "lossless": false } })
    }

    /// Puts what [`take`](Self::take) took back into `settings`, each
    /// profile's by its id; what a profile gone since held goes with it.
    pub fn put_back(self, settings: &mut AppSettings) {
        let note = Self::beside_lists();
        let layers = settings.profiles.iter_mut().map(|p| &mut p.values);
        let layers = layers.chain(settings.default_values.as_mut());
        let slots = layers.map(|values| &mut values.workflow);
        for slot in slots.chain([&mut settings.workflow]) {
            slot.take_if(|left| *left == note);
        }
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
/// Either is complete ([`completed`]).
pub fn followed(settings: &AppSettings, values: ProfileValues) -> ProfileValues {
    let mut values = followed_as_stored(settings, values);
    values.workflow = values.workflow.map(completed);
    values
}

/// [`followed`] with the workflow as the settings hold it, for what writes
/// them.
pub(crate) fn followed_as_stored(
    settings: &AppSettings,
    mut values: ProfileValues,
) -> ProfileValues {
    if values.workflow.is_none() {
        values.workflow = settings
            .default_values
            .as_ref()
            .and_then(|defaults| defaults.workflow.clone());
    }
    values
}

/// Whether layer `id` of `settings` has a workflow of its own: the defaults
/// always, a profile where it doesn't follow theirs, also where the two are
/// the same today.
pub fn holds_own(settings: &AppSettings, id: &str) -> bool {
    id == DEFAULT_PROFILE_ID
        || settings.profiles.iter().any(|profile| {
            profile.id == id && profile.own.contains(FIELD) && profile.values.workflow.is_some()
        })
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
    let unread = taken_unread(json, settings);
    let kept_layer = |id: &str| kept.and_then(|kept| kept.layers.get(id));
    let mut layers: BTreeMap<String, Layer> = BTreeMap::new();
    let mut changed = !unread.is_empty();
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
        let then = defaults.word_list_llm_check;
        if switch != then {
            changed = true;
            let own = check_names::own_by_the_switch(settings, then);
            check_names::set_switch(settings, DEFAULT_PROFILE_ID, switch);
            for id in own {
                keep_own(settings, &id, &making);
            }
        }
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
            None => made_anew(&making, defaults, kept_default, None),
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
                None => {
                    let followed = followed_until_now.as_ref();
                    made_anew(&making, &profile.values, kept, followed)
                }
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
        kept: kept_now(kept, layers, unread),
    }
}

/// Takes every layer's workflow that doesn't read out of `settings`, each with
/// its layer's id: [`settle`] then finds the layer as one that came without a
/// workflow, and keeps what stood there beside the settings ([`kept_now`]).
fn taken_unread(json: impl JsonConversion, settings: &mut AppSettings) -> Vec<(String, Value)> {
    let Some(defaults) = settings.default_values.as_mut() else {
        return Vec::new();
    };
    let profiles = settings.profiles.iter_mut();
    let profiles = profiles.map(|profile| (profile.id.as_str(), &mut profile.values));
    let layers = std::iter::once((DEFAULT_PROFILE_ID, defaults)).chain(profiles);
    let unread = layers.filter_map(|(id, values)| {
        let stored = values.workflow.take_if(|stored| {
            let read = Stored::read_through(json, stored);
            matches!(read, Stored::Unreadable { .. })
        })?;
        log::warn!("The workflow of layer {id} doesn't read");
        Some((id.to_string(), stored))
    });
    unread.collect()
}

/// The workflows to keep after [`settle`]: each layer's that holds its
/// own, with what it replaced and what of `unread` stood there, or what was
/// restorable before until it is replaced; a profile that follows the
/// defaults' keeps nothing but what it replaced (its `workflow` null), since
/// there is nothing of its own to bring back.
fn kept_now(
    kept: Option<&Kept>,
    layers: BTreeMap<String, Layer>,
    unread: Vec<(String, Value)>,
) -> Kept {
    let mut now = Kept {
        format: KEPT_FORMAT,
        layers: BTreeMap::new(),
        extra: kept.map(|kept| kept.extra.clone()).unwrap_or_default(),
    };
    for (id, layer) in layers {
        let before = kept.and_then(|kept| kept.layers.get(&id));
        let unread = unread.iter().filter(|(of, _)| *of == id);
        let unread = unread.map(|(_, stored)| stored.clone());
        let replaced: Vec<Value> = unread.chain(layer.earlier).collect();
        if layer.workflow.is_none()
            && replaced.is_empty()
            && before
                .is_none_or(|b| b.earlier.is_none() && b.older.is_empty() && b.before.is_empty())
        {
            continue;
        }
        let mut older = before.map(|b| b.older.clone()).unwrap_or_default();
        let mut earlier = before.and_then(|before| before.earlier.clone());
        for workflow in replaced {
            log::info!("The workflow of layer {id} is another one now; the one before is kept");
            // The one kept before stays restorable behind it.
            if let Some(previous) = earlier.filter(|previous| previous.workflow != workflow) {
                older.insert(0, previous);
            }
            older.retain(|kept| kept.workflow != workflow);
            before.inspect(|before| previous::keep_few_older(&mut older, &before.before));
            earlier = Some(Earlier {
                workflow,
                at_ms: Some(chrono::Utc::now().timestamp_millis()),
                extra: Extra::new(),
            });
        }
        let workflow = layer.workflow.unwrap_or(Value::Null);
        now.layers.insert(
            id,
            KeptLayer {
                whose_now: before.and_then(|before| whose::still(before, &workflow)),
                workflow,
                sha256: layer.sha256,
                earlier,
                older,
                before: before
                    .map(|before| before.before.clone())
                    .unwrap_or_default(),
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
            let restorable =
                layer.earlier.is_some() || !layer.older.is_empty() || !layer.before.is_empty();
            if !now.layers.contains_key(id) && (said_more || restorable) {
                now.layers.insert(id.clone(), layer.clone());
            }
        }
    }
    now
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

/// How a workflow is changed.
type Apply = fn(&Workflow, &Edit, &EditContext) -> Result<Edited, Refused>;

/// [`edit_layer`] for a person's change on the page "Workflow": the box they
/// changed and nothing beside it ([`super::change::apply`]).
pub fn change_layer(
    settings: &mut AppSettings,
    id: &str,
    edit: &Edit,
    platform: KeyPlatform,
) -> Result<Done, Refused> {
    layer_changed_by(super::change::apply, settings, id, edit, platform)
}

/// Changes layer `id`'s workflow by `edit` as a template does, which builds
/// what it adds ([`built`]), and stores it ([`store_edited`]); nothing changes
/// where it is refused. Called under `update_settings`' lock, so every valid
/// change is stored at once; `settings::update` then settles every layer
/// ([`settle`]) with the workflows kept beside the settings.
///
/// A change in a profile makes the workflow its own; only its undo couples
/// again what the change took from the defaults ([`theirs_again`]).
pub fn edit_layer(
    settings: &mut AppSettings,
    id: &str,
    edit: &Edit,
    platform: KeyPlatform,
) -> Result<Done, Refused> {
    layer_changed_by(built, settings, id, edit, platform)
}

/// [`super::change::apply`], with the release of each key that a new end leaves
/// down at rest ([`anew`]). An undo brings a whole workflow back.
fn built(workflow: &Workflow, edit: &Edit, context: &EditContext) -> Result<Edited, Refused> {
    let mut edited = super::change::apply(workflow, edit, context)?;
    if edited.told != Told::Unchanged && !puts_back(edit) {
        edited.workflow = anew(&edited.workflow);
        keep_origins_of_its_exits(&mut edited.workflow);
    }
    Ok(edited)
}

/// [`edit_layer`], with the change made by `apply`.
fn layer_changed_by(
    apply: Apply,
    settings: &mut AppSettings,
    id: &str,
    edit: &Edit,
    platform: KeyPlatform,
) -> Result<Done, Refused> {
    let mut next = settings.clone();
    let nothing_noted = NotedInProfiles::new();
    let (entries, followed, noted) = match edit {
        Edit::Replace {
            entries,
            follows,
            noted,
            ..
        } => (entries.as_slice(), *follows, noted),
        _ => (&[][..], false, &nothing_noted),
    };
    put_entries_back(&mut next, id, entries)?;
    let theirs = followed.then(|| theirs_again(&next, id)).flatten();
    let edit = theirs.as_ref().unwrap_or(edit);
    let values = layer_values(&next, id)?;
    let stored = values.workflow.clone();
    let stored = stored.map(|stored| check_names::moved_in(stored, values.word_list_llm_check));
    // As the file has it, for the undo; the change is made to the complete one.
    let as_stored = match stored.as_ref().map(Stored::read) {
        Some(Stored::Known(workflow)) => workflow,
        _ => return Err(Refused::new("not-editable")),
    };
    let workflow = whole(&body(&as_stored));
    let making = Making::of(&next, platform);
    let lists = lists_beside(
        values.workflow.as_ref(),
        &values,
        making.hold_ms,
        platform,
        making.library,
    );
    let mut checks = CheckContext::new(platform, making.library);
    checks.never_post_processes =
        values.post_process_mode == crate::settings::PostProcessMode::Never;
    // A whole workflow put back, by an undo, is read by the lists it was
    // changed with; the one there now may be read by others.
    let put_back = match edit {
        Edit::Replace { workflow, .. } => Some(workflow),
        _ => None,
    };
    let put_back_by = put_back
        .and_then(|workflow| Workflow::from_json(workflow).ok())
        .filter(|workflow| noted_origins(workflow).is_some())
        .map(|workflow| {
            lists_read_by(
                &body(&workflow),
                &values,
                making.hold_ms,
                platform,
                making.library,
            )
        });
    let edited = apply(
        &workflow,
        edit,
        &EditContext {
            checks,
            lists: put_back_by.as_ref().unwrap_or(&lists),
        },
    )?;
    keys_beside_layers(&next, id, &workflow, &edited.workflow)?;
    if edited.told == Told::Unchanged && entries.is_empty() && theirs.is_none() {
        return Ok(Done {
            told: Told::Unchanged,
            undo: None,
        });
    }
    let before = with_origins(&as_stored, &lists).to_json();
    match next.profiles.iter_mut().find(|profile| profile.id == id) {
        // Its own goes as the lists' replacing it does (`couple`): a copy of
        // the defaults' would stay as it is once theirs changes.
        Some(profile) if theirs.is_some() => couple(profile),
        _ => {
            store_edited(&mut next, id, &edited.workflow, put_back, platform)?;
        }
    }
    let follows = !holds_own(settings, id);
    let mut taken = taken_away(&values, &layer_values(&next, id)?);
    held_as(settings, id, &mut taken);
    if id == DEFAULT_PROFILE_ID {
        NotedOwn::take_back(noted, settings, &mut next, platform);
    }
    // A change of the diagram notes something in a profile only where it
    // takes away what that had switched off.
    let noted = match taken.iter().any(|entry| !entry.off_in.is_empty()) {
        true => NotedOwn::by_unsettled(settings, &next, platform),
        false => NotedInProfiles::new(),
    };
    *settings = next;
    Ok(Done {
        told: match edited.told {
            Told::Unchanged => Told::Changed,
            told => told,
        },
        undo: Some(Edit::Replace {
            workflow: before,
            entries: taken,
            follows,
            noted,
        }),
    })
}

/// The change that gives profile `id`, which followed the defaults'
/// workflow before the change now undone, theirs again, as it is by now;
/// `None` where it has lists, a mode or a switch of its own (since then, or
/// still), whose workflow is its own.
fn theirs_again(settings: &AppSettings, id: &str) -> Option<Edit> {
    let defaults = settings.default_values.as_ref()?;
    let profile = settings.profiles.iter().find(|profile| profile.id == id)?;
    if lists_own(profile) || switch_own(profile, defaults.word_list_llm_check) {
        return None;
    }
    Some(Edit::Replace {
        workflow: defaults.workflow.clone()?,
        entries: Vec::new(),
        follows: true,
        noted: NotedInProfiles::new(),
    })
}

/// The entries of the lists that `before` has and `after` lacks or has with
/// another combination, by their id, each with its place in `before`.
fn taken_away(before: &ProfileValues, after: &ProfileValues) -> Vec<ListEntry> {
    let (Ok(before), Ok(after)) = (serde_json::to_value(before), serde_json::to_value(after))
    else {
        return Vec::new();
    };
    let mut taken = Vec::new();
    for list in LISTS {
        for (index, entry) in before[list].as_array().into_iter().flatten().enumerate() {
            let now = after[list]
                .as_array()
                .and_then(|now| now.iter().find(|now| now.get("id") == entry.get("id")));
            let other_keys = now.is_some_and(|now| now.get("shortcut") != entry.get("shortcut"));
            if now.is_none() || other_keys {
                taken.push(ListEntry {
                    list: list.to_string(),
                    index,
                    entry: entry.clone(),
                    followed: false,
                    renamed: other_keys,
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

/// Sets lists of layer `id` through the layers' own way of changing them
/// together, with its checks: one by one, a key that goes from a start and
/// the end on it, or from one list to another, would be refused halfway.
fn set_lists(
    settings: &mut AppSettings,
    id: &str,
    changes: &[(&str, Value)],
) -> Result<(), String> {
    if id == DEFAULT_PROFILE_ID {
        crate::profile_layers::set_default_values(settings, changes)
    } else {
        crate::profile_layers::set_profile_values(settings, id, changes)
    }
}

/// Puts `entries` back into layer `id`'s lists, each at its place, the lists
/// together ([`set_lists`]); an entry whose id the list has again stays out,
/// and one the change renamed ([`ListEntry::renamed`]) only gets its
/// combination back. Each comes back held as it was ([`held_as`]): one a
/// profile followed follows the defaults again, and one the defaults get back
/// stays switched off in the profiles that had switched it off. Lists that
/// can't have them any more stay as they are, beside the workflow put back.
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
    let values_now = |settings: &AppSettings| {
        serde_json::to_value(layer_values(settings, id)?)
            .map_err(|e| Refused::new(format!("unreadable:{e}")))
    };
    let not_back = |reason: String| Refused::new(format!("entries-not-back:{reason}"));
    // Those who had it off then, and those who remember it themselves, one
    // imported since among them.
    let off_in = |settings: &AppSettings, entry: &ListEntry| -> Vec<String> {
        let entry_id = entry.entry.get("id").and_then(Value::as_str);
        let had_off = |profile: &&Profile| {
            entry_id.is_some_and(|id| crate::profile_layers::had_off(profile, &entry.list, id))
        };
        let remember = settings.profiles.iter().filter(had_off);
        let mut all = entry.off_in.clone();
        if id == DEFAULT_PROFILE_ID {
            all.extend(remember.map(|profile| profile.id.clone()));
        }
        all
    };
    let off: Vec<Vec<String>> = entries
        .iter()
        .map(|entry| off_in(settings, entry))
        .collect();
    let values = values_now(settings)?;
    let mut changes: Vec<(&str, Value)> = Vec::new();
    for list in LISTS {
        let mut back: Vec<&ListEntry> = entries.iter().filter(|e| e.list == list).collect();
        if back.is_empty() {
            continue;
        }
        back.sort_by_key(|entry| entry.index);
        let mut now = values[list].as_array().cloned().unwrap_or_default();
        for entry in back {
            let id = entry.entry.get("id");
            match now.iter_mut().find(|other| other.get("id") == id) {
                Some(other) if entry.renamed => {
                    other["shortcut"] = entry.entry["shortcut"].clone();
                }
                Some(_) => {}
                None => now.insert(entry.index.min(now.len()), entry.entry.clone()),
            }
        }
        changes.push((list, Value::Array(now)));
    }
    if set_lists(settings, id, &changes).is_err() {
        return Ok(());
    }
    let values = values_now(settings)?;
    // One renamed that got something since, a name, stays the profile's own.
    let as_it_was = |entry: &ListEntry| {
        let list = values[entry.list.as_str()].as_array();
        list.is_some_and(|list| list.contains(&entry.entry))
    };
    for (entry, off) in entries.iter().zip(&off) {
        let Some(entry_id) = entry.entry.get("id").and_then(Value::as_str) else {
            continue;
        };
        let follows = entry.followed && (!entry.renamed || as_it_was(entry));
        if follows && id != DEFAULT_PROFILE_ID {
            crate::profile_layers::reset_entry(settings, id, &entry.list, entry_id)
                .map_err(not_back)?;
        }
        for profile in off {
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
/// values: where the lists say all of it, as they make it
/// ([`put_as_lists_say`]);
/// where lists changed as the workflow was can say it (a key renamed, an
/// end or instruction shortcut removed), with those lists written along
/// (plan 2d), so an older app and the registration of the keys work with
/// them; else as it is, the lists staying at the last state they could
/// say, and a profile holding it as its own. What an undo puts back (`put_back`)
/// stays one a person changed where it was, and is never written into the lists,
/// which have what the change took again. Returns whether they say all of it.
pub fn store_edited(
    settings: &mut AppSettings,
    id: &str,
    workflow: &Workflow,
    put_back: Option<&Value>,
    platform: KeyPlatform,
) -> Result<bool, Refused> {
    let making = Making::of(settings, platform);
    let values = layer_values(settings, id)?;
    let made = lists_make(&values, making.hold_ms, platform, making.library);
    let more = told_by_lists::remembers(workflow);
    let theirs = !more && put_back.is_none_or(lossless);
    let lossless = if theirs && same_shape(workflow, &made.workflow) {
        let (hold_ms, library) = (making.hold_ms, making.library);
        let made = lists_make_after(&values, hold_ms, platform, library, Some(workflow));
        put_as_lists_say(settings, id, &made, &making)?;
        true
    } else if let Some(next) = (!more && put_back.is_none())
        .then(|| written_back(settings, id, workflow, &made, platform))
        .flatten()
    {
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

/// Stores `made`, what the lists of layer `id` make and a person set there,
/// as the layer's: noted as the lists' (`lossless`), or, in a profile whose
/// lists and mode aren't its own, as one the person changed. Such a profile
/// would follow the defaults' workflow otherwise ([`settle`]), which says
/// something else where a person changed it, and may at any time. Builds
/// before this rule keep such a workflow as well: they take it for any
/// other changed one.
fn put_as_lists_say(
    settings: &mut AppSettings,
    id: &str,
    made: &Made,
    making: &Making,
) -> Result<(), Refused> {
    let values = layer_values(settings, id)?;
    let mut profiles = settings.profiles.iter();
    let follows_by_lists =
        id != DEFAULT_PROFILE_ID && profiles.any(|profile| profile.id == id && !lists_own(profile));
    let stored = if follows_by_lists {
        as_changed(&values, made, making)
    } else {
        stored_form(&made.workflow, &making.checksum(&values), true)
    };
    put_layer(settings, id, stored, follows_by_lists);
    Ok(())
}

/// `made`, what the lists of `values` make, in the file form of a workflow a
/// person changed: a profile keeps it whatever the defaults' is.
fn as_changed(values: &ProfileValues, made: &Made, making: &Making<impl JsonConversion>) -> Value {
    let sha256 = making.changed_checksum(values);
    changed_form(&with_origins(&made.workflow, made), &sha256, values)
}

/// Whether `profile` holds as its own a workflow its lists make, which are
/// not its own (any more).
fn holds_the_lists(profile: &Profile) -> bool {
    profile.own.contains(FIELD)
        && !lists_own(profile)
        && profile.values.workflow.as_ref().is_some_and(lossless)
}

/// Keeps the workflow profile `id` holds as its own where nothing beside it
/// is its own any more, though the profile gave nothing back: the defaults
/// got its switch of the names' check, or lost the shortcut it had switched
/// off. Stored as one a person changed, since [`settle`] would have the
/// profile follow the defaults' workflow, unasked and whatever that is.
fn keep_own(settings: &mut AppSettings, id: &str, making: &Making<impl JsonConversion>) {
    let Some(defaults) = &settings.default_values else {
        return;
    };
    let switch = defaults.word_list_llm_check;
    let Some(profile) = settings.profiles.iter_mut().find(|p| p.id == id) else {
        return;
    };
    if !holds_the_lists(profile) || switch_own(profile, switch) {
        return;
    }
    let values = &profile.values;
    let made = making.made_after(values, values.workflow.as_ref());
    profile.values.workflow = Some(as_changed(values, &made, making));
}

/// Whether `a` and `b` are one workflow, whatever their exits and circles
/// are numbered and in whichever order they come, and however their keys
/// are written ([`canonical`]); the names a person gave circles are part
/// of it, since the lists can't say them. An older one is compared complete.
fn same_shape(a: &Workflow, b: &Workflow) -> bool {
    let (a, b) = (&whole(a), &whole(b));
    a.hold_ms == b.hold_ms && a.defaults == b.defaults && canonical(a) == canonical(b)
}

/// A key written one way: its parts in lower case, sorted.
fn key_form(keys: &str) -> String {
    let mut parts: Vec<String> = keys
        .split('+')
        .map(|part| part.trim().to_lowercase())
        .collect();
    parts.sort();
    parts.join("+")
}

/// An exit as [`canonical`] tells it: its circle, its event with its keys, its
/// steps and rules, and the circle it leads to.
type CanonicalExit = (usize, String, String, usize);

/// `workflow`'s exits from rest on, each circle numbered in the order a
/// walk from rest finds it, each circle's exits in the order of their
/// event, key, steps and rules, and the names of the circles: the same for
/// two workflows that differ in the exits' ids, the circles' numbers and
/// the order only.
fn canonical(workflow: &Workflow) -> (Vec<CanonicalExit>, Vec<(usize, &str)>) {
    let mut numbers: BTreeMap<u32, usize> = BTreeMap::from([(super::model::REST, 0)]);
    let mut queue = std::collections::VecDeque::from([super::model::REST]);
    let mut out = Vec::new();
    while let Some(circle) = queue.pop_front() {
        let mut exits: Vec<(String, Vec<String>, String, u32)> = workflow
            .exits_from(circle)
            .map(|exit| {
                let rest = serde_json::json!([exit.steps, exit.pieces, exit.ms]).to_string();
                (
                    exit.on.name().to_string(),
                    exit.keys_as(key_form),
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
            out.push((numbers[&circle], format!("{on} {keys:?}"), rest, to));
        }
    }
    let mut names: Vec<(usize, &str)> = numbers
        .iter()
        .filter_map(|(circle, nr)| Some((*nr, workflow.circle_name(*circle)?)))
        .collect();
    names.sort();
    (out, names)
}

/// Settings whose lists of layer `id` say all of `workflow`, changed from
/// the lists that made `made` as the workflow was: each entry with the
/// combination its exits have now ([`new_keys::NewKeys`]), and each end or
/// instruction shortcut whose exits are all gone removed, the lists
/// together ([`set_lists`]); `None` where that doesn't make `workflow`, and
/// where the defaults' keys would meet a profile's own shortcut in a way its
/// list can't settle (`profile_layers::meets_own`): the profile then keeps
/// all it has.
fn written_back(
    settings: &AppSettings,
    id: &str,
    workflow: &Workflow,
    made: &Made,
    platform: KeyPlatform,
) -> Option<AppSettings> {
    let origins = origins_of(workflow, made);
    let renamed = new_keys::NewKeys::of(workflow, &origins, made);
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
    if renamed.is_empty() && removed.is_empty() {
        return None;
    }
    let mut next = settings.clone();
    let values = serde_json::to_value(layer_values(&next, id).ok()?).ok()?;
    let mut changes: Vec<(&str, Value)> = Vec::new();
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
            let shortcut = entry.get("shortcut").and_then(Value::as_str);
            let new = shortcut.and_then(|keys| renamed.of_entry(list, entry_id, keys));
            if let Some(new) = new {
                entry["shortcut"] = Value::String(new.to_string());
                changed = true;
            }
            now.push(entry);
        }
        if changed {
            changes.push((list, Value::Array(now)));
        }
    }
    set_lists(&mut next, id, &changes).ok()?;
    if id == DEFAULT_PROFILE_ID && crate::profile_layers::meets_own(settings, &next) {
        return None;
    }
    let making = Making::of(&next, platform);
    let values = layer_values(&next, id).ok()?;
    let (hold_ms, library) = (making.hold_ms, making.library);
    let made = lists_make_after(&values, hold_ms, platform, library, Some(workflow));
    if !same_shape(workflow, &made.workflow) {
        return None;
    }
    put_as_lists_say(&mut next, id, &made, &making).ok()?;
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

/// A profile as the window may see it ([`for_window`]). Its workflow counts
/// among its own values there where a person changed it in the diagram; one
/// its lists make is its own only by their entries, which count themselves.
pub fn profile_for_window(profile: &mut Profile) {
    let stored = profile.values.workflow.take();
    if stored.is_none_or(|stored| lossless(&stored)) {
        profile.own.remove(FIELD);
    }
}

/// Couples `profile`'s workflow to the defaults' again, as its lists and
/// mode are: one a person changed goes, kept to restore. Noted as made from
/// no values here, [`settle`] keeps it as earlier rather than take it for
/// the profile's or bring it back from `workflows.json`. Coupled again
/// before that, it is kept all the same.
pub(crate) fn couple(profile: &mut Profile) {
    profile.own.remove(FIELD);
    profile.values.workflow = profile
        .values
        .workflow
        .take()
        .filter(|stored| !lossless(stored))
        .map(made_from_nothing_here);
}

mod beside_lists;
pub mod check_names;
mod completed;
pub mod from_file;
mod keys_beside;
mod let_go;
mod new_keys;
mod no_exit;
mod noted_own;
mod previous;
mod runs;
pub(super) mod since;
mod start_over;
pub(crate) mod taken;
mod template;
mod told_by_lists;
mod typed_meanwhile;
mod whose;
pub(crate) use beside_lists::{brought_beside, same_lists};
pub use beside_lists::{
    keep_changed, leaves_changed, refusal, replaced_by, replaced_by_steps, ReplacedWorkflows, STAYS,
};
use completed::{completed, lists_make, lists_make_after};
pub use keys_beside::bindings_beside_workflows;
use keys_beside::{keys_beside_layers, on_keys_beside, shortcuts_beside};
pub use let_go::FollowsNow;
pub use noted_own::{NotedInProfiles, NotedOwn};
pub use previous::{
    keep_built, note_changes, previous, restore, same_workflow, with_previous, MadeBy, Previous,
    StateBefore, STATES_KEPT,
};
pub(super) use runs::runs_while;
pub use runs::{
    changed_that_runs, defaults_for, defaults_in, end_steps, end_steps_in, end_steps_through,
    ends_by_key, lists_beside, lists_read_by, runnable, runs, what_runs, Source,
};
use runs::{readers, Reader};
pub use start_over::start_over;
pub use taken::TakenExit;
pub use template::{apply_template, hold_as_it_was, undo_template, TemplateUndo};
pub(in crate::workflow) use told_by_lists::{forget_changed, BESIDE_CHOICE};
pub(crate) use typed_meanwhile::{at_every_end, at_every_end_kept};
pub use whose::{changed_in, ChangedIn, Whose, WhoseNow};

#[cfg(test)]
pub(super) mod tests;

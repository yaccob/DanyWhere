//! The state a layer's workflow had before its last change, kept beside the
//! settings so that it can be brought back after a restart too.
//!
//! What `workflows.json` kept before was only a changed workflow the
//! *lists* replaced ([`super::Earlier`], [`super::settle`]). The page's
//! undo knows every change, but only as long as the page is open. So each
//! stored change that gives a layer another workflow, whoever makes it
//! ([`note_changes`], called by `settings::store`), keeps the whole state
//! before it here: the layer's four lists, its post-processing mode, its
//! workflow, its switch of the names' check and which of them a profile
//! held as its own ([`TemplateUndo`]), with the time of the change
//! ([`StateBefore`], newest first, at most [`STATES_KEPT`]).
//!
//! - A profile that follows the defaults' workflow before and after a
//!   change of it keeps nothing: the defaults do. One that comes to a
//!   workflow of its own, or back to the defaults', does.
//! - The starting picture and a template ([`MadeBy::Anew`]) replace the
//!   lists too, whose names are no part of the workflow: they keep the state
//!   also where only a name, or an entry a profile held as its own, went.
//! - A change taken back by the page's undo ([`MadeBy::TakenBack`]) takes the
//!   state it brought back off the list: the one before it is the previous
//!   one again.
//! - Bringing a state back ([`restore`]) is a change like any other: the
//!   state it replaces is kept in its place, so nothing is lost, and
//!   bringing that back is the way back.
//!
//! [`previous`] is the newest state kept that would change something now.
//! What is newest says the list's order, never a time: a clock can be set
//! back ([`in_order`]).
//! It is brought back whole or not at all: [`restore`] refuses, with a
//! code, what wouldn't run here now as it did then (a key another shortcut
//! has, a key the keyboard library doesn't take, a step or a form this
//! build doesn't know), and changes nothing.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::runs::why_not;
use super::template::{put_state, TemplateUndo};
use super::{
    bare, body, changed_form, check_names, from_lists, from_lists_of, keys_beside_layers,
    layer_values, lists_checksum, lists_read_by, lossless, noted_origins, of_layer, same_shape,
    settle, stored_form, with_origins, Kept, KeptLayer, Making, Refused, FIELD, FROM_LISTS, LISTS,
};
use crate::append_text::KeyPlatform;
use crate::key_sides::identical_press;
use crate::profile_layers::OwnEntries;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::AppSettings;
use crate::workflow::model::{Extra, On, Stored, Workflow, OTHER_KEY};
use crate::workflow::registration::library_takes;

/// How many states before a change a layer keeps.
pub const STATES_KEPT: usize = 5;

/// A layer's state before a change of its workflow.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct StateBefore {
    /// When the change was made, in milliseconds since the epoch.
    #[serde(default)]
    pub at_ms: Option<i64>,
    /// The state ([`TemplateUndo`]), as JSON: one of a newer build's form
    /// stays in the file as it is and isn't offered.
    pub state: Value,
    /// The change brought an earlier state of this layer back ([`restore`]):
    /// undoing it keeps that state again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_restore: bool,
    /// The state that change brought back, where it was one of these.
    #[serde(
        default,
        deserialize_with = "readable_one",
        skip_serializing_if = "Option::is_none"
    )]
    pub brought_back: Option<BroughtBack>,
    /// The names the change left the entries whose name it changed, by list
    /// and id: one that is still so comes back as it was in `state`, one
    /// that is another by now was given since and stays ([`named_as_now`]).
    #[serde(
        default,
        deserialize_with = "readable_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub names_left: Names,
    #[serde(flatten)]
    pub extra: Extra,
}

/// A state that was brought back, for undoing that.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct BroughtBack {
    /// Its place among the states then.
    pub place: usize,
    pub state: Box<StateBefore>,
}

/// Names of the lists' entries, by list and id.
pub type Names = BTreeMap<String, BTreeMap<String, String>>;

/// How a stored change was made, for what is kept of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MadeBy {
    /// A change, by whomever.
    Changed,
    /// The starting picture or a template: the layer's lists made anew.
    Anew,
    /// The page's undo of one.
    TakenBack,
    /// An earlier state brought back ([`restore`]).
    Restored,
}

/// Reads a list entry by entry, leaving out what this build can't read, so
/// that one entry of a newer form never costs the file.
pub(super) fn readable<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let entries = match Value::deserialize(deserializer)? {
        Value::Array(entries) => entries,
        _ => return Ok(Vec::new()),
    };
    Ok(entries
        .into_iter()
        .filter_map(|entry| serde_json::from_value(entry).ok())
        .collect())
}

/// Reads [`StateBefore::names_left`], none where this build can't.
fn readable_names<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Names, D::Error> {
    Ok(readable_one(deserializer)?.unwrap_or_default())
}

/// Reads one value, none where this build can't read it.
pub(super) fn readable_one<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    Ok(serde_json::from_value(Value::deserialize(deserializer)?).ok())
}

/// Whether layer `id` of `settings` has a workflow of its own: the defaults
/// always, a profile where it doesn't follow theirs.
pub(super) fn holds_own(settings: &AppSettings, id: &str) -> bool {
    id == DEFAULT_PROFILE_ID
        || settings.profiles.iter().any(|profile| {
            profile.id == id && profile.own.contains(FIELD) && profile.values.workflow.is_some()
        })
}

/// Whether two stored workflows do the same, whatever they were made from.
pub fn same_workflow(a: &Value, b: &Value) -> bool {
    if a == b {
        return true;
    }
    match (Stored::read(a), Stored::read(b)) {
        (Stored::Known(a), Stored::Known(b)) => same_shape(&bare(&a), &bare(&b)),
        (Stored::Known(_), _) | (_, Stored::Known(_)) => false,
        _ => {
            let without_note = |value: &Value| {
                let mut value = value.clone();
                if let Some(map) = value.as_object_mut() {
                    map.remove(FROM_LISTS);
                }
                value
            };
            without_note(a) == without_note(b)
        }
    }
}

/// Whether layer `id` of `settings` has the workflow of `state` now: its
/// own, or, for a state in which the profile followed the defaults, theirs.
fn is_now(state: &TemplateUndo, settings: &AppSettings, id: &str) -> bool {
    let then = state
        .workflow
        .as_ref()
        .or_else(|| of_layer(settings, DEFAULT_PROFILE_ID));
    match (then, of_layer(settings, id)) {
        (Some(then), Some(now)) => same_workflow(then, now),
        _ => false,
    }
}

fn read_state(state: &Value) -> Option<TemplateUndo> {
    serde_json::from_value(state.clone()).ok()
}

/// Whether `a` and `b`, two states of a layer whose workflow is the same,
/// are the same beside it too: their lists with the names, the mode, the
/// names' check and the entries a profile holds as its own.
fn same_beside_workflow(a: &TemplateUndo, b: &TemplateUndo) -> bool {
    let held = |state: &TemplateUndo| -> BTreeMap<String, OwnEntries> {
        let mut held = state.own_entries.clone();
        held.retain(|_, entries| !entries.is_empty());
        held
    };
    a.lists == b.lists && a.names_check == b.names_check && held(a) == held(b)
}

/// The state layer `id` had in `before` where the change to `now`, `made`,
/// gave it another workflow, or made its lists anew and took something of
/// them away that is no part of the workflow; `None` where it didn't, for
/// a layer one of the two doesn't have, and for a profile that follows the
/// defaults' in both.
fn state_left(
    made: MadeBy,
    before: &AppSettings,
    now: &AppSettings,
    id: &str,
) -> Option<TemplateUndo> {
    let (was, is) = (of_layer(before, id)?, of_layer(now, id)?);
    if !(holds_own(before, id) || holds_own(now, id)) {
        return None;
    }
    let left = TemplateUndo::of(before, id).ok()?;
    let beside = TemplateUndo::of(now, id).is_ok_and(|now| same_beside_workflow(&left, &now));
    let nothing_left = if same_workflow(was, is) {
        // A changed workflow of its own that goes is a loss also where the
        // defaults' is the same today: they may change.
        let own_gone = holds_own(before, id) && !lossless(was) && !holds_own(now, id);
        !own_gone && (made != MadeBy::Anew || beside)
    } else {
        // The same lists make another workflow with another keyboard
        // library: bringing the state back would change nothing.
        beside && lossless(was) && lossless(is)
    };
    if nothing_left {
        return None;
    }
    // Only an undo right after the change needs the profiles' part.
    Some(TemplateUndo {
        switched_off: BTreeMap::new(),
        ..left
    })
}

/// The name of `entry` of a list, by its id.
fn name_of<'a>(entries: &'a Value, id: &str) -> Option<&'a str> {
    entries
        .as_array()?
        .iter()
        .find(|entry| entry.get("id").and_then(Value::as_str) == Some(id))?
        .get("name")?
        .as_str()
}

/// The names of `now` in layer `id` that are others than in `left`.
fn names_left(left: &TemplateUndo, now: &AppSettings, id: &str) -> Names {
    let Ok(now) = TemplateUndo::of(now, id) else {
        return Names::new();
    };
    let mut names = Names::new();
    for (list, entries) in &left.lists {
        for entry in entries.as_array().into_iter().flatten() {
            let Some(entry) = entry.get("id").and_then(Value::as_str) else {
                continue;
            };
            let name = now.lists.get(list).and_then(|now| name_of(now, entry));
            if let Some(name) = name.filter(|name| name_of(entries, entry) != Some(*name)) {
                names
                    .entry(list.clone())
                    .or_default()
                    .insert(entry.to_string(), name.to_string());
            }
        }
    }
    names
}

/// Keeps in `kept`, the workflows beside `now`, the state of every layer
/// whose workflow the change from `before` to `now`, `made` at `at_ms`,
/// changed (module comment).
pub fn note_changes(
    made: MadeBy,
    before: &AppSettings,
    now: &AppSettings,
    kept: &mut Kept,
    platform: KeyPlatform,
    at_ms: i64,
) {
    let layers = std::iter::once(DEFAULT_PROFILE_ID)
        .chain(now.profiles.iter().map(|profile| profile.id.as_str()));
    for id in layers {
        let Some(left) = state_left(made, before, now, id) else {
            continue;
        };
        let Ok(state) = serde_json::to_value(&left) else {
            continue;
        };
        let layer = kept
            .layers
            .entry(id.to_string())
            .or_insert_with(|| nothing_of_its_own(now, id, platform));
        let is_now = |kept: &StateBefore| {
            read_state(&kept.state).is_some_and(|state| is_now(&state, now, id))
        };
        if made == MadeBy::TakenBack {
            // A profile that follows the defaults again leaves its workflow
            // as one the lists replaced.
            let forget_left = |layer: &mut KeptLayer| {
                let is_left = |earlier: &super::Earlier| {
                    left.workflow
                        .as_ref()
                        .is_some_and(|left| same_workflow(left, &earlier.workflow))
                };
                if layer.earlier.as_ref().is_some_and(is_left) {
                    layer.earlier = (!layer.older.is_empty()).then(|| layer.older.remove(0));
                }
            };
            // More changes were taken back than states are kept: what is
            // left was taken back too.
            if layer.before.is_empty() {
                forget_left(layer);
                continue;
            }
            // Back where the last change began: what came of it goes, but
            // an earlier state that was brought back returns to its place.
            if layer.before.first().is_some_and(is_now) {
                let undone = layer.before.remove(0);
                if let Some(back) = undone.brought_back {
                    let at = back.place.min(layer.before.len());
                    layer.before.insert(at, *back.state);
                    layer.before.truncate(STATES_KEPT);
                    continue;
                }
                if !undone.by_restore {
                    forget_left(layer);
                    continue;
                }
            }
        }
        // The state brought back leaves its place to the one it replaced.
        // After any other change one like today's stays: undoing the changes
        // one by one passes it, and until then it isn't offered.
        let place = (made == MadeBy::Restored)
            .then(|| layer.before.iter().position(is_now))
            .flatten();
        let brought_back = place.map(|place| {
            let mut state = layer.before.remove(place);
            // Not a chain of all that was ever brought back.
            state.brought_back = None;
            BroughtBack {
                place,
                state: Box::new(state),
            }
        });
        // A workflow the lists replaced has no place among the states. A
        // layer the change only reached along with another one, a profile
        // beside the defaults, had nothing brought back.
        let is_earlier = |earlier: &super::Earlier| {
            of_layer(now, id).is_some_and(|now| same_workflow(&earlier.workflow, now))
        };
        let by_restore = made == MadeBy::Restored
            && (brought_back.is_some() || layer.earlier.iter().chain(&layer.older).any(is_earlier));
        layer.before.insert(
            0,
            StateBefore {
                at_ms: Some(at_ms),
                state,
                by_restore,
                brought_back,
                names_left: names_left(&left, now, id),
                extra: Extra::new(),
            },
        );
        layer.before.truncate(STATES_KEPT);
    }
}

/// The kept layer of a profile that follows the defaults' workflow, as
/// [`settle`] keeps one that has something to bring back.
fn nothing_of_its_own(settings: &AppSettings, id: &str, platform: KeyPlatform) -> KeptLayer {
    let sha256 = layer_values(settings, id)
        .map(|values| Making::of(settings, platform).checksum(&values))
        .unwrap_or_default();
    KeptLayer {
        workflow: Value::Null,
        sha256,
        earlier: None,
        older: Vec::new(),
        before: Vec::new(),
        extra: Extra::new(),
    }
}

/// What a kept state brings back.
#[derive(Debug, Clone, PartialEq)]
enum Brings {
    /// The layer as it stood, with its lists, and the names the change after
    /// it left ([`StateBefore::names_left`]).
    State(TemplateUndo, Names),
    /// A workflow the lists replaced, beside the lists as they are now: all
    /// that was kept before states were, and by a read that found the
    /// lists changed by an older app.
    Workflow(Value),
}

/// The state [`previous`] found.
#[derive(Debug, Clone, PartialEq)]
pub struct Previous {
    /// Names it for [`restore`]: a checksum of what is kept.
    pub id: String,
    /// When the change after it was made, where that was kept.
    pub at_ms: Option<i64>,
    brings: Brings,
}

impl Previous {
    /// The workflow it brings back; `None` for a profile that then follows
    /// the defaults' again.
    pub fn workflow(&self) -> Option<&Value> {
        match &self.brings {
            Brings::State(state, _) => state.workflow.as_ref(),
            Brings::Workflow(workflow) => Some(workflow),
        }
    }
}

/// What was replaced last in layer `id` and can be brought back: the newest
/// state kept that would change something; `None` where there is none, or
/// the layer isn't there.
pub fn previous(
    settings: &AppSettings,
    kept: Option<&Kept>,
    id: &str,
    platform: KeyPlatform,
) -> Option<Previous> {
    of_layer(settings, id)?;
    in_order(kept?.layers.get(id)?)
        .into_iter()
        .find(|previous| !changes_nothing(settings, previous, id, platform))
}

/// All that `layer` keeps, newest first. The states are in the order the
/// changes were made in, whatever the clock said then. A workflow the lists
/// replaced goes among them by its time, where a state counts as no earlier
/// than the ones before it, and not at all where a state holds the same
/// workflow, which has its lists too; one kept without its time is from before states
/// were kept.
fn in_order(layer: &KeptLayer) -> Vec<Previous> {
    let named = |value: &Value| {
        let digest = Sha256::digest(value.to_string().as_bytes());
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    };
    let mut found: Vec<Previous> = layer
        .before
        .iter()
        .filter_map(|kept| {
            Some(Previous {
                id: named(&kept.state),
                at_ms: kept.at_ms,
                brings: Brings::State(read_state(&kept.state)?, kept.names_left.clone()),
            })
        })
        .collect();
    let replaced = layer
        .earlier
        .iter()
        .chain(&layer.older)
        .filter(|earlier| !earlier.workflow.is_null());
    let is_state = |workflow: &Value| {
        layer.before.iter().any(|kept| {
            read_state(&kept.state)
                .and_then(|state| state.workflow)
                .is_some_and(|state| same_workflow(&state, workflow))
        })
    };
    for earlier in replaced.filter(|earlier| !is_state(&earlier.workflow)) {
        // Behind every state at its time or later, and behind the workflows
        // replaced after it, which are in already.
        let behind = |known: &Previous| {
            matches!(known.brings, Brings::Workflow(_)) || known.at_ms >= earlier.at_ms
        };
        let at = found.iter().rposition(behind).map_or(0, |last| last + 1);
        found.insert(
            at,
            Previous {
                id: named(&earlier.workflow),
                at_ms: earlier.at_ms,
                brings: Brings::Workflow(earlier.workflow.clone()),
            },
        );
    }
    found
}

/// Whether bringing `previous` back would leave layer `id` as it is.
fn changes_nothing(
    settings: &AppSettings,
    previous: &Previous,
    id: &str,
    platform: KeyPlatform,
) -> bool {
    let Ok(next) = with_previous(settings, previous, id, platform) else {
        // It can't come back: by what it was.
        return match &previous.brings {
            Brings::State(state, _) => is_now(state, settings, id),
            Brings::Workflow(workflow) => {
                of_layer(settings, id).is_some_and(|now| same_workflow(workflow, now))
            }
        };
    };
    let same = match (of_layer(&next, id), of_layer(settings, id)) {
        (Some(then), Some(now)) => same_workflow(then, now),
        _ => false,
    };
    same && match (TemplateUndo::of(&next, id), TemplateUndo::of(settings, id)) {
        (Ok(then), Ok(now)) => same_beside_workflow(&then, &now),
        _ => false,
    }
}

/// `settings` with `previous` brought back in layer `id`, as they are once
/// they are stored; refused with a code where it couldn't come back as it
/// was (module comment).
pub fn with_previous(
    settings: &AppSettings,
    previous: &Previous,
    id: &str,
    platform: KeyPlatform,
) -> Result<AppSettings, Refused> {
    let mut next = brought_back(settings, previous, id, platform)?;
    settle(&mut next, platform, None);
    let Some(then) = previous.workflow().filter(|then| !lossless(then)) else {
        // The lists say all of it, or the defaults' workflow is followed.
        return Ok(next);
    };
    let values = layer_values(&next, id)?;
    if let Some(why) = why_not(
        &values,
        next.hold_threshold_ms,
        platform,
        next.keyboard_implementation,
    ) {
        return Err(Refused::new(why));
    }
    let then = check_names::moved_in(then.clone(), values.word_list_llm_check);
    match &values.workflow {
        Some(came) if same_workflow(&then, came) => Ok(next),
        _ => Err(Refused::new("previous-comes-back-otherwise")),
    }
}

/// `settings` with `previous` in layer `id`, unsettled, as a change leaves
/// them for `settings::update` to settle.
fn brought_back(
    settings: &AppSettings,
    previous: &Previous,
    id: &str,
    platform: KeyPlatform,
) -> Result<AppSettings, Refused> {
    // A profile that followed the defaults' takes theirs of now.
    let workflow = previous
        .workflow()
        .or_else(|| of_layer(settings, DEFAULT_PROFILE_ID))
        .map(Stored::read);
    let Some(Stored::Known(workflow)) = workflow else {
        return Err(Refused::new("previous-of-a-newer-version"));
    };
    keys_free(settings, id, &body(&workflow))?;
    match &previous.brings {
        Brings::State(state, names_left) => {
            let mut next = settings.clone();
            let state = named_as_now(state, names_left, settings, platform);
            put_state(&mut next, &state, true)?;
            Ok(next)
        }
        Brings::Workflow(workflow) => with_workflow(settings, id, workflow, platform),
    }
}

/// Refuses `workflow`, to be layer `id`'s, where one of its keys went to
/// another shortcut since (`key-of-shortcut:…`, as on the page) or is one
/// the keyboard library in use doesn't take and the layer's workflow
/// doesn't have today either (`previous-key-not-taken:<keys>`).
fn keys_free(settings: &AppSettings, id: &str, workflow: &Workflow) -> Result<(), Refused> {
    let now = match of_layer(settings, id).map(Stored::read) {
        Some(Stored::Known(now)) => body(&now),
        _ => Workflow::new(settings.hold_threshold_ms),
    };
    keys_beside_layers(settings, id, &now, workflow)?;
    let keys_of = |workflow: &Workflow| -> Vec<String> {
        workflow
            .exits
            .iter()
            .filter(|exit| exit.on != On::Command)
            .filter_map(|exit| exit.keys.clone())
            .filter(|keys| keys != OTHER_KEY)
            .collect()
    };
    let has = keys_of(&now);
    let refused = keys_of(workflow).into_iter().find(|keys| {
        !library_takes(keys, settings.keyboard_implementation)
            && !has.iter().any(|other| identical_press(other, keys))
    });
    match refused {
        Some(keys) => Err(Refused::new(format!("previous-key-not-taken:{keys}"))),
        None => Ok(()),
    }
}

/// `state` with the names its shortcuts have today: a name is no part of
/// the workflow, and one given since stays. One the change after it took
/// away comes back: where the name is still the one that change left
/// (`names_left`), and in a profile where the entry was its own then and
/// is the defaults' now, whose name nobody gave it. A changed workflow is noted as
/// made beside its lists, names and all, so its note moves along; one whose
/// note doesn't say its lists comes back with the names of then.
fn named_as_now(
    state: &TemplateUndo,
    names_left: &Names,
    settings: &AppSettings,
    platform: KeyPlatform,
) -> TemplateUndo {
    named(state, names_left, settings, platform).unwrap_or_else(|| state.clone())
}

fn named(
    state: &TemplateUndo,
    names_left: &Names,
    settings: &AppSettings,
    platform: KeyPlatform,
) -> Option<TemplateUndo> {
    let today = serde_json::to_value(layer_values(settings, &state.layer).ok()?).ok()?;
    let profile = settings
        .profiles
        .iter()
        .find(|profile| profile.id == state.layer);
    let taken_away = |list: &str, id: &str, name: &str| {
        let is_left = names_left
            .get(list)
            .and_then(|names| names.get(id))
            .is_some_and(|left| left == name);
        let own = |held: Option<&OwnEntries>| held.is_some_and(|held| held.own.contains(id));
        is_left
            || profile.is_some_and(|profile| {
                own(state.own_entries.get(list)) && !own(profile.own_entries.get(list))
            })
    };
    let mut renamed = state.clone();
    for list in LISTS {
        let entries = renamed.lists.get_mut(list).and_then(Value::as_array_mut);
        for entry in entries.into_iter().flatten() {
            let Some(id) = entry.get("id").and_then(Value::as_str) else {
                continue;
            };
            let name = name_of(&today[list], id).filter(|name| !taken_away(list, id, name));
            if let (Some(name), Some(slot)) = (name, entry.get_mut("name")) {
                *slot = Value::from(name);
            }
        }
    }
    let Some(stored) = renamed.workflow.as_mut().filter(|w| !lossless(w)) else {
        return Some(renamed);
    };
    if renamed.lists == state.lists {
        return Some(renamed);
    }
    // The layer's values with the lists of each.
    let values = |lists: &BTreeMap<String, Value>| {
        let mut values = today.clone();
        for (field, value) in lists {
            values[field.as_str()] = value.clone();
        }
        serde_json::from_value::<ProfileValues>(values).ok()
    };
    if from_lists_of(stored)?.lists != lists_checksum(&values(&state.lists)?) {
        return None;
    }
    let values = values(&renamed.lists)?;
    let sha256 = Making::of(settings, platform).changed_checksum(&values);
    let note = stored.get_mut(FROM_LISTS)?.as_object_mut()?;
    note.insert("sha256".to_string(), Value::String(sha256));
    note.insert("lists".to_string(), Value::String(lists_checksum(&values)));
    Some(renamed)
}

/// `original` with `earlier`, a workflow the lists replaced, in place of
/// the lists' in layer `id` (a profile then holds it as its own), noted as
/// made from the layer's values now, and lossless only where it is what
/// they make. Refused where the layer is gone, or where it notes no
/// entries its exits stand for and the lists are no longer those it was
/// made from (`previous-stands-for-nothing`).
fn with_workflow(
    original: &AppSettings,
    id: &str,
    earlier: &Value,
    platform: KeyPlatform,
) -> Result<AppSettings, Refused> {
    let mut settings = original.clone();
    let making = Making::of(&settings, platform);
    let values = layer_values(&settings, id)?;
    let sha256 = making.changed_checksum(&values);
    let made = from_lists(&values, making.hold_ms, platform, making.library);
    let stored = check_names::moved_in(earlier.clone(), values.word_list_llm_check);
    let workflow = match Workflow::from_json(&stored) {
        Ok(workflow) => workflow,
        Err(_) => return Err(Refused::new("previous-of-a-newer-version")),
    };
    // Its exits stand for the entries it notes, whatever the lists'
    // numbering is now; one that notes none, by their ids, only in the
    // lists it was made from: in others the same id may be another entry's
    // exit.
    let back = if bare(&workflow) == bare(&made.workflow) {
        stored_form(&made.workflow, &making.checksum(&values), true)
    } else if noted_origins(&workflow).is_none()
        && from_lists_of(earlier).is_none_or(|note| note.sha256 != sha256)
    {
        return Err(Refused::new("previous-stands-for-nothing"));
    } else {
        let workflow = body(&workflow);
        let lists = lists_read_by(&workflow, &values, making.hold_ms, platform, making.library);
        changed_form(&with_origins(&workflow, &lists), &sha256, &values)
    };
    super::put_layer(&mut settings, id, back, true);
    Ok(settings)
}

/// Brings back in layer `id` the state [`previous`] found, named by
/// `state`: refused with its code, nothing changed, where it couldn't come
/// back as it was, and where it is no longer what is previous there
/// (`previous-gone`). Gives back the state it replaced, which
/// [`super::undo_template`] puts back. Called under `update_settings`'
/// lock.
pub fn restore(
    settings: &mut AppSettings,
    kept: Option<&Kept>,
    id: &str,
    state: &str,
    platform: KeyPlatform,
) -> Result<TemplateUndo, Refused> {
    let previous = previous(settings, kept, id, platform)
        .filter(|previous| previous.id == state)
        .ok_or_else(|| Refused::new("previous-gone"))?;
    let undo = TemplateUndo::of(settings, id)?;
    with_previous(settings, &previous, id, platform)?;
    *settings = brought_back(settings, &previous, id, platform)?;
    Ok(undo)
}

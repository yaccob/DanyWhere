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
//! - A change elsewhere, such as one of the defaults, that has DanyWhere make
//!   a profile's workflow anew keeps what the person had there once, and
//!   nothing of what comes of it with each further such change: what
//!   DanyWhere makes takes no state's place that a person made
//!   ([`LayerChange::keep_from_elsewhere`]). Of more than [`STATES_KEPT`] the
//!   oldest go, but never the newest one a person built
//!   ([`whose::keep_few`]).
//! - A workflow a person drew that the lists replace, by whatever is changed
//!   or taken back, here or elsewhere, with a profile deleted in between or
//!   not, stays what is offered until the person draws one again: what the
//!   lists make meanwhile is noted as made anew
//!   ([`StateBefore::made_anew`]).
//! - Bringing a state back ([`restore`]) is a change like any other: the
//!   state it replaces is kept in its place, so nothing is lost, and
//!   bringing that back is the way back.
//!
//! [`previous`] is the newest state kept that would change something now,
//! but for those DanyWhere made anew; where something replaced what a person
//! built there as a whole (a template, the starting picture, the lists), the
//! newest such one, whatever was changed bit by bit since
//! ([`whose::replaced_whole`]).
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
use super::whose::{self, ChangedIn, Seen, Templates, Whose};
use super::{
    bare, body, changed_form, check_names, from_lists_of, holds_own, keys_beside_layers,
    layer_values, lists_checksum, lists_read_by, lossless, noted_origins, of_layer,
    put_as_lists_say, same_shape, settle, with_origins, Kept, KeptLayer, Making, Refused,
    FROM_LISTS, LISTS, OLDER_KEPT,
};
use crate::append_text::KeyPlatform;
use crate::key_sides::identical_press;
use crate::profile_layers::OwnEntries;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::AppSettings;
use crate::workflow::complete::whole;
use crate::workflow::model::{Extra, On, Stored, Workflow, OTHER_KEY};
use crate::workflow::numbers::same_but_for_numbers;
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
    /// Whose the state was; `None` in one 0.12.0 kept ([`Whose`]).
    #[serde(
        default,
        deserialize_with = "readable_one",
        skip_serializing_if = "Option::is_none"
    )]
    pub whose: Option<Whose>,
    /// DanyWhere had made it anew, and what the person left is among the
    /// states behind it ([`whose::WhoseNow::made_anew`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub made_anew: bool,
    /// States between it and the next newer one weren't kept
    /// ([`whose::keep_few`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub after_a_gap: bool,
    /// Something replaced it as a whole ([`whose::replaced_whole`]), where
    /// the state after it, which says so, is not kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub replaced_whole: bool,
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

/// Whether the same lists, whatever their names, make the workflow of
/// `state` and the own one layer `id` of `settings` has now.
fn same_lists_make_both(state: &TemplateUndo, settings: &AppSettings, id: &str) -> bool {
    let without_names = |state: &TemplateUndo| {
        let mut lists = state.lists.clone();
        for entry in lists.values_mut().filter_map(Value::as_array_mut).flatten() {
            entry.as_object_mut().map(|entry| entry.remove("name"));
        }
        lists
    };
    let by_lists = |state: &TemplateUndo| state.workflow.as_ref().is_some_and(lossless);
    by_lists(state)
        && TemplateUndo::of(settings, id)
            .is_ok_and(|now| by_lists(&now) && without_names(state) == without_names(&now))
}

pub(super) fn read_state(state: &Value) -> Option<TemplateUndo> {
    serde_json::from_value(state.clone()).ok()
}

/// Whether `a` and `b`, two states of a layer whose workflow is the same,
/// are the same beside it too: their lists with the names, the mode, the
/// names' check and the entries a profile holds as its own.
fn same_beside_workflow(a: &TemplateUndo, b: &TemplateUndo) -> bool {
    let held = |state: &TemplateUndo| -> BTreeMap<String, OwnEntries> {
        let mut held = state.own_entries.clone();
        held.retain(|_, entries| !entries.is_empty());
        // What is gone from the defaults changes nothing here.
        held.values_mut().for_each(|entries| entries.gone.clear());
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
    Some(left.noting(before, now).kept_for_longer(now))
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
/// changed (module comment). `changed` is what the change itself made another
/// ([`whose::changed_in`]). In `before` a profile that comes back is as it
/// was when it was deleted.
pub fn note_changes(
    made: MadeBy,
    before: &AppSettings,
    now: &AppSettings,
    changed: &ChangedIn,
    kept: &mut Kept,
    platform: KeyPlatform,
    at_ms: i64,
) {
    let templates = Templates::of(now, platform);
    let layers = std::iter::once(DEFAULT_PROFILE_ID)
        .chain(now.profiles.iter().map(|profile| profile.id.as_str()));
    for id in layers {
        if let Some(layer) = kept.layers.get_mut(id) {
            whose::fill_in(layer, &templates);
        }
        let stays = of_layer(before, id) == of_layer(now, id)
            && holds_own(before, id) == holds_own(now, id);
        let here = changed.layers.contains(id);
        let was = whose::of_now(before, kept.layers.get(id), id, &templates);
        if stays && made != MadeBy::Anew {
            continue;
        }
        // A template or a state brought back is one of its own layer alone.
        let made = match made {
            MadeBy::Anew | MadeBy::Restored if !here => MadeBy::Changed,
            made => made,
        };
        let left = state_left(made, before, now, id);
        let state = left.as_ref().map(serde_json::to_value);
        let (Some(left), Some(Ok(state))) = (left, state) else {
            // The same workflow, noted or made otherwise: the person's by a
            // name they gave.
            let gave = made == MadeBy::Changed && changed.gave.contains(id);
            let whose = if gave { Whose::Built } else { was.0 };
            if let Some(layer) = kept.layers.get_mut(id) {
                layer.whose_now = whose::noted(now, id, whose, was.1);
            }
            continue;
        };
        let layer = kept
            .layers
            .entry(id.to_string())
            .or_insert_with(|| nothing_of_its_own(now, id, platform));
        let left = Left {
            state: StateBefore {
                at_ms: Some(at_ms),
                state,
                by_restore: false,
                brought_back: None,
                names_left: names_left(&left, now, id),
                whose: Some(was.0),
                made_anew: was.1,
                after_a_gap: false,
                replaced_whole: false,
                extra: Extra::new(),
            },
            undo: left,
            made_anew: was.1,
        };
        let change = LayerChange {
            made,
            before,
            now,
            id,
            templates: &templates,
            put: changed.workflows.contains(id),
            gave: changed.gave.contains(id),
        };
        let (whose, made_anew) = match change.taken_back(layer, &left, here) {
            Some(whose) => whose,
            None if here => change.keep_here(layer, left),
            None => change.keep_from_elsewhere(layer, left),
        };
        layer.whose_now = whose::noted(now, id, whose, made_anew);
    }
}

/// Keeps in `kept`, for each layer, the workflow a person built last in
/// `before`, unless `now` has it, where all settings are replaced by others
/// with their own workflows beside them, `kept`: a reset's backup brought
/// back. It is the one `before` runs, or, where a template, a list or
/// DanyWhere put another in its place since, the newest such state of
/// `before_kept`.
pub fn keep_built(
    before: &AppSettings,
    before_kept: Option<&Kept>,
    now: &AppSettings,
    kept: &mut Kept,
    platform: KeyPlatform,
    at_ms: i64,
) {
    // Each side's workflows beside its own switch of the names' check.
    let (then, templates) = (
        Templates::of(before, platform),
        Templates::of(now, platform),
    );
    let layers = std::iter::once(DEFAULT_PROFILE_ID)
        .chain(now.profiles.iter().map(|profile| profile.id.as_str()));
    for id in layers {
        let mut was = before_kept.and_then(|kept| kept.layers.get(id).cloned());
        if let Some(was) = &mut was {
            whose::fill_in(was, &then);
        }
        let replaced = || {
            let mut states = was.as_ref()?.before.iter();
            let state = read_state(&states.find(|kept| whose::is_built(kept))?.state)?;
            (!is_now(&state, now, id)).then_some(state)
        };
        let left = match whose::of_now(before, was.as_ref(), id, &then) {
            (Whose::Built, false) => state_left(MadeBy::Changed, before, now, id),
            _ => replaced(),
        };
        let Some(left) = left else { continue };
        let Ok(state) = serde_json::to_value(&left) else {
            continue;
        };
        let layer = kept
            .layers
            .entry(id.to_string())
            .or_insert_with(|| nothing_of_its_own(now, id, platform));
        whose::fill_in(layer, &templates);
        layer.before.insert(
            0,
            StateBefore {
                at_ms: Some(at_ms),
                state,
                by_restore: false,
                brought_back: None,
                names_left: names_left(&left, now, id),
                whose: Some(Whose::Built),
                made_anew: false,
                after_a_gap: false,
                replaced_whole: true,
                extra: Extra::new(),
            },
        );
        whose::keep_few(&mut layer.before);
    }
}

/// The state a change took a layer out of.
struct Left {
    state: StateBefore,
    /// The same, read.
    undo: TemplateUndo,
    /// DanyWhere had made it anew ([`whose::WhoseNow::made_anew`]).
    made_anew: bool,
}

impl Left {
    /// The workflow is one no list makes.
    fn drawn(&self) -> bool {
        let workflow = self.undo.workflow.as_ref();
        workflow.is_some_and(|workflow| !lossless(workflow))
    }
}

/// A change of one layer's workflow, for what is kept of it; each way of
/// keeping it says whose the workflow is that the layer has now.
struct LayerChange<'a> {
    made: MadeBy,
    before: &'a AppSettings,
    now: &'a AppSettings,
    id: &'a str,
    templates: &'a Templates<'a>,
    /// The change put the layer's workflow there itself, or took it away.
    put: bool,
    /// The change gave the layer something of its own.
    gave: bool,
}

impl LayerChange<'_> {
    /// Whether the layer has the workflow of `kept` now, or the same lists
    /// make both: that one takes the hold time and the keyboard library the
    /// app has now.
    fn is_now(&self, kept: &StateBefore) -> bool {
        read_state(&kept.state).is_some_and(|state| {
            is_now(&state, self.now, self.id) || same_lists_make_both(&state, self.now, self.id)
        })
    }

    /// Whose the workflow of now is by itself, and whether it was made anew.
    fn told(&self, behind: &[StateBefore]) -> (Whose, bool) {
        let own = of_layer(self.now, self.id).filter(|_| holds_own(self.now, self.id));
        let state = TemplateUndo::of(self.now, self.id).ok();
        self.templates.tell(own, state.as_ref(), behind)
    }

    /// The undo of the change that is newest in `layer`; `None` where the
    /// change is none, or leaves something to be kept: one no list makes goes
    /// with an undo that puts no workflow back only where the undone change
    /// had made it, of the state that is there again (a copy of the defaults',
    /// with what the change says in it).
    fn taken_back(&self, layer: &mut KeptLayer, left: &Left, here: bool) -> Option<(Whose, bool)> {
        let back = layer.before.first().is_some_and(|kept| self.is_now(kept));
        if self.made != MadeBy::TakenBack || (left.drawn() && !self.put && !back) {
            return None;
        }
        // A profile that follows the defaults again leaves its workflow
        // as one the lists replaced.
        let forget_left = |layer: &mut KeptLayer| {
            let is_left = |earlier: &super::Earlier| {
                let left = left.undo.workflow.as_ref();
                left.is_some_and(|left| same_workflow(left, &earlier.workflow))
            };
            if layer.earlier.as_ref().is_some_and(is_left) {
                layer.earlier = (!layer.older.is_empty()).then(|| layer.older.remove(0));
            }
        };
        if !back {
            // More changes were taken back than states are kept: what is
            // left was taken back too.
            let not_kept = layer.before.first().is_none_or(|kept| kept.after_a_gap);
            return (here && not_kept).then(|| {
                forget_left(layer);
                self.told(&layer.before)
            });
        }
        // Back where the last change began: what came of it goes, but
        // an earlier state that was brought back returns to its place.
        let undone = layer.before.remove(0);
        let whose = (whose::of_state(&undone), undone.made_anew);
        if let Some(back) = undone.brought_back {
            let at = back.place.min(layer.before.len());
            layer.before.insert(at, *back.state);
            whose::keep_few(&mut layer.before);
        } else if undone.by_restore {
            layer.before.insert(0, left.state.clone());
            whose::keep_few(&mut layer.before);
        } else {
            forget_left(layer);
        }
        Some(whose)
    }

    /// Keeps `left`, which a person changed in the layer itself, or an undo
    /// did.
    fn keep_here(&self, layer: &mut KeptLayer, left: Left) -> (Whose, bool) {
        let instead_of_drawn = self.instead_of_drawn(layer, &left);
        let mut state = left.state;
        // The state brought back leaves its place to the one it replaced:
        // the one offered, where several are alike ([`previous`]).
        // After any other change one like today's stays: undoing the changes
        // one by one passes it, and until then it isn't offered.
        let place = (self.made == MadeBy::Restored).then(|| {
            let built = |kept: &StateBefore| whose::is_built(kept) && self.is_now(kept);
            let built = layer.before.iter().position(built);
            let first = || layer.before.iter().position(|kept| self.is_now(kept));
            match state.whose {
                Some(Whose::Built) => first(),
                _ => built.or_else(first),
            }
        });
        state.brought_back = place.flatten().map(|place| {
            let mut state = layer.before.remove(place);
            // Not a chain of all that was ever brought back.
            state.brought_back = None;
            BroughtBack {
                place,
                state: Box::new(state),
            }
        });
        // A workflow the lists replaced has no place among the states.
        let is_earlier = |earlier: &super::Earlier| {
            of_layer(self.now, self.id).is_some_and(|now| same_workflow(&earlier.workflow, now))
        };
        state.by_restore = self.made == MadeBy::Restored
            && (state.brought_back.is_some()
                || layer.earlier.iter().chain(&layer.older).any(is_earlier));
        let whose = match (self.made, &state.brought_back) {
            (MadeBy::Changed, _) if instead_of_drawn && !self.gave => (Whose::Chosen, true),
            (MadeBy::Changed, _) if instead_of_drawn => (Whose::Built, true),
            (MadeBy::Changed, _) if self.gave => (Whose::Built, false),
            (MadeBy::Anew, _) => (Whose::Chosen, false),
            (_, Some(back)) => (whose::of_state(&back.state), back.state.made_anew),
            (_, None) => (self.told(&layer.before).0, instead_of_drawn),
        };
        layer.before.insert(0, state);
        whose::keep_few(&mut layer.before);
        whose
    }

    /// Whether the lists made the workflow of now, and it stands, since
    /// `left` or since one before it, in the place of one the person drew.
    fn instead_of_drawn(&self, layer: &KeptLayer, left: &Left) -> bool {
        let own = of_layer(self.now, self.id).filter(|_| holds_own(self.now, self.id));
        let by_lists = own.is_none_or(lossless) && !(self.put && self.made == MadeBy::Changed);
        // A template's, a starting picture's and one brought back were put
        // there by the person.
        let replaced = matches!(self.made, MadeBy::Changed | MadeBy::TakenBack);
        replaced && by_lists && whose::in_place_of_drawn(&left.state, &layer.before)
    }

    /// The layer's workflow in `settings` without its keys.
    fn but_the_keys(&self, settings: &AppSettings) -> Option<Value> {
        let stored = of_layer(settings, self.id)?;
        let mut workflow = bare(&Workflow::from_json(stored).ok()?);
        for exit in &mut workflow.exits {
            exit.set_keys(None);
            for step in &mut exit.steps {
                if step.action == crate::workflow::Action::PassKey {
                    step.key = None;
                }
            }
        }
        Some(workflow.to_json())
    }

    /// Keeps `left` where a change elsewhere took it away: once, as the
    /// person left it. What DanyWhere makes of it with each further change
    /// elsewhere isn't kept, so it takes no other state's place, nor is a
    /// workflow a person changed whose keys alone such a change renames
    /// ([`super::keep_changed`]); one it changes otherwise is kept once too.
    fn keep_from_elsewhere(&self, layer: &mut KeptLayer, mut left: Left) -> (Whose, bool) {
        let whose = left.state.whose.unwrap_or(Whose::Chosen);
        let changed = |settings: &AppSettings| {
            holds_own(settings, self.id)
                && of_layer(settings, self.id).is_some_and(|stored| !lossless(stored))
        };
        let both = changed(self.before) && changed(self.now);
        if both && self.but_the_keys(self.before) == self.but_the_keys(self.now) {
            return (whose, left.made_anew);
        }
        if both {
            let once = |kept: &StateBefore| kept.extra.contains_key(FROM_ELSEWHERE);
            if layer.before.first().is_some_and(once) {
                return (whose, left.made_anew);
            }
            let extra = &mut left.state.extra;
            extra.insert(FROM_ELSEWHERE.to_string(), Value::Bool(true));
        }
        let first = layer.before.first();
        // Back at what the person left, by a change that is no undo: it
        // stays among the states, for the undo of the change before.
        let back = first.filter(|kept| self.is_now(kept)).map(whose::of_state);
        let kept_already = first
            .and_then(|kept| read_state(&kept.state))
            .is_some_and(|kept| {
                let same = match (&kept.workflow, &left.undo.workflow) {
                    (Some(kept), Some(left)) => same_workflow(kept, left),
                    (kept, left) => kept.is_none() && left.is_none(),
                };
                same && same_beside_workflow(&kept, &left.undo)
            });
        let left_anew = left.made_anew;
        if !left.made_anew && !kept_already {
            layer.before.insert(0, left.state);
            whose::keep_few(&mut layer.before);
        }
        match back {
            // Still theirs, with what the change elsewhere says in it.
            _ if both => (whose, left_anew),
            // One a person changed is gone, and what came in its place is
            // DanyWhere's, also where it is what they had before that one.
            _ if changed(self.before) => (Whose::Chosen, true),
            Some(whose) => (whose, false),
            // One its lists made goes on as they make it now.
            None => (whose, true),
        }
    }
}

/// The mark of a state kept because a change elsewhere went into the workflow
/// the person had drawn: the next such one keeps none.
const FROM_ELSEWHERE: &str = "from_elsewhere";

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
        whose_now: None,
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
    whose: Whose,
    /// DanyWhere made it anew ([`StateBefore::made_anew`]).
    made_anew: bool,
    /// An earlier state, brought back, replaced it.
    by_restore: bool,
    /// Something replaced it as a whole ([`StateBefore::replaced_whole`]).
    whole: bool,
    brings: Brings,
}

impl Previous {
    fn seen(&self) -> Seen {
        Seen {
            whose: self.whose,
            made_anew: self.made_anew,
            drawn: self.workflow().is_some_and(|workflow| !lossless(workflow)),
            follows: self.workflow().is_none(),
            whole: self.whole,
        }
    }

    /// The workflow it brings back; `None` for a profile that then follows
    /// the defaults' again.
    pub fn workflow(&self) -> Option<&Value> {
        match &self.brings {
            Brings::State(state, _) => state.workflow.as_ref(),
            Brings::Workflow(workflow) => Some(workflow),
        }
    }
}

/// What was replaced last in layer `id` and can be brought back, of all that
/// is kept and would change something: right after a state was brought back
/// the one it replaced, else what the person had before something replaced
/// it as a whole ([`whose::replaced_whole`]), however much they changed bit
/// by bit since. Where nothing did, beside a workflow a person built there
/// ([`Whose`]) the newest state, beside any other the newest one they built;
/// one DanyWhere made anew only where there is no other. `None` where nothing
/// is kept, or the layer isn't there.
pub fn previous(
    settings: &AppSettings,
    kept: Option<&Kept>,
    id: &str,
    platform: KeyPlatform,
) -> Option<Previous> {
    of_layer(settings, id)?;
    let mut layer = kept?.layers.get(id)?.clone();
    let templates = Templates::of(settings, platform);
    whose::fill_in(&mut layer, &templates);
    let layer = &layer;
    let states = in_order(layer, &templates);
    let first = |of: &dyn Fn(&Previous) -> bool| {
        let mut states = states.iter().filter(|state| of(state));
        states.find(|state| !changes_nothing(settings, state, id, platform))
    };
    let changes = |state: &Previous| !changes_nothing(settings, state, id, platform);
    if let Some(back) = states.first().filter(|state| state.by_restore) {
        if changes(back) {
            return Some(back.clone());
        }
    }
    let now = whose::of_now(settings, Some(layer), id, &templates);
    let seen: Vec<Seen> = states.iter().map(Previous::seen).collect();
    if let Some(at) = whose::replaced_whole(now, &seen, &|at| changes(&states[at])) {
        return Some(states[at].clone());
    }
    let built = match now {
        // Lists the person changed themselves are theirs too, but only
        // beside what they built after that.
        (Whose::Built, false) => first(&|state| !state.made_anew || state.whose == Whose::Built),
        _ => first(&|state| !state.made_anew && state.whose == Whose::Built),
    };
    built
        .or_else(|| first(&|state| !state.made_anew))
        .or_else(|| first(&|_| true))
        .cloned()
}

/// All that `layer` keeps, newest first. The states are in the order the
/// changes were made in, whatever the clock said then. A workflow the lists
/// replaced goes among them by its time, where a state counts as no earlier
/// than the ones before it, and not at all where a state holds the same
/// workflow, which has its lists too; one kept without its time is from before
/// states were kept. A value that doesn't read stays in the file alone: nothing
/// could bring it back, and it would stand before one that can come back.
fn in_order(layer: &KeptLayer, templates: &Templates) -> Vec<Previous> {
    let named = |value: &Value| {
        let digest = Sha256::digest(value.to_string().as_bytes());
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    };
    let mut found: Vec<Previous> = layer
        .before
        .iter()
        .enumerate()
        .filter_map(|(place, kept)| {
            Some(Previous {
                id: named(&kept.state),
                at_ms: kept.at_ms,
                whose: whose::of_state(kept),
                made_anew: kept.made_anew && !(place == 0 && kept.by_restore),
                by_restore: kept.by_restore,
                whole: kept.by_restore || kept.replaced_whole,
                brings: Brings::State(read_state(&kept.state)?, kept.names_left.clone()),
            })
        })
        .collect();
    let replaced =
        layer.earlier.iter().chain(&layer.older).filter(|earlier| {
            !matches!(Stored::read(&earlier.workflow), Stored::Unreadable { .. })
        });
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
                whose: templates.tell(Some(&earlier.workflow), None, &[]).0,
                made_anew: false,
                by_restore: false,
                whole: true,
                brings: Brings::Workflow(earlier.workflow.clone()),
            },
        );
    }
    found
}

/// Keeps the workflows the lists replaced, `older`, at [`OLDER_KEPT`]: the
/// oldest that is among `states` too goes first, since those come with their
/// lists, then the oldest.
pub(super) fn keep_few_older(older: &mut Vec<super::Earlier>, states: &[StateBefore]) {
    let states: Vec<Value> = states
        .iter()
        .filter_map(|kept| read_state(&kept.state)?.workflow)
        .collect();
    while older.len() > OLDER_KEPT {
        let is_state = |earlier: &super::Earlier| {
            let mut states = states.iter();
            states.any(|state| same_workflow(state, &earlier.workflow))
        };
        let last = older.len() - 1;
        older.remove(older.iter().rposition(is_state).unwrap_or(last));
    }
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
    let then = check_names::brought_back(then.clone(), values.word_list_llm_check);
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
            put_state(&mut next, &state, true, platform)?;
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
            .triggers()
            .filter(|exit| exit.on != On::Command)
            .filter_map(|exit| exit.keys.map(str::to_string))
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
/// they make and its lists are its own. Refused where the layer is gone, or
/// where it notes no entries its exits stand for and the lists are no
/// longer those it was made from (`previous-stands-for-nothing`).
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
    let made = making.made_after(&values, Some(earlier));
    // The switch stays as it is, and its ends follow it (`put_state`).
    let switch = values.word_list_llm_check;
    let stored = check_names::brought_back(earlier.clone(), switch);
    let workflow = match Workflow::from_json(&stored) {
        Ok(workflow) => workflow,
        Err(_) => return Err(Refused::new("previous-of-a-newer-version")),
    };
    let more = super::told_by_lists::remembers(&workflow);
    if !more && same_but_for_numbers(&whole(&bare(&workflow)), &whole(&bare(&made.workflow))) {
        put_as_lists_say(&mut settings, id, &made, &making)?;
        return Ok(settings);
    }
    // Its exits stand for the entries it notes, whatever the lists'
    // numbering is now; one that notes none, by their ids, only in the
    // lists it was made from: in others the same id may be another entry's
    // exit.
    let back = if noted_origins(&workflow).is_none()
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
    let next = brought_back(settings, &previous, id, platform)?;
    let undo = undo.noting_unsettled(settings, &next, platform);
    *settings = next;
    Ok(undo)
}

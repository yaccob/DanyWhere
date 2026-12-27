//! DanyWhere: taking back a change that took a value away ("Undo", for the
//! ten seconds the window offers it): a profile's own value or entry reset to
//! the default, and the default replaced by "Change the Default Instead". The
//! change stores at once, so it stays when DanyWhere quits meanwhile; what
//! "Undo" needs goes to the window as [`TakenValues`] and comes back with it.
//!
//! [`TakenValues::between`] compares the layers before and after the stored
//! change, value by value and in lists entry by entry, so nothing the change
//! did beside its own value is missed: a switched-off entry the defaults lost,
//! an effort a new model doesn't take, a workflow the lists replaced.
//! [`take_back`] puts back each of them that still is as the change left it,
//! never the whole settings from before: whatever was set, added or removed
//! since stays. Where the default was set anew since, the profile that gave
//! it its value stays as it is too.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use super::{
    assemble, commit, defaults_fields, entries, field_names, find, from_fields, had_off, list_key,
    propagate, to_fields, validate, EntryKey, Fields, OwnEntries, Scope, LIST_FIELDS,
};
use crate::append_text::KeyPlatform;
use crate::back_in_place::{in_order, place, with_earlier};
use crate::profiles::{self, Profile, ProfileValues, DEFAULT_PROFILE_ID, WORKFLOW_FIELD};
use crate::prompt_library::{normalize_orders, PromptOrderEntry};
use crate::settings::secrets::WindowMarks;
use crate::settings::AppSettings;
use crate::workflow::stored::{
    brought_beside, copies_theirs, follow_with_their_switch, holds_own, keep_changed, lossless,
    same_lists, same_workflow, settle_after_change, NotedOwn,
};

const ORDER: &str = "post_process_prompt_order";
const API_KEYS: &str = "post_process_api_keys";
const ACTIVE_LIST: &str = "active_word_list_id";
const CHECK_SWITCH: &str = "word_list_llm_check";

/// The values a workflow is made from.
const BESIDE: [&str; 6] = [
    "start_keys",
    "hold_keys",
    "end_keys",
    "instruction_keys",
    "post_process_mode",
    CHECK_SWITCH,
];

/// What a layer holds of a value or of an entry of a list.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Held {
    /// Nothing of its own: a profile follows the defaults, the defaults don't
    /// have the entry.
    Nothing,
    /// The defaults' value, or a profile's own.
    Value { value: Value },
    /// A profile switched the defaults' entry off.
    Off,
}

/// A value, or an entry of a list, a change left another way.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct TakenItem {
    pub scope: Scope,
    pub field: String,
    pub entry: Option<String>,
    pub before: Held,
    pub after: Held,
    /// `before` passed the checks of its field then, and has to again; one
    /// that didn't comes back all the same.
    pub checked: bool,
}

/// The ids of a list in a layer before a change, in their order, with those
/// taken before it that may still come back.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct ListOrder {
    pub scope: Scope,
    pub field: String,
    pub ids: Vec<String>,
}

/// A workflow of its own a layer lost by a change, or has another way since.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct TakenWorkflow {
    pub scope: Scope,
    pub before: Value,
    /// What the change left where that says more than the lists.
    pub after: Option<Value>,
    /// The values the workflow stood beside.
    pub beside: Value,
}

/// What a change took, for [`take_back`].
#[derive(Serialize, Deserialize, Clone, PartialEq, Default, Type)]
pub struct TakenValues {
    pub items: Vec<TakenItem>,
    pub orders: Vec<ListOrder>,
    pub workflows: Vec<TakenWorkflow>,
    /// What a change of the defaults noted as own in the profiles beside it
    /// ([`NotedOwn`]): a workflow stored as one a person changed, or one a
    /// profile that followed got. It goes with the change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub noted: Option<Value>,
    /// What a profile that came back since holds as its own beside this
    /// change ([`RestoredProfile::held`](crate::profiles::RestoredProfile)):
    /// it follows the defaults there again once they are what it holds. The
    /// window adds them.
    #[serde(default)]
    pub held: Vec<TakenItem>,
    /// The orders of profiles' lists that came back since, which another
    /// order of the defaults' entries stands in the way of while this change
    /// does. The window adds them, the oldest last.
    #[serde(default)]
    pub moved: Vec<ListOrder>,
    /// With a change of the defaults' switch of the names' check: the
    /// profiles that held a workflow of their own before it, and so hold it
    /// after it too.
    #[serde(default)]
    pub holding: Vec<String>,
}

/// The values may be a key or a person's words: only how many there are.
impl std::fmt::Debug for TakenValues {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TakenValues")
            .field("items", &self.items.len())
            .field("workflows", &self.workflows.len())
            .finish()
    }
}

/// The values of a layer and what a profile holds of them as its own.
struct Layer<'a> {
    scope: Scope,
    fields: Fields,
    profile: Option<&'a Profile>,
}

/// The defaults, then every profile.
fn layers(settings: &AppSettings) -> Vec<Layer<'_>> {
    let defaults = Layer {
        scope: Scope::Defaults,
        fields: defaults_fields(settings),
        profile: None,
    };
    std::iter::once(defaults)
        .chain(settings.profiles.iter().map(of_profile))
        .collect()
}

fn of_profile(profile: &Profile) -> Layer<'_> {
    Layer {
        scope: scope_of(profile),
        fields: to_fields(&profile.values),
        profile: Some(profile),
    }
}

fn scope_of(profile: &Profile) -> Scope {
    Scope::Profile {
        id: profile.id.clone(),
    }
}

impl Layer<'_> {
    fn held(&self, field: &str, entry: Option<&str>) -> Held {
        let value = |value: Option<&Value>| match value {
            Some(value) => Held::Value {
                value: value.clone(),
            },
            None => Held::Nothing,
        };
        let (Some(id), Some(key)) = (entry, list_key(LIST_FIELDS, field)) else {
            let own = self.profile.is_none_or(|p| p.own.contains(field));
            return value(self.fields.get(field).filter(|_| own));
        };
        let list = entries(key, self.fields.get(field));
        let Some(profile) = self.profile else {
            return value(find(&list, id));
        };
        match profile.own_entries.get(field) {
            Some(held) if held.own.contains(id) => value(find(&list, id)),
            Some(held) if held.off.contains(id) => Held::Off,
            _ => Held::Nothing,
        }
    }

    /// The value the layer has, its own or not.
    fn has(&self, field: &str, entry: Option<&str>) -> Held {
        let all = Layer {
            scope: self.scope.clone(),
            fields: self.fields.clone(),
            profile: None,
        };
        all.held(field, entry)
    }

    /// The ids of the entries of `field` the layer has or switched off.
    fn ids(&self, field: &str, key: EntryKey) -> Vec<String> {
        let list = entries(key, self.fields.get(field));
        let off = self.profile.and_then(|p| p.own_entries.get(field));
        let off = off.into_iter().flat_map(|held| held.off.iter().cloned());
        list.into_iter().map(|(id, _)| id).chain(off).collect()
    }

    /// The workflow the layer holds itself.
    fn workflow(&self) -> Option<&Value> {
        let own = self.profile.is_none_or(|p| p.own.contains(WORKFLOW_FIELD));
        let stored = self.fields.get(WORKFLOW_FIELD).filter(|_| own);
        stored.filter(|stored| !stored.is_null())
    }
}

impl TakenValues {
    /// What the change from `before` to `after`, as `settings::update` answers
    /// them, took from the defaults and the profiles, with the workflows
    /// settled as the store settles them. `earlier`: the orders the changes before
    /// it remember that can still be taken back, so that two entries find
    /// their places in whichever order they come back.
    pub fn between(
        before: &AppSettings,
        after: &AppSettings,
        earlier: &[ListOrder],
        platform: KeyPlatform,
    ) -> Self {
        let mut taken = Self::default();
        let mut after = after.clone();
        let _ = super::route_flat(&mut after);
        keep_changed(before, &mut after, platform);
        let _ = settle_after_change(&mut after, platform, None);
        let noted = NotedOwn::by(before, &after);
        let after = layers(&after);
        for was in layers(before) {
            if let Some(is) = after.iter().find(|is| is.scope == was.scope) {
                taken.note(before, &was, is, earlier);
            }
        }
        let switched =
            |item: &TakenItem| item.is_in(&Scope::Defaults) && item.field == CHECK_SWITCH;
        if taken.items.iter().any(switched) {
            let ids = before.profiles.iter().map(|profile| &profile.id);
            taken.holding = ids.filter(|id| holds_own(before, id)).cloned().collect();
        }
        if !taken.is_empty() && !noted.is_empty() {
            taken.noted = serde_json::to_value(noted).ok();
        }
        taken
    }

    fn note(&mut self, before: &AppSettings, was: &Layer, is: &Layer, earlier: &[ListOrder]) {
        for field in field_names().iter().filter(|name| *name != WORKFLOW_FIELD) {
            let known = self.items.len();
            let Some(key) = list_key(LIST_FIELDS, field) else {
                self.note_item(before, was, is, field, None);
                continue;
            };
            let mut ids = was.ids(field, key);
            ids.extend(is.ids(field, key));
            let mut seen = BTreeSet::new();
            for id in ids.iter().filter(|id| seen.insert(id.as_str())) {
                self.note_item(before, was, is, field, Some(id));
            }
            let moved = common(&was.ids(field, key), &is.ids(field, key))
                != common(&is.ids(field, key), &was.ids(field, key));
            if (self.items.len() > known || moved) && matches!(key, EntryKey::Property(_)) {
                self.orders.push(order_before(was, field, key, earlier));
            }
        }
        let Some(stored) = was.workflow() else {
            return;
        };
        let left = is.workflow();
        // One that stayed beside other lists may not fit beside those of
        // before once they are back, so it is noted there too.
        let beside_the_same = || {
            let mut lists = BESIDE.iter().filter(|field| **field != CHECK_SWITCH);
            lossless(stored) || lists.all(|field| was.fields.get(*field) == is.fields.get(*field))
        };
        if left.is_some_and(|left| same_workflow(stored, left)) && beside_the_same() {
            return;
        }
        let mut beside = was.fields.clone();
        beside.retain(|field, _| BESIDE.contains(&field.as_str()));
        self.workflows.push(TakenWorkflow {
            scope: was.scope.clone(),
            before: stored.clone(),
            after: left.filter(|left| !lossless(left)).cloned(),
            beside: Value::Object(beside),
        });
    }

    fn note_item(
        &mut self,
        settings: &AppSettings,
        was: &Layer,
        is: &Layer,
        field: &str,
        entry: Option<&str>,
    ) {
        let (before, after) = (was.held(field, entry), is.held(field, entry));
        if before == after {
            return;
        }
        self.items.push(TakenItem {
            scope: was.scope.clone(),
            field: field.to_string(),
            entry: entry.map(str::to_string),
            checked: passes(settings, &was.fields, field, entry).is_ok(),
            before,
            after,
        });
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.workflows.is_empty()
    }

    /// Only what it took from profile `id`.
    pub fn of_profile(&self, id: &str) -> Self {
        let its = |scope: &Scope| matches!(scope, Scope::Profile { id: of } if of == id);
        let mut part = self.clone();
        part.items.retain(|item| its(&item.scope));
        part.orders.retain(|order| its(&order.scope));
        part.workflows.retain(|workflow| its(&workflow.scope));
        part.held.retain(|item| its(&item.scope));
        part.moved.retain(|order| its(&order.scope));
        let noted = self.noted.as_ref().and_then(|noted| noted.get(id));
        part.noted = noted.map(|noted| serde_json::json!({ id: noted }));
        part
    }

    /// Takes back in `next` what the change noted in the profiles, where
    /// that is still so in `now`; the defaults have their values from before
    /// the change again.
    fn take_noted_back(&self, now: &AppSettings, next: &mut AppSettings, platform: KeyPlatform) {
        let noted = self.noted.clone().map(serde_json::from_value);
        if let Some(Ok(noted)) = noted {
            NotedOwn::take_back(&noted, now, next, platform);
        }
    }

    /// The layers it is about, `default` for the defaults.
    pub fn layers(&self) -> Vec<&str> {
        let items = self.items.iter().map(|item| &item.scope);
        let scopes = items.chain(self.workflows.iter().map(|one| &one.scope));
        let layer = |scope| match scope {
            &Scope::Defaults => DEFAULT_PROFILE_ID,
            Scope::Profile { id } => id.as_str(),
        };
        scopes.map(layer).collect()
    }

    /// As the window may see it: a mark in place of each API key.
    pub fn hidden(mut self, marks: &WindowMarks) -> Self {
        self.items.retain_mut(|item| {
            item.each_key(|key| {
                Some(if key.is_empty() {
                    key
                } else {
                    marks.mark(&key)
                })
            })
        });
        self
    }

    /// As it was before [`Self::hidden`]; an item with a mark nobody gave out
    /// is left out.
    pub fn revealed(mut self, marks: &WindowMarks) -> Self {
        self.items
            .retain_mut(|item| item.each_key(|key| marks.meant(None, &key)));
        self
    }
}

impl TakenItem {
    /// Replaces each API key in it; whether `with` had one for each.
    fn each_key(&mut self, with: impl Fn(String) -> Option<String>) -> bool {
        if self.field != API_KEYS {
            return true;
        }
        for held in [&mut self.before, &mut self.after] {
            if let Held::Value {
                value: Value::String(key),
            } = held
            {
                match with(std::mem::take(key)) {
                    Some(other) => *key = other,
                    None => return false,
                }
            }
        }
        true
    }

    fn is_in(&self, scope: &Scope) -> bool {
        self.scope == *scope
    }

    /// Whether the change took something here, and didn't only add it.
    fn lost(&self) -> bool {
        self.scope == Scope::Defaults || self.before != Held::Nothing
    }
}

/// The ids of `order` that `other` has too.
fn common(order: &[String], other: &[String]) -> Vec<String> {
    let there = order.iter().filter(|id| other.contains(id));
    there.cloned().collect()
}

fn order_before(was: &Layer, field: &str, key: EntryKey, earlier: &[ListOrder]) -> ListOrder {
    let now = entries(key, was.fields.get(field));
    let now = now.into_iter().map(|(id, _)| id).collect();
    let before = earlier
        .iter()
        .rev()
        .find(|order| order.scope == was.scope && order.field == field);
    let before = before.map_or(&[][..], |order| order.ids.as_slice());
    ListOrder {
        scope: was.scope.clone(),
        field: field.to_string(),
        ids: in_order(
            with_earlier(now, before, String::as_str),
            before,
            String::as_str,
        ),
    }
}

/// The field's own checks for the values `fields` of a layer.
fn passes(
    settings: &AppSettings,
    fields: &Fields,
    field: &str,
    entry: Option<&str>,
) -> Result<(), String> {
    // A choice of a list that is gone counts as none until it is back.
    if field == ACTIVE_LIST {
        return Ok(());
    }
    let mut values = from_fields(fields.clone())?;
    validate(settings, &mut values, field, entry)
}

fn prompts_of(value: &Value) -> Vec<PromptOrderEntry> {
    serde_json::from_value(value.clone()).unwrap_or_default()
}

/// Whether two values are the same but for how the window writes a number:
/// JavaScript has one kind, so 1.0 comes back as 1. The settings hold floats
/// as `f32`.
fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) if x.is_f64() || y.is_f64() => {
            x.as_f64().map(|x| x as f32) == y.as_f64().map(|y| y as f32)
        }
        _ => a == b,
    }
}

/// Whether `now` is what the change left, `after`. Of the prompts' order the
/// prompts both know count: one added or deleted since is in every order.
fn is_left(field: &str, after: &Held, now: &Held) -> bool {
    let (ORDER, Held::Value { value: after }, Held::Value { value: now }) = (field, after, now)
    else {
        return match (after, now) {
            (Held::Value { value: after }, Held::Value { value: now }) => same_value(after, now),
            _ => after == now,
        };
    };
    let (after, now) = (prompts_of(after), prompts_of(now));
    let common = |order: &[PromptOrderEntry], other: &[PromptOrderEntry]| {
        let known = |entry: &&PromptOrderEntry| other.iter().any(|one| one.id == entry.id);
        order.iter().filter(known).cloned().collect::<Vec<_>>()
    };
    common(&after, &now) == common(&now, &after)
}

/// The items of `taken` that still are in `settings` as the change left them.
fn still_there<'a>(settings: &AppSettings, taken: &'a TakenValues) -> Vec<&'a TakenItem> {
    let now = layers(settings);
    let defaults = &now[0];
    let is_still = |item: &TakenItem| {
        let layer = now.iter().find(|layer| layer.scope == item.scope);
        layer.is_some_and(|layer| {
            let held = layer.held(&item.field, item.entry.as_deref());
            is_left(&item.field, &item.after, &held)
        })
    };
    let value = |item: &TakenItem| (item.field.clone(), item.entry.clone());
    let (of_defaults, of_profiles): (Vec<_>, Vec<_>) = taken
        .items
        .iter()
        .partition(|item| item.is_in(&Scope::Defaults));
    let (mut back, set_since): (Vec<_>, Vec<_>) =
        of_defaults.into_iter().partition(|item| is_still(item));
    let set_since: Vec<_> = set_since.into_iter().map(value).collect();
    // An entry can be switched off only where the defaults have it.
    let comes = |item: &TakenItem| {
        let with_defaults = back.iter().any(|other| value(other) == value(item));
        with_defaults || defaults.held(&item.field, item.entry.as_deref()) != Held::Nothing
    };
    let of_profiles: Vec<_> = of_profiles
        .into_iter()
        .filter(|item| !set_since.contains(&value(item)) && is_still(item))
        .filter(|item| item.before != Held::Off || comes(item))
        .collect();
    back.extend(of_profiles);
    if back.iter().any(|item| item.lost()) {
        back
    } else {
        Vec::new()
    }
}

/// Whether the workflow `taken` still has its place in `settings`: none a
/// person changed since is there.
fn has_place(settings: &AppSettings, taken: &TakenWorkflow) -> bool {
    let layers = layers(settings);
    let Some(layer) = layers.iter().find(|layer| layer.scope == taken.scope) else {
        return false;
    };
    match layer.workflow() {
        Some(now) if !lossless(now) => {
            let left = taken.after.as_ref();
            left.is_some_and(|left| same_workflow(left, now))
                || layer.profile.is_some_and(|p| copies_theirs(settings, p))
        }
        _ => true,
    }
}

/// Whether all the change took was that profiles had entries switched off
/// which the defaults don't have by now: without those their workflows still
/// come back.
fn only_what_is_gone(settings: &AppSettings, taken: &TakenValues) -> bool {
    let layers = layers(settings);
    let is_gone = |item: &TakenItem| {
        let entry = item.entry.as_deref();
        let layer = layers.iter().find(|layer| layer.scope == item.scope);
        item.before == Held::Off
            && layers[0].held(&item.field, entry) == Held::Nothing
            && layer.is_some_and(|layer| layer.held(&item.field, entry) == Held::Nothing)
    };
    taken.items.iter().filter(|item| item.lost()).all(is_gone)
}

/// Whether "Undo" of `taken` would bring anything back now.
pub fn can_take_back(settings: &AppSettings, taken: &TakenValues) -> bool {
    if taken.items.iter().any(TakenItem::lost) {
        let back = !still_there(settings, taken).is_empty();
        if back || !only_what_is_gone(settings, taken) {
            return back;
        }
    }
    let mut workflows = taken.workflows.iter();
    workflows.any(|workflow| has_place(settings, workflow))
}

/// Puts back what a change took (module comment); refused, with nothing
/// changed, where a value doesn't fit what was set since, such as a
/// combination another shortcut has by now.
///
/// `owed`: the workflows of changes taken back before this one that didn't fit
/// beside the lists while this one stood; each has its place beside exactly
/// the lists it stood beside, in whichever order.
pub fn take_back(
    settings: &mut AppSettings,
    taken: &TakenValues,
    owed: &[TakenWorkflow],
    platform: KeyPlatform,
) -> Result<(), String> {
    if !can_take_back(settings, taken) {
        return Ok(());
    }
    let items = still_there(settings, taken);
    let left = settings.clone();
    commit(settings, |s| {
        let order = |scope: &Scope, field: &str| {
            let of = |order: &&ListOrder| order.scope == *scope && order.field == field;
            taken
                .orders
                .iter()
                .find(of)
                .map_or(&[][..], |o| o.ids.as_slice())
        };
        let mut fields = defaults_fields(s);
        for item in items.iter().filter(|item| item.is_in(&Scope::Defaults)) {
            put(&mut fields, item, order(&item.scope, &item.field), true);
        }
        s.default_values = Some(from_fields(fields)?);
        for profile in &mut s.profiles {
            let scope = scope_of(profile);
            let mut fields = to_fields(&profile.values);
            // One imported since the change remembers itself what it has off.
            for item in items.iter().filter(|item| item.is_in(&Scope::Defaults)) {
                stay_off(profile, item);
            }
            for item in items.iter().filter(|item| item.is_in(&scope)) {
                put(&mut fields, item, order(&scope, &item.field), false);
                hold(profile, item);
            }
            let orders = taken.orders.iter().chain(&taken.moved);
            for order in orders.filter(|order| order.scope == scope) {
                sort_as_before(&mut fields, order);
            }
            profile.values = from_fields(fields)?;
        }
        propagate(s);
        normalize_orders(s);
        for workflow in owed.iter().filter(|owed| !lossless(&owed.before)) {
            let settings = s.clone();
            put_workflow(s, workflow, |then, now| {
                let same = same_lists(&in_one_order(then), &in_one_order(now));
                same.then(|| brought_beside(&settings, &workflow.before, then, now, platform))
                    .flatten()
            });
        }
        for workflow in &taken.workflows {
            let settings = s.clone();
            put_workflow(s, workflow, |then, now| {
                let before = &workflow.before;
                // One the lists make is made of those of now, or a profile
                // that followed the defaults' changed one since would hold a
                // copy of that (`keep_changed`).
                brought_beside(&settings, before, then, now, platform)
                    .or_else(|| lossless(before).then(|| before.clone()))
            });
        }
        follow_again(s, &taken.held);
        taken.take_noted_back(&left, s, platform);
        follow_with_their_switch(&left, s, &taken.holding);
        for layer in layers(s) {
            let checked = |item: &&&TakenItem| item.checked && item.is_in(&layer.scope);
            for item in items.iter().filter(checked) {
                passes(s, &layer.fields, &item.field, item.entry.as_deref())?;
            }
        }
        Ok(())
    })
}

/// `values` with each list a workflow is made from in the order of its ids.
fn in_one_order(values: &ProfileValues) -> ProfileValues {
    let mut values = values.clone();
    values.start_keys.sort_by(|a, b| a.id.cmp(&b.id));
    values.hold_keys.sort_by(|a, b| a.id.cmp(&b.id));
    values.end_keys.sort_by(|a, b| a.id.cmp(&b.id));
    values.instruction_keys.sort_by(|a, b| a.id.cmp(&b.id));
    values
}

/// [`take_back`] of the change `taken` in profile `id`, which was deleted when
/// the change was taken back and is there again. What was noted in it goes
/// also where none of its values has to come back: beside the defaults'
/// values from before it already holds its own.
pub fn take_back_in_restored(
    settings: &mut AppSettings,
    taken: &TakenValues,
    id: &str,
    platform: KeyPlatform,
) -> Result<(), String> {
    let its = taken.of_profile(id);
    take_back(settings, &its, &[], platform)?;
    follow_again(settings, &its.held);
    let now = settings.clone();
    its.take_noted_back(&now, settings, platform);
    Ok(())
}

/// The lists of `now` whose entries stand in another order than in `before`,
/// the same profile, as they stood there, for [`TakenValues::moved`].
pub fn moved_lists(before: &Profile, now: &Profile) -> Vec<ListOrder> {
    let (was, is) = (of_profile(before), of_profile(now));
    let lists = LIST_FIELDS.iter();
    let lists = lists.filter(|list| matches!(list.key, EntryKey::Property(_)));
    lists
        .filter_map(|list| {
            let (ids, now) = (was.ids(list.field, list.key), is.ids(list.field, list.key));
            (common(&ids, &now) != common(&now, &ids)).then(|| ListOrder {
                scope: is.scope.clone(),
                field: list.field.to_string(),
                ids,
            })
        })
        .collect()
}

/// Couples what a profile that came back held as its own beside changed
/// defaults (`held`) to them again, wherever they are what it holds by now.
fn follow_again(settings: &mut AppSettings, held: &[TakenItem]) {
    let defaults = Layer {
        scope: Scope::Defaults,
        fields: defaults_fields(settings),
        profile: None,
    };
    for item in held {
        let entry = item.entry.as_deref();
        let theirs = defaults.held(&item.field, entry);
        let mut profiles = settings.profiles.iter_mut();
        let Some(profile) = profiles.find(|profile| item.is_in(&scope_of(profile))) else {
            continue;
        };
        if item.after == Held::Off {
            if theirs == Held::Nothing {
                never_had_off(profile, item);
            }
            continue;
        }
        if !is_left(&item.field, &item.after, &theirs) {
            continue;
        }
        let now = of_profile(profile).held(&item.field, entry);
        if is_left(&item.field, &item.after, &now) {
            hold(profile, item);
        }
    }
}

/// Forgets that `profile` had the entry of `item` switched off, which it only
/// had while the defaults had the entry around its coming back.
fn never_had_off(profile: &mut Profile, item: &TakenItem) {
    let held = profile.own_entries.get_mut(&item.field);
    let (Some(held), Some(id)) = (held, &item.entry) else {
        return;
    };
    held.off.remove(id);
    held.gone.remove(id);
    if *held == OwnEntries::default() {
        profile.own_entries.remove(&item.field);
    }
}

/// `profile`, which was deleted and comes back with a workflow a person
/// changed, as it was before the changes `taken`, taken back while it was gone
/// in that order: the values it followed the defaults in, which went with
/// them, and its own. Of a change beside which its workflow wouldn't stay what
/// it is, it keeps the values.
pub fn follow_back(
    settings: &AppSettings,
    profile: &mut Profile,
    taken: &[TakenValues],
    platform: KeyPlatform,
) {
    let scope = scope_of(profile);
    for one in taken {
        let Some(stored) = profile.values.workflow.as_ref().filter(|w| !lossless(w)) else {
            return;
        };
        let layer = of_profile(profile);
        let mut back = profile.clone();
        let mut fields = to_fields(&profile.values);
        let items = one.items.iter();
        for item in items.filter(|item| BESIDE.contains(&item.field.as_str())) {
            let (field, entry) = (item.field.as_str(), item.entry.as_deref());
            let held = layer.held(field, entry);
            let followed = item.is_in(&Scope::Defaults)
                && held == Held::Nothing
                && is_left(field, &item.after, &layer.has(field, entry));
            // One it followed is the defaults' again by itself.
            let its = item.is_in(&scope) && item.lost() && is_left(field, &item.after, &held);
            if !followed && !its {
                continue;
            }
            let of = |order: &&ListOrder| order.scope == item.scope && order.field == item.field;
            let order = one.orders.iter().find(of);
            put(&mut fields, item, order.map_or(&[], |o| &o.ids), false);
            if its {
                hold(&mut back, item);
            }
        }
        for order in one.orders.iter().filter(|order| order.scope == scope) {
            sort_as_before(&mut fields, order);
        }
        let Ok(mut values) = from_fields(fields) else {
            continue;
        };
        values.workflow = brought_beside(settings, stored, &profile.values, &values, platform);
        if values.workflow.is_some() {
            back.values = values;
            *profile = back;
        }
    }
}

/// The workflow a person changed in profile `id`, which came back holding the
/// values `then` and whose lists may stand in another order by now, noted
/// beside them as they are, as a change of them keeps it
/// (`workflow::stored::keep_changed`).
pub fn keep_beside(
    settings: &mut AppSettings,
    id: &str,
    then: &ProfileValues,
    platform: KeyPlatform,
) {
    let Some(stored) = then.workflow.as_ref().filter(|stored| !lossless(stored)) else {
        return;
    };
    let mut profiles = settings.profiles.iter();
    let Some(at) = profiles.position(|profile| profile.id == id) else {
        return;
    };
    let now = &settings.profiles[at].values;
    if let Some(kept) = brought_beside(settings, stored, then, now, platform) {
        settings.profiles[at].values.workflow = Some(kept);
    }
}

/// What `now` holds as its own that `before`, the same profile, followed the
/// defaults in, for [`TakenValues::held`].
pub fn newly_held(before: &Profile, now: &Profile) -> Vec<TakenItem> {
    let (was, is) = (of_profile(before), of_profile(now));
    let mut held = Vec::new();
    for field in BESIDE {
        let ids = match list_key(LIST_FIELDS, field) {
            Some(key) => is.ids(field, key).into_iter().map(Some).collect(),
            None => vec![None],
        };
        for entry in ids {
            let after = is.held(field, entry.as_deref());
            // One switched off would stay noted as such once the defaults
            // don't have it any more, unless it was noted before.
            let noted = entry.as_ref().is_some_and(|id| had_off(before, field, id));
            if after != Held::Nothing
                && was.held(field, entry.as_deref()) == Held::Nothing
                && !noted
            {
                held.push(TakenItem {
                    scope: scope_of(now),
                    field: field.to_string(),
                    entry,
                    before: Held::Nothing,
                    after,
                    checked: false,
                });
            }
        }
    }
    held
}

/// [`take_back`] of several changes shown as one, made one after the other:
/// the last first, and all of them or none.
pub fn take_all_back(
    settings: &mut AppSettings,
    taken: &[TakenValues],
    owed: &[TakenWorkflow],
    platform: KeyPlatform,
) -> Result<(), String> {
    let mut next = settings.clone();
    let mut owed = owed.to_vec();
    for one in taken.iter().rev() {
        take_back(&mut next, one, &owed, platform)?;
        owed.extend(one.workflows.iter().cloned());
    }
    *settings = next;
    Ok(())
}

/// Sets `item`'s value in `fields` to what it was, an entry at its place in
/// `order`.
fn put(fields: &mut Fields, item: &TakenItem, order: &[String], in_defaults: bool) {
    let field = item.field.as_str();
    let (Some(id), Some(key)) = (item.entry.as_deref(), list_key(LIST_FIELDS, field)) else {
        if let Held::Value { value } = &item.before {
            let mut value = value.clone();
            if field == ORDER && in_defaults {
                value = with_new_prompts(value, fields.get(field));
            }
            fields.insert(field.to_string(), value);
        }
        return;
    };
    let mut list = entries(key, fields.get(field));
    let at = list.iter().position(|(other, _)| other == id);
    match (&item.before, at) {
        (Held::Value { value }, Some(at)) => list[at].1 = value.clone(),
        (Held::Value { value }, None) => {
            let there: Vec<&str> = list.iter().map(|(id, _)| id.as_str()).collect();
            let order: Vec<&str> = order.iter().map(String::as_str).collect();
            let at = place(&there, &order, id);
            list.insert(at, (id.to_string(), value.clone()));
        }
        // A profile that follows takes the defaults' entry by itself.
        (Held::Nothing | Held::Off, _) => list.retain(|(other, _)| other != id),
    }
    fields.insert(field.to_string(), assemble(key, list));
}

/// Puts the entries `order` knows back into its order.
fn sort_as_before(fields: &mut Fields, order: &ListOrder) {
    let Some(key) = list_key(LIST_FIELDS, &order.field) else {
        return;
    };
    let list = entries(key, fields.get(&order.field));
    let list = in_order(list, &order.ids, |(id, _)| id);
    fields.insert(order.field.clone(), assemble(key, list));
}

/// `before` with the prompts of `now` it doesn't know, active or not.
fn with_new_prompts(before: Value, now: Option<&Value>) -> Value {
    let mut order = prompts_of(&before);
    for entry in now.map(prompts_of).unwrap_or_default() {
        if order.iter().all(|other| other.id != entry.id) {
            order.push(entry);
        }
    }
    serde_json::to_value(order).unwrap_or(before)
}

/// Leaves the entry `item` gives back to the defaults switched off in
/// `profile` where it was when they lost it.
fn stay_off(profile: &mut Profile, item: &TakenItem) {
    let comes = matches!(item.before, Held::Value { .. });
    let Some(id) = item.entry.as_ref().filter(|_| comes) else {
        return;
    };
    if had_off(profile, &item.field, id) {
        let held = profile.own_entries.entry(item.field.clone()).or_default();
        held.off.insert(id.clone());
    }
}

/// Notes in `profile` what it held of `item` as its own.
fn hold(profile: &mut Profile, item: &TakenItem) {
    let Some(id) = &item.entry else {
        if item.before == Held::Nothing {
            profile.own.remove(&item.field);
        } else {
            profile.own.insert(item.field.clone());
        }
        return;
    };
    let held: &mut OwnEntries = profile.own_entries.entry(item.field.clone()).or_default();
    held.own.remove(id);
    held.off.remove(id);
    match item.before {
        Held::Nothing => {}
        Held::Value { .. } => {
            held.own.insert(id.clone());
        }
        Held::Off => {
            held.off.insert(id.clone());
        }
    }
}

/// Puts a layer's workflow back as `beside` makes it of the values it stood
/// beside and those of now, where none a person changed since is in its place.
fn put_workflow(
    settings: &mut AppSettings,
    taken: &TakenWorkflow,
    beside: impl FnOnce(&ProfileValues, &ProfileValues) -> Option<Value>,
) {
    if !has_place(settings, taken) {
        return;
    }
    let Ok(then) = serde_json::from_value::<ProfileValues>(taken.beside.clone()) else {
        return;
    };
    let now = match &taken.scope {
        Scope::Defaults => Some(profiles::default_values(settings)),
        Scope::Profile { id } => {
            let mut profiles = settings.profiles.iter();
            let profile = profiles.find(|profile| profile.id == *id);
            profile.map(|profile| profile.values.clone())
        }
    };
    let Some(back) = now.and_then(|now| beside(&then, &now)) else {
        return;
    };
    match &taken.scope {
        Scope::Defaults => {
            if let Some(defaults) = settings.default_values.as_mut() {
                defaults.workflow = Some(back);
            }
        }
        Scope::Profile { id } => {
            for profile in settings.profiles.iter_mut().filter(|p| p.id == *id) {
                profile.values.workflow = Some(back.clone());
                profile.own.insert(WORKFLOW_FIELD.to_string());
            }
        }
    }
}

/// "Change the default instead" (P7.3) for one entry of a list: the defaults
/// take profile `id`'s entry, and the profile follows them in it again.
pub fn adopt_entry_as_default(
    settings: &mut AppSettings,
    id: &str,
    field: &str,
    entry_id: &str,
) -> Result<(), String> {
    let key = super::list_field(field)?;
    let index = super::index_of(settings, id)?;
    let fields = to_fields(&settings.profiles[index].values);
    let list = entries(key, fields.get(field));
    let entry = find(&list, entry_id)
        .cloned()
        .ok_or_else(|| format!("No entry '{entry_id}' in '{field}'"))?;
    let mut next = settings.clone();
    super::set_entry(&mut next, &Scope::Defaults, field, entry_id, entry)?;
    super::reset_entry(&mut next, id, field, entry_id)?;
    *settings = next;
    Ok(())
}

#[cfg(test)]
mod tests;

//! A change of the lists beside a workflow a person changed.
//!
//! Such a workflow is noted with the lists it was changed beside, and one
//! whose note isn't its layer's lists' is made anew ([`super::settle`]). A
//! change that makes no other workflow of the lists (an entry named, the
//! entries in another order) moves only the note ([`keep_changed`]); one
//! that gives a combination of the lists another one renames it in the
//! changed workflow too, as the page renames a key
//! (`Edit::RenameKey`). Of every other change the drawing takes what it says
//! and nothing else ([`super::told_by_lists`]); one that can't be said there
//! isn't made ([`refusal`]), or, where it is one of the defaults and the
//! drawing a profile's own, leaves that profile the lists it had. The window
//! asks before what the person gives up otherwise: [`replaced_by`] says
//! which layers' changed workflows a planned change replaces, which can't
//! take it, and what brings each back.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::Value;
use specta::Type;

use super::let_go::{follows_now, FollowsNow};
use super::template::TemplateUndo;
use super::told_by_lists::carried;
use super::{
    body, canonical, check_names, from_lists, from_lists_of, holds_own, keep_own, key_form,
    lists_checksum, lists_own, lists_read_by, lossless, of_layer, same_shape, settle_after_change,
    Making, FIELD, FROM_LISTS, LISTS,
};
use crate::append_text::KeyPlatform;
use crate::key_sides::identical_press;
use crate::profiles::{Profile, ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, KeyboardImplementation, PostProcessMode};
use crate::workflow::checks::CheckContext;
use crate::workflow::complete::changing::Older;
use crate::workflow::complete::whole;
use crate::workflow::edit::{apply, bare, Edit, EditContext, Edited, Told};
use crate::workflow::from_lists::Made;
use crate::workflow::model::{On, Stored, Workflow, OTHER_KEY};

/// What became of the workflows a person changed beside a change of the lists
/// ([`keep_changed`]), by layer (`default` or a profile's id).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Beside {
    /// The change can't be said in the drawing: it isn't made
    /// ([`refusal`]).
    pub blocked: Vec<String>,
    /// The change is in the drawing.
    pub carried: Vec<String>,
    /// Profiles whose drawing doesn't take what the defaults say now: their
    /// lists and their choice stay what they were, as their own.
    pub holds: Vec<String>,
}

/// Keeps the workflows a person changed in `settings`, which a change made
/// of `before`, beside the lists as they are now: their note moves to them
/// where they do what they did (module comment), and where they don't, what
/// they say otherwise is put into the drawing ([`carried`]). A
/// profile that followed the defaults' changed workflow and gets lists of
/// its own by such a change holds a copy of it. One whose drawing doesn't
/// take a change of the defaults it follows keeps the lists it had. One whose
/// workflow was its
/// own by its switch of the names' check alone, or by shortcuts it switched
/// off, keeps it where the defaults get the same switch or lose those
/// ([`keep_own`]). Before
/// [`super::settle_after_change`]; a layer in [`Beside::blocked`] would be made
/// anew there, so its change isn't stored.
pub fn keep_changed(
    before: &AppSettings,
    settings: &mut AppSettings,
    platform: KeyPlatform,
) -> Beside {
    let mut told = Beside::default();
    let change = Change {
        was: Making::of(before, platform),
        is: Making::of(settings, platform),
        platform,
    };
    let Some(defaults_then) = before.default_values.as_ref() else {
        return told;
    };
    if let Some(defaults) = settings.default_values.as_mut() {
        let stored = defaults
            .workflow
            .as_ref()
            .filter(|_| !same_lists(defaults_then, defaults));
        let stays = stored.map(|stored| change.keeps(stored, defaults_then, defaults));
        if let Some(kept) = told.note(DEFAULT_PROFILE_ID, stays) {
            defaults.workflow = Some(kept);
        }
    }
    let mut holds: Vec<(usize, Value)> = Vec::new();
    for (index, profile) in settings.profiles.iter_mut().enumerate() {
        let Some(then) = before.profiles.iter().find(|then| then.id == profile.id) else {
            continue;
        };
        let holds_own = profile.own.contains(FIELD) && profile.values.workflow.is_some();
        let followed = then.values.workflow.is_none() && !then.own.contains(FIELD);
        let stored = if holds_own && !same_lists(&then.values, &profile.values) {
            profile.values.workflow.as_ref()
        } else if followed && !holds_own && lists_own(profile) {
            // One the change gave it, a state brought back, stays.
            // Its lists may be the defaults' still, held as its own.
            defaults_then.workflow.as_ref()
        } else {
            None
        };
        let stays = stored.map(|stored| change.keeps(stored, &then.values, &profile.values));
        if matches!(stays, Some(Stays::Not)) && holds_own && only_followed(then, profile) {
            holds.extend(stored.cloned().map(|stored| (index, stored)));
            continue;
        }
        if let Some(kept) = told.note(&profile.id, stays) {
            profile.values.workflow = Some(kept);
            profile.own.insert(FIELD.to_string());
        }
    }
    if !holds.is_empty() {
        change.hold_lists(before, settings, holds, &mut told);
    }
    let has_switch = |settings: &AppSettings, id: &str| {
        let profile = settings.profiles.iter().find(|profile| profile.id == id)?;
        let own = profile.own.contains(check_names::CHECK_SWITCH);
        own.then_some(profile.values.word_list_llm_check)
    };
    let mut kept = check_names::own_by_the_switch(before, defaults_then.word_list_llm_check);
    // The defaults' switch changed, not the profile's.
    kept.retain(|id| has_switch(before, id) == has_switch(settings, id));
    kept.extend(own_by_what_is_gone(before, settings));
    for id in kept {
        keep_own(settings, &id, &change.is);
    }
    told
}

/// The code of a change refused because it can't be said in a workflow a
/// person changed, followed by the layers, each after a colon. The window
/// says where it is changed instead (`workflowGuardStore.ts`).
pub const STAYS: &str = "workflow-stays";

/// Why the change from `before` to `made`, which isn't stored yet, isn't
/// made: a workflow a person changed would have to be made anew from the
/// lists by it ([`Beside::blocked`]). `None` where it may be stored. Asked by
/// every write of the settings (`settings::update`).
pub fn refusal(before: &AppSettings, made: &AppSettings, platform: KeyPlatform) -> Option<String> {
    let changed = |values: &ProfileValues| values.workflow.as_ref().is_some_and(|w| !lossless(w));
    let profiles = before.profiles.iter().map(|profile| &profile.values);
    // Cheap first: only a drawing can refuse.
    if !before.default_values.iter().chain(profiles).any(changed) {
        return None;
    }
    let mut next = made.clone();
    let _ = crate::profile_layers::route_flat(&mut next);
    let blocked = keep_changed(before, &mut next, platform).blocked;
    (!blocked.is_empty()).then(|| format!("{STAYS}:{}", blocked.join(":")))
}

/// Whether the lists and the choice of `is`, another state of the profile
/// `then`, are others by what it follows of the defaults alone.
fn only_followed(then: &Profile, is: &Profile) -> bool {
    let own = |profile: &Profile, list: &str| {
        let held = profile.own_entries.get(list);
        held.map(|held| held.own.clone()).unwrap_or_default()
    };
    let off = |profile: &Profile, list: &str| {
        let held = profile.own_entries.get(list);
        held.map(|held| held.off.clone()).unwrap_or_default()
    };
    let (Ok(was), Ok(now)) = (
        serde_json::to_value(&then.values),
        serde_json::to_value(&is.values),
    ) else {
        return false;
    };
    let entry = |values: &Value, list: &str, id: &String| {
        let mut entries = values[list].as_array().into_iter().flatten();
        entries.find(|entry| entry["id"] == **id).cloned()
    };
    let mode = "post_process_mode";
    then.own.contains(mode) == is.own.contains(mode)
        && (!is.own.contains(mode) || was[mode] == now[mode])
        && LISTS.iter().all(|list| {
            // What it had switched off may be gone from the defaults.
            own(then, list) == own(is, list)
                && off(is, list).is_subset(&off(then, list))
                && own(is, list)
                    .iter()
                    .all(|id| entry(&was, list, id) == entry(&now, list, id))
        })
}

/// The workflow `stored`, which stood beside the values `then`, for the
/// values `now` it comes back to ("Undo", `profile_layers::taken_back`): as it
/// was beside the same lists, else as a change of them would have kept it;
/// `None` where they do something else by now.
pub(crate) fn brought_beside(
    settings: &AppSettings,
    stored: &Value,
    then: &ProfileValues,
    now: &ProfileValues,
    platform: KeyPlatform,
) -> Option<Value> {
    if same_lists(then, now) {
        return Some(stored.clone());
    }
    let change = Change {
        was: Making::of(settings, platform),
        is: Making::of(settings, platform),
        platform,
    };
    match change.keeps(stored, then, now) {
        Stays::AsItWas(kept) | Stays::Carried(kept) => Some(kept),
        Stays::Not | Stays::Another => None,
    }
}

/// The profiles of `before` whose workflow their lists made was their own by
/// shortcuts of the defaults they had switched off alone, all of which
/// `after`'s defaults don't have any more.
fn own_by_what_is_gone(before: &AppSettings, after: &AppSettings) -> Vec<String> {
    let defaults = after.default_values.as_ref();
    let Some(Ok(defaults)) = defaults.map(serde_json::to_value) else {
        return Vec::new();
    };
    let gone = |list: &str, id: &String| {
        let entries = defaults[list].as_array();
        !entries.is_some_and(|entries| entries.iter().any(|entry| entry["id"] == **id))
    };
    let by_what_is_gone = |profile: &&Profile| {
        let mut held = LISTS
            .iter()
            .filter_map(|list| Some((list, profile.own_entries.get(*list)?)));
        lists_own(profile)
            && !profile.own.contains("post_process_mode")
            && profile.values.workflow.as_ref().is_some_and(lossless)
            && held
                .all(|(list, held)| held.own.is_empty() && held.off.iter().all(|id| gone(list, id)))
    };
    let own = before.profiles.iter().filter(by_what_is_gone);
    own.map(|profile| profile.id.clone()).collect()
}

/// What the workflows were made with before a change and are after it.
struct Change {
    was: Making,
    is: Making,
    platform: KeyPlatform,
}

/// What [`Change::keeps`] makes of a workflow.
enum Stays {
    /// The lists do what they did: it stays, noted beside them.
    AsItWas(Value),
    /// What the lists do otherwise is in it.
    Carried(Value),
    /// What they do otherwise can't be said in it.
    Not,
    /// It isn't one a person changed beside those lists: the change brought
    /// another one along, the lists make it, or it can't be read here.
    Another,
}

impl Beside {
    /// Notes what `stays` of layer `id`'s workflow; the workflow to keep.
    fn note(&mut self, id: &str, stays: Option<Stays>) -> Option<Value> {
        match stays? {
            Stays::AsItWas(kept) => Some(kept),
            Stays::Carried(kept) => {
                self.carried.push(id.to_string());
                Some(kept)
            }
            Stays::Not => {
                self.blocked.push(id.to_string());
                None
            }
            Stays::Another => None,
        }
    }
}

impl Change {
    /// The changed workflow `stored`, which stood beside the lists of
    /// `then`, for those of `now`.
    fn keeps(&self, stored: &Value, then: &ProfileValues, now: &ProfileValues) -> Stays {
        if lossless(stored) {
            return Stays::Another;
        }
        if from_lists_of(stored).is_none_or(|n| n.sha256 != self.was.checksum_for(stored, then)) {
            return Stays::Another;
        }
        let Stored::Known(workflow) = Stored::read(stored) else {
            return Stays::Another;
        };
        // Changed as on the page (`edit::apply`): without the circles that
        // wait for a release, which are made for what leads to rest then.
        let workflow = whole(&workflow);
        let older = Older::beside_lists(&workflow);
        let complete = |next: Workflow| match &older {
            Some(older) => {
                let (workflow, told) = (next, Told::Changed);
                older.completed(Edited { workflow, told }).workflow
            }
            None => next,
        };
        let workflow = older.as_ref().map_or(&workflow, |older| &older.workflow);
        let (renamed, renames) = with_renames(then, now);
        // With no keyboard library the lists make the commands' exits only,
        // whatever keys they have: compared as the system's shortcuts would
        // make them.
        let library = match self.is.library {
            KeyboardImplementation::None => KeyboardImplementation::Tauri,
            library => library,
        };
        let made =
            |values: &ProfileValues| from_lists(values, self.is.hold_ms, self.platform, library);
        let same = does_the_same(&made(&renamed), &made(now))
            && never_post_processes(then) == never_post_processes(now);
        // Read by the lists it stands beside once its keys are renamed.
        let beside = if same { now } else { &renamed };
        let lists = lists_read_by(
            &body(workflow),
            beside,
            self.is.hold_ms,
            self.platform,
            self.is.library,
        );
        let with_keys = self.renamed_in(workflow, &renames, beside, &lists);
        if same {
            let kept = with_keys.map_or_else(|| stored.clone(), |next| complete(next).to_json());
            return self
                .noted_beside(kept, stored, now)
                .map_or(Stays::Another, Stays::AsItWas);
        }
        // A key the drawing gave another box, or lists of a newer form.
        if !renames.is_empty() && with_keys.is_none() {
            return Stays::Not;
        }
        carried(
            with_keys.as_ref().unwrap_or(workflow),
            &renamed,
            now,
            &self.is,
        )
        .and_then(|next| self.noted_beside(complete(next).to_json(), stored, now))
        .map_or(Stays::Not, Stays::Carried)
    }

    /// `kept`, made of `stored`, noted as a person's beside the lists of `now`.
    fn noted_beside(&self, mut kept: Value, stored: &Value, now: &ProfileValues) -> Option<Value> {
        kept[FROM_LISTS] = stored[FROM_LISTS].clone();
        let note = kept.get_mut(FROM_LISTS)?.as_object_mut()?;
        note.insert(
            "sha256".to_string(),
            Value::String(self.is.changed_checksum(now)),
        );
        note.insert("lists".to_string(), Value::String(lists_checksum(now)));
        Some(kept)
    }

    /// Gives the profiles `holds`, by their place in `settings` with their
    /// workflow, the lists and the choice they had in `before` as their own,
    /// since that workflow doesn't take what the defaults say now.
    fn hold_lists(
        &self,
        before: &AppSettings,
        settings: &mut AppSettings,
        holds: Vec<(usize, Value)>,
        told: &mut Beside,
    ) {
        let defaults = crate::profiles::default_values(settings);
        for (index, _) in &holds {
            let profile = &mut settings.profiles[*index];
            let Some(then) = before.profiles.iter().find(|then| then.id == profile.id) else {
                continue;
            };
            profile.values.start_keys = then.values.start_keys.clone();
            profile.values.hold_keys = then.values.hold_keys.clone();
            profile.values.end_keys = then.values.end_keys.clone();
            profile.values.instruction_keys = then.values.instruction_keys.clone();
            profile.values.post_process_mode = then.values.post_process_mode;
            for field in LISTS.iter().copied().chain(["post_process_mode"]) {
                crate::profile_layers::own_where_different(profile, &defaults, field);
            }
        }
        // The entries' order is the defaults' first; and the values in use.
        crate::profile_layers::propagate(settings);
        for (index, stored) in holds {
            let profile = &mut settings.profiles[index];
            let then = before.profiles.iter().find(|then| then.id == profile.id);
            let stays = then.map(|then| self.keeps(&stored, &then.values, &profile.values));
            let id = profile.id.clone();
            match stays {
                Some(Stays::AsItWas(kept)) => {
                    profile.values.workflow = Some(kept);
                    told.holds.push(id);
                }
                _ => told.blocked.push(id),
            }
        }
    }

    /// `workflow` with every combination of `renames` renamed at once, with
    /// the checks of a change on the page; `None` where nothing is renamed
    /// or the workflow can't take the new keys (one of them is another
    /// exit's there): it then stays with the keys it has.
    fn renamed_in(
        &self,
        workflow: &Workflow,
        renames: &[(String, String)],
        now: &ProfileValues,
        lists: &Made,
    ) -> Option<Workflow> {
        let mut next = body(workflow);
        let mut any = false;
        for exit in &mut next.exits {
            if exit.on == On::Command {
                continue;
            }
            let Some(keys) = exit.keys.as_deref().filter(|keys| *keys != OTHER_KEY) else {
                continue;
            };
            if let Some((_, to)) = renames.iter().find(|(from, _)| identical_press(from, keys)) {
                exit.keys = Some(to.clone());
                any = true;
            }
        }
        if !any {
            return None;
        }
        let mut checks = CheckContext::new(self.platform, self.is.library);
        checks.never_post_processes = never_post_processes(now);
        let edit = Edit::Replace {
            workflow: next.to_json(),
            entries: Vec::new(),
            follows: false,
            noted: Default::default(),
        };
        apply(&body(workflow), &edit, &EditContext { checks, lists })
            .ok()
            .map(|edited| edited.workflow)
    }
}

fn never_post_processes(values: &ProfileValues) -> bool {
    values.post_process_mode == PostProcessMode::Never
}

/// Whether `a` and `b` hold the same lists and mode.
pub(crate) fn same_lists(a: &ProfileValues, b: &ProfileValues) -> bool {
    a.start_keys == b.start_keys
        && a.hold_keys == b.hold_keys
        && a.end_keys == b.end_keys
        && a.instruction_keys == b.instruction_keys
        && a.post_process_mode == b.post_process_mode
}

/// Whether two workflows the lists make do the same with the same entries,
/// whatever their exits are called and in whichever order they come.
fn does_the_same(a: &Made, b: &Made) -> bool {
    fn entries(made: &Made) -> BTreeSet<String> {
        made.origins
            .values()
            .map(|origin| format!("{origin:?}"))
            .collect()
    }
    fn standing_for(made: &Made) -> Workflow {
        // Each exit names its entry where the comparison reads it: its
        // steps alone may be another entry's too.
        let mut workflow = made.workflow.clone();
        for exit in &mut workflow.exits {
            if let (Some(origin), Some(step)) = (made.origins.get(&exit.id), exit.steps.first_mut())
            {
                step.values.insert(
                    "stands_for".to_string(),
                    Value::String(format!("{origin:?}")),
                );
            }
        }
        workflow
    }
    same_shape(&a.workflow, &b.workflow)
        && entries(a) == entries(b)
        && canonical(&standing_for(a)) == canonical(&standing_for(b))
}

/// `then` with the combinations its entries have in `now`, by their ids,
/// and which was renamed to which; `then` as it is, and no renames, where
/// one combination became two (its start shortcut moved, its end stayed) or
/// two became one.
fn with_renames(
    then: &ProfileValues,
    now: &ProfileValues,
) -> (ProfileValues, Vec<(String, String)>) {
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut next = then.clone();
    macro_rules! follow {
        ($list:ident) => {
            for entry in &mut next.$list {
                if let Some(is) = now.$list.iter().find(|is| is.id == entry.id) {
                    pairs.push((entry.shortcut.clone(), is.shortcut.clone()));
                    entry.shortcut = is.shortcut.clone();
                }
            }
        };
    }
    follow!(start_keys);
    follow!(hold_keys);
    follow!(end_keys);
    follow!(instruction_keys);
    let split_or_joined = pairs.iter().any(|(from, to)| {
        pairs
            .iter()
            .any(|(other, now)| identical_press(from, other) != identical_press(to, now))
    });
    if split_or_joined {
        return (then.clone(), Vec::new());
    }
    pairs.retain(|(from, to)| {
        !from.trim().is_empty() && !to.trim().is_empty() && !identical_press(from, to)
    });
    (next, pairs)
}

/// What a change of the lists makes of the boxes of a workflow a person
/// changed: how many do something else then, are new and are gone. A command
/// from outside is no box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct OtherBoxes {
    /// `default` for the defaults, else the profile's id.
    pub layer: String,
    pub changed: u32,
    pub added: u32,
    pub gone: u32,
}

/// [`OtherBoxes`] of layer `id` between `before` and `after`; `None` where
/// every box is as it was.
fn other_boxes(before: &AppSettings, after: &AppSettings, id: &str) -> Option<OtherBoxes> {
    let read = |settings: &AppSettings| Workflow::from_json(of_layer(settings, id)?).ok();
    let (was, is) = (bare(&read(before)?), bare(&read(after)?));
    if same_shape(&was, &is) {
        return None;
    }
    let boxes = |workflow: &Workflow| -> BTreeMap<String, Value> {
        let drawn = workflow.exits.iter().filter(|exit| exit.on != On::Command);
        let does = drawn.map(|exit| {
            let keys = key_form(&exit.keys);
            let does = serde_json::json!([
                exit.from,
                exit.on.name(),
                keys,
                exit.ms,
                exit.to,
                exit.steps,
                exit.pieces
            ]);
            (exit.id.clone(), does)
        });
        does.collect()
    };
    let (was, is) = (boxes(&was), boxes(&is));
    let missing = |of: &BTreeMap<String, Value>, there: &BTreeMap<String, Value>| {
        of.keys().filter(|id| !there.contains_key(*id)).count() as u32
    };
    let differs = |(id, does): &(&String, &Value)| is.get(*id).is_some_and(|now| now != *does);
    let boxes = OtherBoxes {
        layer: id.to_string(),
        changed: was.iter().filter(differs).count() as u32,
        added: missing(&is, &was),
        gone: missing(&was, &is),
    };
    (boxes.changed + boxes.added + boxes.gone > 0).then_some(boxes)
}

/// The changed workflows a change replaces, and the profiles it leaves
/// without a workflow of their own.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct ReplacedWorkflows {
    /// Their layers: `default` for the defaults, else the profile's id;
    /// none where the change replaces nothing.
    pub layers: Vec<String>,
    /// The profiles that follow the defaults' workflow from then on, where
    /// that changes more in them than the change itself, among them those of
    /// `layers` that do.
    pub follows: Vec<FollowsNow>,
    /// The layers whose changed workflow can't take the change, which isn't
    /// made then ([`refusal`]).
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub blocked: Vec<String>,
    /// The layers whose changed workflow the change goes into.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub carried: Vec<String>,
    /// How many boxes that changes in each of them; one whose boxes all stay as
    /// they are isn't among these.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub boxes: Vec<OtherBoxes>,
    /// The profiles that keep their lists and their choice as their own,
    /// since their changed workflow doesn't take the change of the defaults.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub holds: Vec<String>,
    /// The profiles whose own workflow gets another key too, where the change
    /// gives one to a box of the defaults ([`crate::workflow::planned::replaced_by`]).
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub keys: Vec<String>,
    /// What brings them back with the lists and the mode they stood beside,
    /// and those of the layers changed, as `undo_workflow_template` takes
    /// it.
    pub undo: Value,
}

impl ReplacedWorkflows {
    /// Whether nothing goes that the person has to be asked about, and
    /// nothing keeps the change from being made.
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty() && self.follows.is_empty() && self.blocked.is_empty()
    }

    /// Whether every workflow a person changed stays as it is, and nothing
    /// says otherwise.
    pub fn leaves_every_drawing(&self) -> bool {
        self.is_empty() && self.carried.is_empty() && self.holds.is_empty()
    }
}

/// The layers whose changed workflow `change` replaces in `settings`,
/// whether by the lists' or by the defaults', and the profiles it makes
/// follow the defaults' ([`follows_now`]); nothing where `change` is
/// refused, which its own command says. `changes` are the layers it
/// changes.
pub fn replaced_by(
    settings: &AppSettings,
    platform: KeyPlatform,
    changes: &[&str],
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> ReplacedWorkflows {
    replaced_by_steps(settings, platform, changes, std::iter::once(change))
}

/// Whether the shortcuts profile `id`'s changed workflow stands beside come in
/// another order in `after`: an end of its own on the key of one the defaults
/// got takes that one's place, and a command from outside ends as the first.
fn reordered(before: &AppSettings, after: &AppSettings, id: &str) -> bool {
    let ids = |settings: &AppSettings| -> Option<Vec<Vec<String>>> {
        let mut profiles = settings.profiles.iter();
        let values = &profiles.find(|profile| profile.id == id)?.values;
        let changed = values.workflow.as_ref().is_some_and(|w| !lossless(w));
        let values = serde_json::to_value(values).ok().filter(|_| changed)?;
        let ids = |list: &&str| {
            let entries = values[*list].as_array().into_iter().flatten();
            let ids = entries.filter_map(|entry| entry["id"].as_str().map(str::to_string));
            ids.collect()
        };
        Some(LISTS.iter().map(ids).collect())
    };
    let Some((was, is)) = ids(before).zip(ids(after)) else {
        return false;
    };
    was.iter().zip(&is).any(|(was, is)| {
        let stay = was.iter().filter(|id| is.contains(id));
        !stay.eq(is.iter().filter(|id| was.contains(id)))
    })
}

/// `made`, `before` with a change in it, as `settings::update` stores it.
pub(super) fn once_stored(
    before: &AppSettings,
    made: &AppSettings,
    platform: KeyPlatform,
) -> AppSettings {
    stored_as(before, made, platform).0
}

/// [`once_stored`], and what became of the changed workflows.
fn stored_as(
    before: &AppSettings,
    made: &AppSettings,
    platform: KeyPlatform,
) -> (AppSettings, Beside) {
    let mut next = made.clone();
    let _ = crate::profile_layers::route_flat(&mut next);
    let kept = keep_changed(before, &mut next, platform);
    let _ = settle_after_change(&mut next, platform, None);
    (next, kept)
}

/// [`replaced_by`] of several changes, each stored before the next one is
/// made, as their commands do it: what one leaves decides what the next one
/// replaces, and those before a refused one are stored all the same.
pub fn replaced_by_steps<C>(
    settings: &AppSettings,
    platform: KeyPlatform,
    changes: &[&str],
    steps: impl IntoIterator<Item = C>,
) -> ReplacedWorkflows
where
    C: FnOnce(&mut AppSettings) -> Result<(), String>,
{
    let mut after = settings.clone();
    let mut told = Beside::default();
    for change in steps {
        let mut next = after.clone();
        if change(&mut next).is_err() {
            break;
        }
        let (stored, kept) = stored_as(&after, &next, platform);
        if !kept.blocked.is_empty() {
            told.blocked = kept.blocked;
            break;
        }
        after = stored;
        told.carried.extend(kept.carried);
        told.holds.extend(kept.holds);
    }
    let layers = replaced(settings, &after);
    let follows = follows_now(settings, &after, platform);
    // Brought back whole, too: renamed back, a box the person had on the new
    // key there before would go along.
    let keys = other_keys(settings, &after);
    let goes = |id: &str| {
        let kept = told.carried.iter().chain(&told.holds).chain(&keys);
        layers.iter().chain(kept).any(|layer| layer == id)
            || reordered(settings, &after, id)
            || follows.iter().any(|one| one.profile == id)
    };
    let kept = [&told.carried, &told.holds, &keys];
    let nothing = layers.is_empty() && follows.is_empty() && kept.iter().all(|ids| ids.is_empty());
    // The defaults first: a profile's lists may follow them.
    let undo = std::iter::once(DEFAULT_PROFILE_ID)
        .chain(settings.profiles.iter().map(|profile| profile.id.as_str()))
        .filter(|_| !nothing)
        .filter(|id| changes.contains(id) || goes(id))
        .filter_map(|id| {
            let undo = TemplateUndo::of(settings, id).ok()?;
            let undo = serde_json::to_value(undo.noting(settings, &after)).ok()?;
            Some(super::since::noted(undo, &after, id))
        })
        .collect();
    let mut into: Vec<&String> = told.carried.iter().collect();
    into.sort();
    into.dedup();
    let boxes = into
        .into_iter()
        .filter(|id| !layers.contains(id))
        .filter_map(|id| other_boxes(settings, &after, id))
        .collect();
    ReplacedWorkflows {
        boxes,
        layers,
        follows,
        blocked: told.blocked,
        carried: told.carried,
        holds: told.holds,
        keys,
        undo,
    }
}

/// The profiles that have a workflow of their own before and after a change
/// and other keys in it then.
fn other_keys(before: &AppSettings, after: &AppSettings) -> Vec<String> {
    let keys = |stored: &Value| -> Option<Vec<String>> {
        let Stored::Known(workflow) = Stored::read(stored) else {
            return None;
        };
        let exits = workflow.exits.iter().filter(|exit| exit.on != On::Command);
        let mut keys: Vec<String> = exits.map(|exit| key_form(&exit.keys)).collect();
        keys.sort();
        Some(keys)
    };
    let has_others = |id: &str| {
        if !holds_own(before, id) || !holds_own(after, id) {
            return false;
        }
        let (was, is) = (of_layer(before, id), of_layer(after, id));
        was != is && was.and_then(keys) != is.and_then(keys)
    };
    let profiles = before.profiles.iter().map(|profile| &profile.id);
    profiles.filter(|id| has_others(id)).cloned().collect()
}

/// Whether every workflow a person changed in `before` is as it was, but for
/// its note, once `after`, `before` with other values in use, is stored:
/// what DanyWhere changes of the lists by itself (a key the keyboard library
/// doesn't take, back to the factory's) must never replace one nor give one
/// of its boxes another key.
pub fn leaves_changed(before: &AppSettings, after: &AppSettings, platform: KeyPlatform) -> bool {
    let ids = || {
        let profiles = before.profiles.iter().map(|profile| profile.id.as_str());
        std::iter::once(DEFAULT_PROFILE_ID).chain(profiles)
    };
    let changed = |id: &&str| of_layer(before, id).is_some_and(|stored| !lossless(stored));
    if !ids().any(|id| changed(&id)) {
        return true;
    }
    let next = once_stored(before, after, platform);
    let without_note = |settings: &AppSettings, id: &str| {
        let mut stored = of_layer(settings, id).cloned()?;
        stored.as_object_mut()?.remove(FROM_LISTS);
        Some(stored)
    };
    ids()
        .filter(changed)
        .all(|id| without_note(before, id) == without_note(&next, id))
}

/// Whether the lists made `is` in place of `was`, a workflow a person
/// changed, and it is another one.
pub(super) fn made_anew(was: &Value, is: &Value) -> bool {
    match (Workflow::from_json(was), Workflow::from_json(is)) {
        (Ok(was), Ok(now)) => lossless(is) && !same_shape(&bare(&was), &bare(&now)),
        _ => was != is,
    }
}

/// The layers of `before` that ran a changed workflow and in `after`, which
/// is settled, run another one: the defaults, and each profile that held
/// its own or, while the defaults' stays, no longer follows it.
pub(super) fn replaced(before: &AppSettings, after: &AppSettings) -> Vec<String> {
    let changed_of = |id: &str| of_layer(before, id).filter(|stored| !lossless(stored));
    let gone = |id: &str| {
        let both = changed_of(id).zip(of_layer(after, id));
        both.is_some_and(|(was, is)| made_anew(was, is))
    };
    let defaults_gone = gone(DEFAULT_PROFILE_ID);
    let mut layers = Vec::new();
    if defaults_gone {
        layers.push(DEFAULT_PROFILE_ID.to_string());
    }
    for profile in &before.profiles {
        let id = profile.id.as_str();
        let own = holds_own(before, id);
        let let_go = own && changed_of(id).is_some() && {
            let stays = after.profiles.iter().any(|profile| profile.id == id);
            stays && !holds_own(after, id)
        };
        if let_go || (gone(id) && (own || !defaults_gone)) {
            layers.push(profile.id.clone());
        }
    }
    layers
}

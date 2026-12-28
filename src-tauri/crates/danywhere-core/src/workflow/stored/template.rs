//! A template applied to a layer's workflow on the page "Workflow"
//! (`super::super::templates`), and taken back: the template's lists
//! replace the layer's four lists and its post-processing mode is the
//! factory's "On Request", as the starting picture sets it (in a profile
//! as its own, the whole workflow its own), its exits are added to the
//! workflow they make ([`super::edit_layer`], so every check of a change applies), and the
//! workflow's own defaults (its hold time, earlier dictations and the
//! rule for the pieces) stay as they were; the layer's other values are
//! not touched. What it replaced is handed back ([`TemplateUndo`]), which
//! [`undo_template`] puts back.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::check_names::{before_anew, brought_back, set_switch, CHECK_SWITCH};
use super::noted_own::{NotedInProfiles, NotedOwn};
use super::{holds_own, keep_own, layer_values, put_layer, Making, Refused, FIELD, LISTS};

use crate::append_text::KeyPlatform;
use crate::profile_layers::{had_off, OwnEntries};
use crate::profiles::{Profile, ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::AppSettings;
use crate::workflow::complete;
use crate::workflow::edit::Edit;
use crate::workflow::from_lists;
use crate::workflow::model::{Stored, Workflow};
use crate::workflow::templates::Template;

/// The values a template sets: the four lists and the mode.
const SET: [&str; 5] = [
    "start_keys",
    "hold_keys",
    "end_keys",
    "instruction_keys",
    "post_process_mode",
];

/// What a template replaced in one layer, as it stood: the four lists, the
/// post-processing mode and the stored workflow, and in a profile which
/// of them it held as its own.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct TemplateUndo {
    pub layer: String,
    pub lists: BTreeMap<String, Value>,
    pub workflow: Option<Value>,
    #[serde(default)]
    pub own: BTreeSet<String>,
    #[serde(default)]
    pub own_entries: BTreeMap<String, OwnEntries>,
    /// The layer's switch of the names' check, which a template switches
    /// off where an end didn't check (`check_names::switch_after`).
    #[serde(default)]
    pub names_check: Option<bool>,
    /// For the defaults, what each profile had switched off of their lists:
    /// an entry the change takes from the defaults is no longer noted there,
    /// and would come to the profile when the undo brings it back.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub switched_off: SwitchedOff,
    /// For the defaults, what the change noted as own in the profiles
    /// ([`NotedOwn`]), which the undo takes back there.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub noted: NotedInProfiles,
}

/// Entries of the defaults' lists that are switched off, by profile and list.
type SwitchedOff = BTreeMap<String, BTreeMap<String, BTreeSet<String>>>;

/// What each profile has switched off of the defaults' lists, by profile
/// and list.
fn switched_off(settings: &AppSettings) -> SwitchedOff {
    let of = |profile: &crate::profiles::Profile| -> BTreeMap<String, BTreeSet<String>> {
        LISTS
            .iter()
            .filter_map(|list| Some((list, profile.own_entries.get(*list)?)))
            .filter(|(_, held)| !held.off.is_empty())
            .map(|(list, held)| (list.to_string(), held.off.clone()))
            .collect()
    };
    settings
        .profiles
        .iter()
        .map(|profile| (profile.id.clone(), of(profile)))
        .filter(|(_, lists)| !lists.is_empty())
        .collect()
}

/// Notes in the profiles of `settings` what they had switched off, `then`,
/// before the defaults get those entries back; of what a profile remembers
/// itself ([`had_off`]), one imported since among them, only where it still
/// has a workflow of its own.
fn switch_off_again(
    settings: &mut AppSettings,
    then: &SwitchedOff,
    back: &BTreeMap<String, Value>,
) {
    for profile in &mut settings.profiles {
        let remembers = profile.own.contains(FIELD) && profile.values.workflow.is_some();
        for list in LISTS.iter().filter(|_| remembers) {
            let entries = back.get(*list).and_then(Value::as_array);
            let ids = entries
                .into_iter()
                .flatten()
                .filter_map(|e| e["id"].as_str());
            let ids: Vec<String> = ids
                .filter(|id| had_off(profile, list, id))
                .map(str::to_string)
                .collect();
            if let Some(held) = profile.own_entries.get_mut(*list) {
                held.off.extend(ids);
            }
        }
        for (list, off) in then.get(&profile.id).into_iter().flatten() {
            let held = profile.own_entries.entry(list.clone()).or_default();
            for id in off {
                if !held.own.contains(id) {
                    held.off.insert(id.clone());
                }
            }
        }
    }
}

impl TemplateUndo {
    /// Whether an entry of its lists has a name, which no template gives.
    pub(super) fn has_names(&self) -> bool {
        let mut entries = self.lists.values().filter_map(Value::as_array).flatten();
        entries.any(|entry| entry["name"].as_str().is_some_and(|name| !name.is_empty()))
    }

    /// Layer `id` as it stands in `settings`.
    pub(super) fn of(settings: &AppSettings, id: &str) -> Result<Self, Refused> {
        let values = layer_values(settings, id)?;
        let fields = serde_json::to_value(&values).map_err(|e| Refused::new(e.to_string()))?;
        let lists = SET
            .iter()
            .map(|field| (field.to_string(), fields[*field].clone()))
            .collect();
        let held = |profile: &crate::profiles::Profile| {
            let own = SET
                .iter()
                .copied()
                .chain([FIELD, CHECK_SWITCH])
                .filter(|field| profile.own.contains(*field))
                .map(str::to_string)
                .collect();
            let own_entries = LISTS
                .iter()
                .filter_map(|list| {
                    profile
                        .own_entries
                        .get(*list)
                        .map(|held| (list.to_string(), held.clone()))
                })
                .collect();
            (own, own_entries)
        };
        let names_check = Some(values.word_list_llm_check);
        let (own, own_entries, workflow) = if id == DEFAULT_PROFILE_ID {
            (BTreeSet::new(), BTreeMap::new(), values.workflow)
        } else {
            let profile = settings
                .profiles
                .iter()
                .find(|profile| profile.id == id)
                .ok_or_else(|| Refused::new(format!("layer-not-found:{id}")))?;
            let (own, own_entries) = held(profile);
            (own, own_entries, profile.values.workflow.clone())
        };
        Ok(Self {
            layer: id.to_string(),
            lists,
            workflow,
            own,
            own_entries,
            names_check,
            switched_off: if id == DEFAULT_PROFILE_ID {
                switched_off(settings)
            } else {
                BTreeMap::new()
            },
            noted: NotedInProfiles::new(),
        })
    }

    /// The same with what the change from `before` to `after`, both settled,
    /// noted in the profiles: only one of the defaults notes anything there.
    pub(super) fn noting(mut self, before: &AppSettings, after: &AppSettings) -> Self {
        if self.layer == DEFAULT_PROFILE_ID {
            self.noted = NotedOwn::by(before, after);
        }
        self
    }

    /// [`noting`](Self::noting) of a change that isn't stored yet.
    pub(super) fn noting_unsettled(
        mut self,
        before: &AppSettings,
        next: &AppSettings,
        platform: KeyPlatform,
    ) -> Self {
        if self.layer == DEFAULT_PROFILE_ID {
            self.noted = NotedOwn::by_unsettled(before, next, platform);
        }
        self
    }

    /// As it is kept for longer ([`super::previous`]): of what the profiles
    /// had switched off only what the change to `now` took from there. Any
    /// other entry they may have taken back since.
    pub(super) fn kept_for_longer(mut self, now: &AppSettings) -> Self {
        let still = switched_off(now);
        for (id, lists) in &mut self.switched_off {
            let still = still.get(id);
            for (list, off) in lists.iter_mut() {
                if let Some(still) = still.and_then(|still| still.get(list)) {
                    off.retain(|entry| !still.contains(entry));
                }
            }
            lists.retain(|_, off| !off.is_empty());
        }
        self.switched_off.retain(|_, lists| !lists.is_empty());
        self
    }

    /// What of `switched_off` the undo right after the change switches off
    /// again in `now`: nothing in a profile the change left a workflow of
    /// its own that follows the defaults by now, since a person reset it.
    fn switched_off_unless_reset(&self, now: &AppSettings) -> SwitchedOff {
        let mut off = self.switched_off.clone();
        off.retain(|profile, _| {
            let noted = self.noted.get(profile);
            holds_own(now, profile) || !noted.is_some_and(NotedOwn::left_a_workflow)
        });
        off
    }

    /// What of `switched_off` a state kept for longer switches off again in
    /// `now`: entries the defaults don't have now, in profiles that still
    /// have a workflow of their own. One that follows the defaults by now
    /// goes on following them.
    fn still_to_switch_off(&self, now: &AppSettings) -> SwitchedOff {
        let defaults = crate::profiles::default_values(now);
        let defaults = serde_json::to_value(defaults).unwrap_or(Value::Null);
        let has = |list: &str, id: &String| {
            let entries = defaults[list].as_array();
            entries.is_some_and(|entries| entries.iter().any(|entry| entry["id"] == **id))
        };
        let mut off = self.switched_off.clone();
        off.retain(|profile, _| holds_own(now, profile));
        for (list, ids) in off.values_mut().flatten() {
            ids.retain(|id| !has(list, id));
        }
        for lists in off.values_mut() {
            lists.retain(|_, ids| !ids.is_empty());
        }
        off
    }
}

/// The edits that keep the workflow's own defaults of `before` in the
/// workflow a template makes: its hold time, earlier dictations and the
/// rule for the pieces.
fn keep_defaults(before: &Workflow) -> Vec<Edit> {
    vec![
        Edit::SetHoldMs { ms: before.hold_ms },
        Edit::SetEarlierDictations {
            value: before.defaults.earlier_dictations,
        },
        Edit::SetDefaultPieces {
            pieces: before.defaults.pieces.clone(),
        },
    ]
}

/// Makes layer `id`'s workflow from `template` on `platform`; refused with
/// its code, nothing changed. Gives back what puts the layer back
/// ([`undo_template`]). Called under `update_settings`' lock;
/// `settings::update` settles every layer afterwards.
pub fn apply_template(
    settings: &mut AppSettings,
    id: &str,
    template: Template,
    platform: KeyPlatform,
) -> Result<TemplateUndo, Refused> {
    let undo = TemplateUndo::of(settings, id)?;
    let before = layer_values(settings, id)?
        .workflow
        .as_ref()
        .map(Stored::read)
        .and_then(|read| match read {
            Stored::Known(workflow) => Some(workflow),
            _ => None,
        });
    let mut next = settings.clone();
    // Its ends check the names only where every end did.
    before_anew(&mut next, id);
    let refused = |reason: String| Refused::new(format!("template:{reason}"));
    let lists = template.lists(platform);
    let changes: Vec<(&str, Value)> = vec![
        ("start_keys", to_value(&lists.start_keys)?),
        ("hold_keys", to_value(&lists.hold_keys)?),
        ("end_keys", to_value(&lists.end_keys)?),
        ("instruction_keys", to_value(&lists.instruction_keys)?),
        (
            "post_process_mode",
            to_value(&crate::settings::PostProcessMode::default())?,
        ),
    ];
    if id == DEFAULT_PROFILE_ID {
        crate::profile_layers::set_default_values(&mut next, &changes).map_err(refused)?;
    } else {
        crate::profile_layers::set_profile_values(&mut next, id, &changes).map_err(refused)?;
    }
    // The workflow the new lists make, as the layer's own, so that the
    // template's exits are added to it.
    let making = Making::of(&next, platform);
    let values = layer_values(&next, id)?;
    let sha256 = making.checksum(&values);
    put_layer(
        &mut next,
        id,
        making.made(&values, &sha256),
        id != DEFAULT_PROFILE_ID,
    );
    let made = from_lists(&values, making.hold_ms, platform, making.library);
    let mut edits: Vec<Edit> = before.as_ref().map(keep_defaults).unwrap_or_default();
    edits.extend(template.extra(&made));
    if !edits.is_empty() {
        super::edit_layer(&mut next, id, &Edit::Several { edits }, platform)?;
        complete_anew(&mut next, id);
    }
    let undo = undo.noting_unsettled(settings, &next, platform);
    *settings = next;
    Ok(undo)
}

/// Completes the workflow layer `id` holds once more: the exits a template
/// adds lead to rest with their key down, as an older file's do.
fn complete_anew(settings: &mut AppSettings, id: &str) {
    if !complete::switched_on() {
        return;
    }
    let values = if id == DEFAULT_PROFILE_ID {
        settings.default_values.as_mut()
    } else {
        let mut profiles = settings.profiles.iter_mut();
        profiles.find(|p| p.id == id).map(|p| &mut p.values)
    };
    let Some(slot) = values.map(|values| &mut values.workflow) else {
        return;
    };
    if let Some(Stored::Known(workflow)) = slot.as_ref().map(Stored::read) {
        *slot = Some(complete::anew(&workflow).to_json());
    }
}

/// Puts back what [`apply_template`] replaced in the layer `undo` names:
/// its four lists, its workflow and which of them a profile held as its
/// own. Called under `update_settings`' lock.
pub fn undo_template(settings: &mut AppSettings, undo: &TemplateUndo) -> Result<(), Refused> {
    put_state(settings, undo, false, crate::settings::system_platform())
}

/// [`undo_template`] of a state kept for longer ([`super::previous`]): with
/// `as_it_was`, a profile with a workflow of its own then keeps, as its
/// own, whatever of its lists the defaults have otherwise by now, so that
/// it comes back as it stood; the switch of the names' check stays as it is
/// now, a profile's own or the defaults', and the workflow's ends follow it:
/// the check asks a language model, and what the page says of the state
/// doesn't name it.
pub(super) fn put_state(
    settings: &mut AppSettings,
    undo: &TemplateUndo,
    as_it_was: bool,
    platform: KeyPlatform,
) -> Result<(), Refused> {
    let refused = |reason: String| Refused::new(format!("template-undo:{reason}"));
    let id = undo.layer.as_str();
    let mut next = settings.clone();
    let mut workflow = undo.workflow.clone();
    if as_it_was {
        let switch = layer_values(&next, id)?.word_list_llm_check;
        workflow = workflow.map(|stored| brought_back(stored, switch));
    } else if let Some(switch) = undo.names_check {
        set_switch(&mut next, id, switch);
    }
    if id == DEFAULT_PROFILE_ID {
        let changes: Vec<(&str, Value)> = SET
            .iter()
            .map(|field| {
                (
                    *field,
                    undo.lists.get(*field).cloned().unwrap_or(Value::Null),
                )
            })
            .collect();
        if as_it_was {
            switch_off_again(&mut next, &undo.still_to_switch_off(settings), &undo.lists);
        } else {
            switch_off_again(
                &mut next,
                &undo.switched_off_unless_reset(settings),
                &undo.lists,
            );
        }
        crate::profile_layers::set_default_values(&mut next, &changes).map_err(refused)?;
        if let Some(defaults) = next.default_values.as_mut() {
            defaults.workflow = workflow;
        }
        NotedOwn::take_back(&undo.noted, settings, &mut next, platform);
    } else {
        let profile = next
            .profiles
            .iter_mut()
            .find(|profile| profile.id == id)
            .ok_or_else(|| refused(format!("layer-not-found:{id}")))?;
        let mut fields =
            serde_json::to_value(&profile.values).map_err(|e| refused(e.to_string()))?;
        for field in SET {
            if let Some(value) = undo.lists.get(field) {
                fields[field] = value.clone();
            }
        }
        // A profile that followed the defaults' workflow follows it again.
        super::couple(profile);
        let coupled = profile.values.workflow.take();
        profile.values = serde_json::from_value(fields).map_err(|e| refused(e.to_string()))?;
        profile.values.workflow = workflow.or(coupled);
        let switch = (!as_it_was).then_some(CHECK_SWITCH);
        for field in SET.iter().copied().chain([FIELD]).chain(switch) {
            if undo.own.contains(field) {
                profile.own.insert(field.to_string());
            } else {
                profile.own.remove(field);
            }
        }
        for list in LISTS {
            match undo.own_entries.get(list) {
                Some(held) => {
                    profile.own_entries.insert(list.to_string(), held.clone());
                }
                None => {
                    profile.own_entries.remove(list);
                }
            }
        }
        if as_it_was && undo.workflow.is_some() {
            let defaults = crate::profiles::default_values(&next);
            if let Some(profile) = next.profiles.iter_mut().find(|profile| profile.id == id) {
                own_beside_workflow(profile, &defaults);
            }
        }
        // A profile that followed the defaults' lists takes them again.
        crate::profile_layers::propagate(&mut next);
        // One that had a workflow of its own has it again, also beside
        // defaults that have its switch or its lists by now.
        let making = Making::of(&next, platform);
        keep_own(&mut next, id, &making);
        if as_it_was && undo.workflow.is_some() {
            beside_the_lists_of_now(&mut next, undo, platform);
        }
    }
    *settings = next;
    Ok(())
}

/// Keeps the workflow `undo` brought back in a profile whose lists came back
/// in another order, what it follows of the defaults' before its own, where
/// they do the same: it is noted beside the ones it was changed with.
fn beside_the_lists_of_now(settings: &mut AppSettings, undo: &TemplateUndo, platform: KeyPlatform) {
    let Ok(now) = layer_values(settings, &undo.layer) else {
        return;
    };
    let Some(stored) = now.workflow.as_ref().filter(|w| !super::lossless(w)) else {
        return;
    };
    let then = serde_json::to_value(&now).and_then(|mut then| {
        for (field, value) in &undo.lists {
            then[field.as_str()] = value.clone();
        }
        serde_json::from_value::<ProfileValues>(then)
    });
    let Ok(then) = then else { return };
    if let Some(kept) = super::brought_beside(settings, stored, &then, &now, platform) {
        super::put_layer(settings, &undo.layer, kept, true);
    }
}

/// Holds as `profile`'s own whatever of its lists `defaults` have otherwise.
fn own_beside_workflow(profile: &mut Profile, defaults: &ProfileValues) {
    for field in SET {
        crate::profile_layers::own_where_different(profile, defaults, field);
    }
}

/// A deleted `profile` that comes back beside `defaults`, which may be
/// others by now: with a workflow a person changed it keeps the lists that
/// belong to it, also those it followed, or the workflow would be made anew.
pub fn hold_as_it_was(profile: &mut Profile, defaults: &ProfileValues) {
    let workflow = profile.values.workflow.as_ref();
    let changed = workflow.is_some_and(|stored| !super::lossless(stored));
    if changed && profile.own.contains(FIELD) {
        own_beside_workflow(profile, defaults);
        crate::profile_layers::own_where_different(profile, defaults, CHECK_SWITCH);
    }
}

fn to_value<T: Serialize>(value: &T) -> Result<Value, Refused> {
    serde_json::to_value(value).map_err(|e| Refused::new(e.to_string()))
}

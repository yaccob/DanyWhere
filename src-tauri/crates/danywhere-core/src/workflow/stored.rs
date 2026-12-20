//! The workflow as the settings keep it (plan of the workflows, 2a, 2b and
//! 2d): one value `workflow` in the defaults (`default_values`), in each
//! profile that holds its own (`profiles[i].values`, `own` names
//! `workflow`) and in the flat copy of what applies now, inherited as a
//! whole (the user's 518 a): a profile that follows the defaults' workflow
//! stores no copy of it (`workflow` null, [`of_layer`]; review of W9,
//! 2026-12-20: twenty copies made every read of the settings slow), and
//! `profile_layers` neither copies nor routes it.
//!
//! Until the workflow can be changed by itself (W10), it is what the four
//! lists of shortcuts, the post-processing mode, the hold time, the system
//! and the keyboard library make ([`super::from_lists`]), and stays so:
//!
//! - Each workflow notes what it was made from (`from_lists`): the SHA-256
//!   of those values ([`checksum`]) and whether the lists say all of it
//!   (`lossless`). A workflow whose checksum is that of its layer's values
//!   now is the stored source and stays as it was read, whatever this
//!   version doesn't know in it (a step, a parameter, a newer form,
//!   [`super::Stored`]); one whose checksum isn't (the lists were changed,
//!   here or by an older app, the keyboard library or the system is
//!   another) is made anew from the lists ([`settle`]), as is a value that
//!   can't be read.
//! - A profile holds its own workflow where it holds an own or switched-off
//!   entry of one of the four lists or its own post-processing mode, and
//!   where its workflow says more than the lists can (`lossless` false);
//!   every other profile follows the defaults'. No other value moves:
//!   `own` gains or loses `workflow` only, `own_entries` stay.
//! - The lists and the mode stay in the file and are written as before,
//!   so an older app, which reads no `workflow`, works with them as before
//!   the update.
//! - Every workflow is kept beside the settings in `workflows.json`
//!   ([`Kept`], through the port's `SettingsFile::kept_workflows`), with the
//!   checksum it came from. A layer that comes without a workflow (an older
//!   app wrote the file) gets the kept one back where the checksums match;
//!   else the lists apply, and where the kept one said something else the
//!   core says once that it can be restored ([`to_offer`], [`told`],
//!   [`restore_earlier`]; the page's button comes with W10).
//!
//! What runs is the stored workflow where it is what the lists make
//! ([`runs`]); a workflow the lists can't say (only a newer app or a
//! restore makes one) is kept and written back, but until the run reads
//! more than the lists' origins the lists' workflow runs, and the log says
//! so. An exit with a step this version doesn't know is an error of the
//! checks (`Problem::UnknownStep`): such a workflow never runs.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::from_lists::{from_lists, Made};
use super::model::{Extra, Stored, Workflow};
use crate::append_text::KeyPlatform;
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
    #[serde(flatten)]
    pub extra: Extra,
}

/// The SHA-256, in hex, of what [`from_lists`] makes a workflow from: the
/// four lists, the post-processing mode, the hold time, the system and the
/// keyboard library.
pub fn checksum(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> String {
    let made_from = serde_json::json!({
        "start_keys": values.start_keys,
        "hold_keys": values.hold_keys,
        "end_keys": values.end_keys,
        "instruction_keys": values.instruction_keys,
        "post_process_mode": values.post_process_mode,
        "hold_ms": hold_ms,
        "system": format!("{platform:?}"),
        "keyboard": library,
    });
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
    let mut workflow = workflow.clone();
    let note = FromLists {
        sha256: sha256.to_string(),
        lossless,
        extra: Extra::new(),
    };
    workflow.extra.insert(
        FROM_LISTS.to_string(),
        serde_json::to_value(note).unwrap_or(Value::Null),
    );
    workflow.to_json()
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

/// Whether the lists say all of `stored`.
fn lossless(stored: &Value) -> bool {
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
    #[serde(flatten)]
    pub extra: Extra,
}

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
struct Making {
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    made: std::cell::RefCell<BTreeMap<String, Value>>,
}

impl Making {
    fn of(settings: &AppSettings, platform: KeyPlatform) -> Self {
        Self {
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
        let made = stored_form(&made.workflow, sha256, true);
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

/// The workflow a layer with `values` holds: its own where it is noted as
/// made from them, else the one `kept` keeps for them where the layer
/// comes without one; `None` where neither is so.
fn current(values: &ProfileValues, sha256: &str, kept: Option<&KeptLayer>) -> Option<Value> {
    match &values.workflow {
        // A value that doesn't read is made anew, whatever it notes.
        Some(stored)
            if made_from(stored, sha256)
                && !matches!(Stored::read(stored), Stored::Unreadable { .. }) =>
        {
            Some(stored.clone())
        }
        None => kept
            .filter(|kept| kept.sha256 == sha256 && made_from(&kept.workflow, sha256))
            .map(|kept| kept.workflow.clone()),
        Some(_) => None,
    }
}

/// The workflow the lists make for a layer that holds no current one, and
/// what it replaced where that said something the lists don't: a
/// workflow the lists couldn't say, one that doesn't read or is of a newer
/// form; for a layer an older app wrote without one, the one `kept` keeps,
/// where it is such. One the old lists said all of is what they said: the
/// lists as they are now replace it, as a change of them here does.
fn made_anew(
    making: &Making,
    values: &ProfileValues,
    sha256: &str,
    kept: Option<&KeptLayer>,
) -> Layer {
    let workflow = making.made(values, sha256);
    let same = |other: &Value| match (Workflow::from_json(other), Workflow::from_json(&workflow)) {
        (Ok(other), Ok(made)) => body(&other) == body(&made),
        _ => false,
    };
    let says_more =
        |stored: &Value| !matches!(Stored::read(stored), Stored::Known(_)) || !lossless(stored);
    let earlier = match &values.workflow {
        Some(stored) => Some(stored),
        None => kept.map(|kept| &kept.workflow),
    }
    .filter(|stored| says_more(stored) && !same(stored))
    .cloned();
    Layer {
        workflow: Some(workflow),
        sha256: sha256.to_string(),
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
        for (id, workflow) in self.profiles {
            if let Some(profile) = settings.profiles.iter_mut().find(|p| p.id == id) {
                profile.values.workflow = Some(workflow);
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

/// Brings every layer's workflow in line with its lists (module comment):
/// keeps what is current, restores from `kept` what an older app dropped,
/// makes anew what isn't, follows the lists' coupling, and sets the flat
/// copy. Returns whether the settings changed, and the workflows to keep.
pub fn settle(settings: &mut AppSettings, platform: KeyPlatform, kept: Option<&Kept>) -> Settled {
    let making = Making::of(settings, platform);
    let kept_layer = |id: &str| kept.and_then(|kept| kept.layers.get(id));
    let mut layers: BTreeMap<String, Layer> = BTreeMap::new();
    let mut changed = false;
    // Sets `slot` to `workflow` where it holds something else; compared in
    // place rather than cloned before and after, since every change of the
    // settings settles them.
    let mut put = |slot: &mut Option<Value>, workflow: Option<&Value>| {
        if slot.as_ref() != workflow {
            *slot = workflow.cloned();
            changed = true;
        }
    };

    let Some(defaults) = settings.default_values.as_mut() else {
        return Settled {
            changed: false,
            kept: kept.cloned().unwrap_or_default(),
        };
    };
    let sha256 = making.checksum(defaults);
    let layer = match current(defaults, &sha256, kept_layer(DEFAULT_PROFILE_ID)) {
        Some(workflow) => Layer {
            workflow: Some(workflow),
            sha256,
            earlier: None,
        },
        None => made_anew(&making, defaults, &sha256, kept_layer(DEFAULT_PROFILE_ID)),
    };
    put(&mut defaults.workflow, layer.workflow.as_ref());
    let defaults_workflow = layer.workflow.clone().unwrap_or(Value::Null);
    layers.insert(DEFAULT_PROFILE_ID.to_string(), layer);

    let mut own_changed = false;
    for profile in settings.profiles.iter_mut() {
        let sha256 = making.checksum(&profile.values);
        let kept = kept_layer(&profile.id);
        let found = current(&profile.values, &sha256, kept);
        let own = match &found {
            Some(workflow) => lists_own(profile) || !lossless(workflow),
            None => lists_own(profile),
        };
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
                sha256,
                earlier,
            }
        } else {
            own_changed |= profile.own.insert(FIELD.to_string());
            match found {
                Some(workflow) => Layer {
                    workflow: Some(workflow),
                    sha256,
                    earlier: None,
                },
                None => made_anew(&making, &profile.values, &sha256, kept),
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
    let changed = changed || own_changed;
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
            && before.and_then(|b| b.earlier.as_ref()).is_none()
        {
            continue;
        }
        let earlier = match layer.earlier {
            Some(workflow) => {
                log::info!("The workflow of layer {id} follows its lists; the one before is kept to restore");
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
                extra: before
                    .map(|before| before.extra.clone())
                    .unwrap_or_default(),
            },
        );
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
/// earlier one goes. Fails where nothing is kept for `id` or the layer
/// is gone.
pub fn restore_earlier(
    settings: &mut AppSettings,
    kept: &mut Kept,
    id: &str,
    platform: KeyPlatform,
) -> Result<(), String> {
    let making = Making::of(settings, platform);
    let earlier = kept
        .layers
        .get(id)
        .and_then(|layer| layer.earlier.clone())
        .ok_or_else(|| format!("workflow-nothing-to-restore:{id}"))?;
    let restore = |values: &mut ProfileValues| {
        let sha256 = making.checksum(values);
        let made = from_lists(values, making.hold_ms, making.platform, making.library).workflow;
        let workflow = match Workflow::from_json(&earlier.workflow) {
            Ok(workflow) => {
                let lossless = body(&workflow) == body(&made);
                stored_form(&body(&workflow), &sha256, lossless)
            }
            // Of a newer form or unreadable: as it was, never run.
            Err(_) => {
                let mut value = earlier.workflow.clone();
                if let Some(map) = value.as_object_mut() {
                    let note = FromLists {
                        sha256: sha256.clone(),
                        lossless: false,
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
        (workflow, sha256)
    };
    let (workflow, sha256) = if id == DEFAULT_PROFILE_ID {
        let defaults = settings
            .default_values
            .as_mut()
            .ok_or_else(|| "workflow-no-defaults".to_string())?;
        restore(defaults)
    } else {
        let profile = settings
            .profiles
            .iter_mut()
            .find(|profile| profile.id == id)
            .ok_or_else(|| format!("workflow-profile-gone:{id}"))?;
        profile.own.insert(FIELD.to_string());
        restore(&mut profile.values)
    };
    if let Some(layer) = kept.layers.get_mut(id) {
        layer.workflow = workflow;
        layer.sha256 = sha256;
        layer.earlier = None;
    }
    // Profiles that follow the defaults follow a restored one too; the
    // flat copy is the layer's in use.
    let settled = settle(settings, platform, Some(kept));
    *kept = settled.kept;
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
/// these very values and the lists say all of it, with the origins of the
/// lists' exits it is made of; else what the lists make.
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
    if !made_from(stored, &checksum(values, hold_ms, platform, library)) {
        return (made, Source::Lists);
    }
    match Workflow::from_json(stored) {
        Ok(workflow) if lossless(stored) && body(&workflow) == made.workflow => (
            Made {
                workflow: body(&workflow),
                ..made
            },
            Source::Stored,
        ),
        _ => {
            log::info!(
                "The stored workflow says more than the lists; until it can run, the lists' runs"
            );
            (made, Source::Lists)
        }
    }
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

#[cfg(test)]
mod tests;

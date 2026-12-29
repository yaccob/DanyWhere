//! The page "Workflow" changing a layer's workflow (W10): what it reads of
//! the stored workflow to offer its changes ([`editing`]), a change as the
//! window hands it over ([`edit`]) and what it would leave ([`foreseen()`]),
//! the starting picture ([`start_over`])
//! and the previous state ([`previous`]). Each only reads and hands on: the operations and
//! their checks are [`super::edit`], storing them [`super::stored`]; a
//! later form of the picture calls the same functions.

use serde::Serialize;
use serde_json::Value;
use specta::Type;

use super::checks::Phase;
use super::complete::changing::puts_back;
use super::edit::taken_away::only_removes;
use super::edit::{Edit, Told};
use super::from_lists::Origin;
use super::keys_at::{keys_at, KeysAt};
use super::model::{On, Stored, Workflow};
use super::stored::{self, since, Source};
use super::view::PiecesView;
use crate::append_text::KeyPlatform;
use crate::end_keys::EndChoice;
use crate::profile_layers::Scope;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::AppSettings;

/// What a change did, for the window: what to tell, and the change that
/// undoes it (handed back as it is, `Edit::Replace`).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct WorkflowEdited {
    pub told: Told,
    pub undo: Option<Value>,
    /// After another key for one box: where the one it had still is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stays: Option<KeyStays>,
}

/// A key other boxes are still on, once one box got another.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct KeyStays {
    /// The key.
    pub keys: String,
    /// The boxes on it, by the ids they had before the change.
    pub exits: Vec<String>,
    /// The boxes that went to the other key, by those ids.
    pub moved: Vec<String>,
    /// The change that puts them on the new key, too, in place of the one just
    /// made (handed back as it is, `Edit::RenameInstead`).
    pub there_too: Value,
}

impl KeyStays {
    /// After `edit`, which `undo` takes back, where its key `stays`; `None`
    /// where that was no box's key, or no other box is on it.
    fn after(edit: &Edit, stays: Option<stored::KeyStays>, undo: Option<&Value>) -> Option<Self> {
        let (Edit::ChangeKey { keys: to, .. }, Some(undo)) = (edit, undo) else {
            return None;
        };
        let stored::KeyStays { keys, exits, moved } = stays?;
        let mut there_too = serde_json::json!({
            "op": "rename_instead",
            "undo": undo,
            "from": keys,
            "to": to.trim(),
        });
        // It takes the change back as the undo does, and so holds as long
        // (`since::holds`).
        there_too[since::LEFT] = undo[since::LEFT].clone();
        Some(Self {
            keys,
            exits,
            moved,
            there_too,
        })
    }
}

/// One exit of the stored workflow as the page offers it to be changed.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct EditableExit {
    pub id: String,
    pub from: u32,
    /// `press`, `release`, `time` or `command`.
    pub on: String,
    /// Its key, or for a command its command.
    pub keys: Option<String>,
    /// A hold time of its own.
    pub ms: Option<u32>,
    pub to: u32,
    /// Its steps as the file has them, for an exit added to do the same.
    pub steps: Value,
    /// Where it differs from the workflow's rule for the pieces, as the
    /// file has it; null: nowhere.
    pub pieces: Value,
    /// The exits a dictation's end reads alike carry the same name here
    /// (`edit::of_end::end_groups`); none for an exit that ends nothing.
    pub end: Option<String>,
    /// The phase of the circle it leaves: `idle`, `secret`, `text` or
    /// `instruction`.
    pub phase: String,
    /// The entry of the lists whose name the dictation keeps for this end
    /// (History, a refusal naming the key): an end, hold or instruction
    /// shortcut, by the end it stands for; none for an exit that starts,
    /// cuts or ends otherwise.
    pub entry: Option<ExitEntry>,
}

/// An entry of the four lists, by list and id.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct ExitEntry {
    /// `end_keys`, `hold_keys` or `instruction_keys`.
    pub list: String,
    pub id: String,
}

impl ExitEntry {
    /// The entry an exit that stands for `origin` keeps its name in: the
    /// end, hold or instruction shortcut it ends a recording as.
    fn of(origin: &Origin) -> Option<Self> {
        let Origin::Ends(choice) = origin else {
            return None;
        };
        let (list, id) = match choice {
            EndChoice::Key(id) => ("end_keys", id),
            EndChoice::Held(id) => ("hold_keys", id),
            EndChoice::Instruction(id) => ("instruction_keys", id),
            _ => return None,
        };
        Some(Self {
            list: list.to_string(),
            id: id.clone(),
        })
    }
}

/// The workflow's defaults of its own (W11): whether earlier dictations go
/// along, and what becomes of the pieces; the other 43 are the layer's
/// values (`step_values::PARAMETERS`).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct WorkflowDefaultsView {
    pub earlier_dictations: bool,
    pub pieces: PiecesView,
}

impl WorkflowDefaultsView {
    fn of(workflow: &Workflow) -> Self {
        Self {
            earlier_dictations: workflow.defaults.earlier_dictations,
            pieces: PiecesView::of(&workflow.default_pieces()),
        }
    }
}

/// One of the 43 values a step may hold its own of, with the actions whose
/// steps may (`step_values::Parameter`).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct ParameterView {
    pub name: String,
    pub actions: Vec<String>,
}

/// The name a person gave a circle.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct CircleName {
    pub circle: u32,
    pub name: String,
}

/// The stored workflow of one layer, as the page changes it.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct WorkflowEditing {
    /// Whether the page can change it: a workflow this build reads.
    pub editable: bool,
    /// Whether the stored workflow is the one that runs; else the lists'
    /// runs (a changed one with an error, or one of another system).
    pub runs: bool,
    /// Whether it says more than the lists can.
    pub changed: bool,
    pub hold_ms: u32,
    /// In a profile, its own and switched-off entries of the four lists,
    /// which its starting picture takes away for good (the page asks
    /// first where there are any); 0 in the defaults.
    pub own_entries: u32,
    /// Its circles, rest (0) first.
    pub circles: Vec<u32>,
    /// The names a person gave circles, changed with
    /// `Edit::SetCircleName`; a circle without a name isn't in it.
    pub circle_names: Vec<CircleName>,
    pub exits: Vec<EditableExit>,
    /// Every circle, rest included, with the keys down in it.
    pub keys_at: Vec<KeysAt>,
    /// The workflow's defaults of its own as they are, and as the factory
    /// has them.
    pub defaults: WorkflowDefaultsView,
    pub factory: WorkflowDefaultsView,
    /// The values a step may hold its own of.
    pub parameters: Vec<ParameterView>,
}

/// The layer id of `scope`.
fn layer_id(scope: &Scope) -> &str {
    match scope {
        Scope::Defaults => DEFAULT_PROFILE_ID,
        Scope::Profile { id } => id,
    }
}

/// The values of `scope`'s layer with the workflow it holds or follows.
pub(crate) fn values_of(settings: &AppSettings, scope: &Scope) -> Option<ProfileValues> {
    let values = match scope {
        Scope::Defaults => settings
            .default_values
            .clone()
            .unwrap_or_else(|| ProfileValues::from_settings(settings)),
        Scope::Profile { id } => settings
            .profiles
            .iter()
            .find(|profile| &profile.id == id)?
            .values
            .clone(),
    };
    Some(stored::followed(settings, values))
}

/// How many entries of the four lists profile `scope` holds as its own or
/// switched off (`Profile::own_entries`); 0 for the defaults.
fn own_entries_of(settings: &AppSettings, scope: &Scope) -> u32 {
    let Scope::Profile { id } = scope else {
        return 0;
    };
    let Some(profile) = settings.profiles.iter().find(|profile| &profile.id == id) else {
        return 0;
    };
    let count: usize = stored::LISTS
        .iter()
        .filter_map(|list| profile.own_entries.get(*list))
        .map(|held| held.own.len() + held.off.len())
        .sum();
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// What the page can change of `scope`'s workflow on `platform`; none for
/// a profile that isn't there.
pub fn editing(
    settings: &AppSettings,
    scope: &Scope,
    platform: KeyPlatform,
) -> Option<WorkflowEditing> {
    let values = values_of(settings, scope)?;
    let own_entries = own_entries_of(settings, scope);
    let read = values.workflow.as_ref().map(Stored::read);
    let (_, source) = stored::runs(
        &values,
        settings.hold_threshold_ms,
        platform,
        settings.keyboard_implementation,
    );
    let factory = WorkflowDefaultsView::of(&Workflow::new(settings.hold_threshold_ms));
    let parameters = super::step_values::PARAMETERS
        .iter()
        .map(|parameter| ParameterView {
            name: parameter.name.to_string(),
            actions: parameter
                .actions
                .iter()
                .map(|action| action.name().to_string())
                .collect(),
        })
        .collect();
    let Some(Stored::Known(workflow)) = read else {
        return Some(WorkflowEditing {
            editable: false,
            runs: false,
            changed: false,
            hold_ms: u32::try_from(settings.hold_threshold_ms).unwrap_or(u32::MAX),
            own_entries,
            circles: vec![super::model::REST],
            circle_names: Vec::new(),
            exits: Vec::new(),
            keys_at: Vec::new(),
            defaults: factory.clone(),
            factory,
            parameters,
        });
    };
    let changed = !values.workflow.as_ref().is_some_and(stored::lossless);
    let lists = stored::lists_beside(
        values.workflow.as_ref(),
        &values,
        settings.hold_threshold_ms,
        platform,
        stored::library_stored_for(settings, platform),
    );
    let groups = super::edit::of_end::end_groups(&workflow, &lists);
    let origins = super::edit::origins_of(&workflow, &lists);
    let phases = super::checks::phases_of(&workflow);
    Some(WorkflowEditing {
        editable: true,
        runs: source == Source::Stored,
        changed,
        hold_ms: u32::try_from(workflow.hold_ms).unwrap_or(u32::MAX),
        own_entries,
        circles: workflow.circle_numbers(),
        circle_names: workflow
            .circle_numbers()
            .into_iter()
            .filter_map(|circle| {
                Some(CircleName {
                    circle,
                    name: workflow.circle_name(circle)?.to_string(),
                })
            })
            .collect(),
        exits: workflow
            .exits
            .iter()
            .map(|exit| EditableExit {
                id: exit.id.clone(),
                from: exit.from,
                on: match &exit.on {
                    On::Press => "press".to_string(),
                    On::Release => "release".to_string(),
                    On::Time => "time".to_string(),
                    On::Command => "command".to_string(),
                    On::Unknown(name) => name.clone(),
                },
                keys: exit.keys.clone(),
                ms: exit.ms.map(|ms| u32::try_from(ms).unwrap_or(u32::MAX)),
                to: exit.to,
                steps: serde_json::to_value(&exit.steps).unwrap_or(Value::Null),
                pieces: exit
                    .pieces
                    .as_ref()
                    .map(|pieces| serde_json::to_value(pieces).unwrap_or(Value::Null))
                    .unwrap_or(Value::Null),
                end: groups.get(&exit.id).cloned(),
                phase: match phases.get(&exit.from) {
                    Some(Phase::Secret) => "secret",
                    Some(Phase::Text) => "text",
                    Some(Phase::Instruction) => "instruction",
                    _ => "idle",
                }
                .to_string(),
                entry: origins.get(&exit.id).and_then(ExitEntry::of),
            })
            .collect(),
        keys_at: keys_at(&workflow),
        defaults: WorkflowDefaultsView::of(&workflow),
        factory,
        parameters,
    })
}

/// Changes `scope`'s workflow by `edit` as the window hands it over
/// (`Edit` in its JSON form); refused with the refusal's code, nothing
/// changed: `edit::apply`'s, or `end-not-on-linux:<keys>` where it would
/// bring an end that never ends a recording on `platform`
/// ([`brings_an_unheard_end`]), or `since::CHANGED_SINCE` for an undo that
/// would write over what changed since. Called under
/// `update_settings`' lock.
///
/// Told with it is what left the picture beside the box it was made to
/// ([`left_picture`]).
pub fn edit(
    settings: &mut AppSettings,
    scope: &Scope,
    edit: &Value,
    platform: KeyPlatform,
) -> Result<WorkflowEdited, String> {
    let before = settings.clone();
    let mut done = change(settings, scope, edit, platform)?;
    done.told = left_picture::told(done.told, &before, settings, scope, edit);
    Ok(done)
}

/// [`edit`], told as the workflow alone says it.
fn change(
    settings: &mut AppSettings,
    scope: &Scope,
    edit: &Value,
    platform: KeyPlatform,
) -> Result<WorkflowEdited, String> {
    let handed = edit;
    let edit: Edit =
        serde_json::from_value(handed.clone()).map_err(|error| format!("unreadable:{error}"))?;
    if puts_back(&edit) {
        since::holds(handed, settings, layer_id(scope))?;
    }
    let mut next = settings.clone();
    let done = stored::edit_layer(&mut next, layer_id(scope), &edit, platform)
        .map_err(|refused| refused.code)?;
    if let Some(keys) = brings_an_unheard_end(settings, &next, scope, &edit, platform) {
        return Err(format!("{}:{keys}", super::view::END_NOT_ON_LINUX));
    }
    let undo = done.undo.map(|undo| {
        let undo = serde_json::to_value(undo).unwrap_or(Value::Null);
        since::noted_once_stored(undo, settings, &next, layer_id(scope), platform)
    });
    *settings = next;
    Ok(WorkflowEdited {
        told: done.told,
        stays: KeyStays::after(&edit, done.stays, undo.as_ref()),
        undo,
    })
}

/// The key of an end `edit` brought into `scope`'s workflow, from `before`
/// to `after`, that could never end a recording on `platform`
/// (`registration::ends_never_heard`): more boxes end by it than before. One
/// that is there already, by the lists or from another computer, stays and
/// may be changed otherwise. Two changes always go in, and the box says what
/// no longer works: an undo, and one that only takes boxes away, for which
/// nobody chose a key.
fn brings_an_unheard_end(
    before: &AppSettings,
    after: &AppSettings,
    scope: &Scope,
    edit: &Edit,
    platform: KeyPlatform,
) -> Option<String> {
    if matches!(edit, Edit::Replace { .. }) || only_removes(edit) {
        return None;
    }
    let unheard = |settings: &AppSettings| -> Vec<String> {
        let library = stored::library_stored_for(settings, platform);
        super::view::that_runs(settings, scope, platform)
            .map(|(_, made)| {
                super::registration::ends_never_heard(&made, platform, library)
                    .into_iter()
                    .map(|(_, keys)| keys.to_string())
                    .collect()
            })
            .unwrap_or_default()
    };
    let (had, has) = (unheard(before), unheard(after));
    let boxes_on = |ends: &[String], keys: &str| {
        let on = |other: &&String| crate::key_sides::identical_press(other, keys);
        ends.iter().filter(on).count()
    };
    has.iter()
        .find(|keys| boxes_on(&has, keys) > boxes_on(&had, keys))
        .cloned()
}

/// The factory's values of the defaults, which their starting picture
/// takes.
pub fn factory_values() -> ProfileValues {
    let factory = crate::settings::get_default_settings();
    factory
        .default_values
        .clone()
        .unwrap_or_else(|| ProfileValues::from_settings(&factory))
}

/// Why [`edit`] wouldn't take `edit` of `scope`'s workflow as it is stored
/// now, by the refusal's code; `None` where it would. Nothing is changed: the
/// form of a new exit asks before the person adds it, and the page before it
/// offers a box's new key for the other boxes ([`KeyStays::there_too`]).
pub fn refusal(
    settings: &AppSettings,
    scope: &Scope,
    edit: &Value,
    platform: KeyPlatform,
) -> Option<String> {
    let mut next = settings.clone();
    let refused = change(&mut next, scope, edit, platform).err();
    refused.or_else(|| stored::refusal(settings, &next, platform))
}

/// The starting picture of `scope` (`stored::start_over`): the defaults'
/// in a profile, the factory's in the defaults, whose values `factory`
/// are.
pub fn start_over(
    settings: &mut AppSettings,
    scope: &Scope,
    factory: &ProfileValues,
    platform: KeyPlatform,
) -> Result<(), String> {
    stored::start_over(settings, layer_id(scope), factory, platform).map_err(|refused| refused.code)
}

/// Makes `scope`'s workflow from `template` (`stored::apply_template`):
/// the page asks first. Gives back what takes it back, as the window
/// hands it to [`undo_template`]; refused with its code, nothing changed.
/// Called under `update_settings`' lock.
pub fn apply_template(
    settings: &mut AppSettings,
    scope: &Scope,
    template: super::templates::Template,
    platform: KeyPlatform,
) -> Result<Value, String> {
    let before = settings.clone();
    let undo = stored::apply_template(settings, layer_id(scope), template, platform)
        .map_err(|refused| refused.code)?;
    serde_json::to_value(undo)
        .map(|undo| since::noted_once_stored(undo, &before, settings, layer_id(scope), platform))
        .map_err(|error| error.to_string())
}

/// Takes a template back as [`apply_template`] handed it out
/// (`stored::undo_template`), or brings back what a change replaced
/// (`stored::ReplacedWorkflows::undo`, a list of the same, all of it or
/// nothing); refused with `since::CHANGED_SINCE` where anything it writes
/// over changed since then in one of its layers, or where a workflow a
/// person changed would be lost by it, another layer's or the one it brings
/// back (`since::loses_a_workflow`). Called under `update_settings`' lock.
pub fn undo_template(settings: &mut AppSettings, undo: &Value) -> Result<(), String> {
    let each = match undo {
        Value::Array(each) => each.as_slice(),
        one => std::slice::from_ref(one),
    };
    let mut next = settings.clone();
    let mut undone = Vec::new();
    for handed in each {
        let undo: stored::TemplateUndo = serde_json::from_value(handed.clone())
            .map_err(|error| format!("unreadable:{error}"))?;
        since::holds(handed, settings, &undo.layer)?;
        stored::undo_template(&mut next, &undo).map_err(|refused| refused.code)?;
        undone.push(undo);
    }
    let platform = crate::settings::system_platform();
    if since::loses_a_workflow(settings, &next, &undone, platform) {
        return Err(since::CHANGED_SINCE.to_string());
    }
    *settings = next;
    Ok(())
}

/// [`undo_template`], and what makes the change again right after it: the
/// same that takes the undo back, as [`undo_template`] reads it. `None`
/// where that wouldn't bring every layer to exactly where the undo found it,
/// so that a "Redo" is all of the change or isn't there.
pub fn take_back(
    settings: &mut AppSettings,
    undo: &Value,
    platform: KeyPlatform,
) -> Result<Option<Value>, String> {
    let before = settings.clone();
    undo_template(settings, undo)?;
    let after = since::settled(&before, settings, platform);
    let layers = match undo {
        Value::Array(each) => each.iter().collect(),
        one => vec![one],
    };
    let again = layers.into_iter().map(|undone| {
        let id = undone.get("layer")?.as_str()?;
        since::back_to(&before, &after, id)
    });
    let Some(again) = again.collect::<Option<Vec<_>>>().map(Value::Array) else {
        return Ok(None);
    };
    let mut tried = after.clone();
    let done = undo_template(&mut tried, &again);
    let same = done.is_ok() && since::same_values(&before, &tried, &after, platform);
    Ok(same.then_some(again))
}

/// Why [`undo_template`] wouldn't take `undo` now; nothing is changed.
pub fn undo_refusal(settings: &AppSettings, undo: &Value) -> Option<String> {
    undo_template(&mut settings.clone(), undo).err()
}

mod foreseen;
mod left_picture;
pub mod previous;

pub use foreseen::{foreseen, StateForeseen, WorkflowForeseen};

#[cfg(test)]
mod tests;

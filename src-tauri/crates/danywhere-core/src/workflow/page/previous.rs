//! What the page "Workflow" says of the previous state of a layer's
//! workflow (`super::super::stored::previous`) before it brings it back:
//! when it was left, what is otherwise in it than now, what it names that
//! isn't there any more, and why it can't come back where it can't.

use std::collections::HashSet;

use serde::Serialize;
use serde_json::Value;
use specta::Type;

use super::layer_id;
use crate::append_text::KeyPlatform;
use crate::profile_layers::Scope;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID, WORKFLOW_FIELD};
use crate::settings::{AppSettings, PostProcessMode};
use crate::workflow::checks::{phases_of, Phase};
use crate::workflow::model::{On, Stored, Trigger, Workflow, OTHER_KEY};
use crate::workflow::stored::{self, Kept, MadeBy};

/// The previous state of a layer's workflow, before it is brought back.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct PreviousWorkflow {
    /// Names it for [`restore`].
    pub id: String,
    /// When the change after it was made, in milliseconds since the epoch;
    /// none where an older version kept it.
    pub at_ms: Option<i64>,
    pub changes: WorkflowChanges,
    /// What its steps name that isn't there any more. It comes back all the
    /// same, with the steps that name it.
    pub missing: Vec<MissingPart>,
    /// Why it can't come back as it was, as a refusal's code; then nothing
    /// is brought back.
    pub blocked: Option<String>,
}

/// What is otherwise in the previous state than in the layer now.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Type)]
pub struct WorkflowChanges {
    /// The keys that do something else, or nothing in one of the two.
    pub keys: Vec<String>,
    /// The commands from outside do something else.
    pub commands: bool,
    /// Its hold time, where it is another one.
    pub hold_ms: Option<u32>,
    /// Its defaults of its own are others: the rule for the pieces, or
    /// whether earlier dictations go along.
    pub defaults: bool,
    /// When a dictation was post-processed, where that is otherwise.
    pub mode: Option<PostProcessMode>,
    /// The profile followed the defaults' workflow and now has its own.
    pub follows_again: bool,
    /// The names its shortcuts have again.
    pub names: Vec<String>,
    /// Something else is otherwise, such as where a box leads.
    pub otherwise: bool,
}

/// Something a step names that isn't there any more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct MissingPart {
    pub kind: MissingKind,
    /// Its name, for a model; a prompt, a provider or a word list that is
    /// gone took its name along.
    pub name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MissingKind {
    Prompt,
    SpeechModel,
    Provider,
    LanguageModel,
    WordList,
}

/// A speech model as this computer knows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SpeechModelHere {
    pub name: Option<String>,
    /// A dictation can use it: its files are here, or a server holds it.
    pub usable: bool,
}

/// The previous state of `scope`'s workflow on `platform`, if there is one
/// to bring back; `speech_model` says what is known of a speech model.
pub fn previous(
    settings: &AppSettings,
    kept: Option<&Kept>,
    scope: &Scope,
    platform: KeyPlatform,
    speech_model: &dyn Fn(&str) -> SpeechModelHere,
) -> Option<PreviousWorkflow> {
    let id = layer_id(scope);
    let previous = stored::previous(settings, kept, id, platform)?;
    let now = values_of(settings, id)?;
    let brought_back = stored::with_previous(settings, &previous, id, platform);
    let (then, blocked) = match &brought_back {
        Ok(next) => (values_of(next, id)?, None),
        // What it was, as far as it reads.
        Err(refused) => {
            let mut then = now.clone();
            then.workflow = previous
                .workflow()
                .or_else(|| stored::of_layer(settings, DEFAULT_PROFILE_ID))
                .cloned();
            (then, Some(refused.code.clone()))
        }
    };
    let followed = |settings: &AppSettings| {
        settings
            .profiles
            .iter()
            .any(|profile| profile.id == id && !profile.own.contains(WORKFLOW_FIELD))
    };
    let mut changes = changes(&now, &then);
    changes.follows_again = !followed(settings) && brought_back.as_ref().is_ok_and(followed);
    Some(PreviousWorkflow {
        id: previous.id.clone(),
        at_ms: previous.at_ms,
        changes,
        missing: missing(settings, &then, speech_model),
        blocked,
    })
}

/// The values of layer `id` with the workflow it holds or follows.
fn values_of(settings: &AppSettings, id: &str) -> Option<ProfileValues> {
    let scope = if id == DEFAULT_PROFILE_ID {
        Scope::Defaults
    } else {
        Scope::Profile { id: id.to_string() }
    };
    super::values_of(settings, &scope)
}

/// Brings `scope`'s previous state back, the one `state` names
/// (`stored::restore`); gives back what takes it back, as the window hands
/// it to [`super::undo_template`]. Called under `update_settings`' lock.
pub fn restore(
    settings: &mut AppSettings,
    kept: Option<&Kept>,
    scope: &Scope,
    state: &str,
    platform: KeyPlatform,
) -> Result<Value, String> {
    let before = settings.clone();
    let undo = stored::restore(settings, kept, layer_id(scope), state, platform)
        .map_err(|refused| refused.code)?;
    serde_json::to_value(undo)
        .map(|undo| {
            stored::since::noted_once_stored(undo, &before, settings, layer_id(scope), platform)
        })
        .map_err(|error| error.to_string())
}

/// How a change of the page was made, for what is kept of the state it
/// leaves: the page's undo hands back the whole workflow of before
/// (`Edit::Replace`), and nothing else does.
pub fn made_by(edit: &Value) -> MadeBy {
    if edit.get("op").and_then(Value::as_str) == Some("replace") {
        MadeBy::TakenBack
    } else {
        MadeBy::Changed
    }
}

fn known(values: &ProfileValues) -> Option<Workflow> {
    match Stored::read(values.workflow.as_ref()?) {
        Stored::Known(workflow) => Some(workflow),
        _ => None,
    }
}

/// What is otherwise in `then` than in `now`.
pub(in crate::workflow) fn changes(now: &ProfileValues, then: &ProfileValues) -> WorkflowChanges {
    let mut changes = WorkflowChanges {
        mode: (now.post_process_mode != then.post_process_mode).then_some(then.post_process_mode),
        names: names_back(now, then),
        ..WorkflowChanges::default()
    };
    let same = match (&now.workflow, &then.workflow) {
        (Some(now), Some(then)) => stored::same_workflow(now, then),
        _ => false,
    };
    let (Some(now), Some(then)) = (known(now), known(then)) else {
        changes.otherwise = true;
        return changes;
    };
    if now.hold_ms != then.hold_ms {
        changes.hold_ms = Some(u32::try_from(then.hold_ms).unwrap_or(u32::MAX));
    }
    changes.defaults = now.default_pieces() != then.default_pieces()
        || now.defaults.earlier_dictations != then.defaults.earlier_dictations;
    // By what each exit does first; only where that is the same in both, by
    // where each leads, since one exit added to a circle makes that circle
    // another one for every exit that reaches it.
    for with_target in [false, true] {
        for Named { exit, .. } in otherwise(&now, &then, with_target) {
            match (&exit.on, exit.keys) {
                (On::Command, _) => changes.commands = true,
                (_, None | Some(OTHER_KEY)) => {}
                (_, Some(keys)) => {
                    let has = |other: &String| crate::key_sides::identical_press(other, keys);
                    if !changes.keys.iter().any(has) {
                        changes.keys.push(keys.to_string());
                    }
                }
            }
        }
        if !changes.keys.is_empty() || changes.commands {
            break;
        }
    }
    let nothing_said = changes
        == WorkflowChanges {
            mode: changes.mode,
            names: changes.names.clone(),
            ..WorkflowChanges::default()
        };
    // Where the workflow is the same, a name or the mode may be all.
    let all_said = same && (changes.mode.is_some() || !changes.names.is_empty());
    changes.otherwise = nothing_said && !all_said;
    changes
}

/// `changes`, those of `then` against `now`, without what `then` does as
/// `was` did, though `now`, which stands between them, does it otherwise;
/// `None` where nothing is left of them.
pub(in crate::workflow) fn but_what_stays(
    mut changes: WorkflowChanges,
    [was, now, then]: [&ProfileValues; 3],
) -> Option<WorkflowChanges> {
    let (Some(was), Some(now), Some(then)) = (known(was), known(now), known(then)) else {
        return Some(changes);
    };
    // Also where an exit leads, so that nothing that changes is left out.
    let both = [false, true].map(|with_target| {
        let [was, now] = [&was, &now].map(|other| -> HashSet<Place> {
            let changed = otherwise(other, &then, with_target);
            changed.iter().flat_map(Named::places).collect()
        });
        &was & &now
    });
    let pressed = |keys: &str| {
        let on_a_key = both.iter().flatten().filter(|place| !place.command);
        let mut keys_there = on_a_key.filter_map(|place| place.keys.as_deref());
        keys_there.any(|other| crate::key_sides::identical_press(other, keys))
    };
    changes.keys.retain(|keys| pressed(keys));
    changes.commands &= both.iter().flatten().any(|place| place.command);
    changes.hold_ms = changes.hold_ms.filter(|_| was.hold_ms != then.hold_ms);
    changes.defaults &= was.default_pieces() != then.default_pieces()
        || was.defaults.earlier_dictations != then.defaults.earlier_dictations;
    (changes != WorkflowChanges::default()).then_some(changes)
}

/// Where an exit stands: its key, whether it is a command's, its event and its
/// time, and what is recorded there.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Place {
    keys: Option<String>,
    command: bool,
    at: String,
    phase: Option<Phase>,
}

/// The names shortcuts of `then` have and don't have in `now`.
fn names_back(now: &ProfileValues, then: &ProfileValues) -> Vec<String> {
    let named = |values: &ProfileValues| -> Vec<(&str, String, String)> {
        let fields = serde_json::to_value(values).unwrap_or_default();
        let text = |entry: &Value, field: &str| {
            let text = entry.get(field).and_then(Value::as_str);
            text.unwrap_or_default().trim().to_string()
        };
        stored::LISTS
            .into_iter()
            .flat_map(|list| {
                let entries = fields[list].as_array().cloned().unwrap_or_default();
                entries
                    .into_iter()
                    .map(move |entry| (list, text(&entry, "id"), text(&entry, "name")))
            })
            .filter(|(_, _, name)| !name.is_empty())
            .collect()
    };
    let now = named(now);
    let mut names: Vec<String> = Vec::new();
    for entry in named(then) {
        if !now.contains(&entry) && !names.contains(&entry.2) {
            names.push(entry.2);
        }
    }
    names
}

/// An exit at one of its keys, with what it does as one text: its event, key,
/// steps and rules, and
/// where it is asked for the ways out of the circle it leads to.
struct Named<'w> {
    exit: Trigger<'w>,
    does: String,
    /// What is recorded on the ways to where it stands; none where nothing leads
    /// there.
    phases: Vec<Option<Phase>>,
}

impl Named<'_> {
    /// Whether the two do the same in a recording both stand in: a new way into
    /// a state, or one that is gone, changes none of its other ways.
    fn is(&self, other: &Named) -> bool {
        self.does == other.does && self.phases.iter().any(|phase| other.phases.contains(phase))
    }

    /// Where it stands, once for each recording.
    fn places(&self) -> impl Iterator<Item = Place> + '_ {
        self.phases.iter().map(|phase| Place {
            keys: self.exit.keys.map(str::to_string),
            command: self.exit.on == On::Command,
            at: format!("{} {:?}", self.exit.on.name(), self.exit.ms),
            phase: *phase,
        })
    }
}

fn named_exits(workflow: &Workflow, with_target: bool) -> Vec<Named<'_>> {
    let phases = phases_of(workflow);
    let ways_out = |circle: u32| -> Vec<String> {
        let mut out: Vec<String> = workflow
            .triggers_from(circle)
            .map(|exit| format!("{} {:?}", exit.on.name(), exit.keys))
            .collect();
        out.sort();
        out
    };
    let named = workflow.triggers().map(|exit| {
        let does = serde_json::json!([exit.steps, exit.pieces, exit.ms]);
        let target = with_target.then(|| ways_out(exit.to));
        let recorded = phases.of(exit.from).iter().copied().map(Some);
        let phases: Vec<Option<Phase>> = recorded.collect();
        Named {
            exit,
            does: format!("{} {:?} {does} {target:?}", exit.on.name(), exit.keys),
            phases: if phases.is_empty() {
                vec![None]
            } else {
                phases
            },
        }
    });
    named.collect()
}

/// The exits of `then` that `now` doesn't have, and the other way round
/// ([`Named::is`]), each held against one of the other; with `with_target` also
/// by the ways out of the circle they lead to.
fn otherwise<'w>(now: &'w Workflow, then: &'w Workflow, with_target: bool) -> Vec<Named<'w>> {
    let [now, then] = [now, then].map(|workflow| named_exits(workflow, with_target));
    let mut pairs: Vec<Option<usize>> = vec![None; now.len()];
    let alone = |at: &usize| !pair(*at, &then, &now, &mut pairs, &mut HashSet::new());
    let alone: HashSet<usize> = (0..then.len()).filter(alone).collect();
    let then = then.into_iter().enumerate();
    let then = then
        .filter(|(at, _)| alone.contains(at))
        .map(|(_, exit)| exit);
    let now = now.into_iter().zip(pairs);
    let now = now.filter(|(_, pair)| pair.is_none()).map(|(exit, _)| exit);
    then.chain(now).collect()
}

/// Pairs the exit `at` of `of` with one of `others`, where another one may have
/// to change over to one that is free (`asked`: those tried already), so that as
/// many as can be are paired.
fn pair(
    at: usize,
    of: &[Named],
    others: &[Named],
    pairs: &mut [Option<usize>],
    asked: &mut HashSet<usize>,
) -> bool {
    for (one, other) in others.iter().enumerate() {
        if !of[at].is(other) || !asked.insert(one) {
            continue;
        }
        if pairs[one].is_none_or(|before| pair(before, of, others, pairs, asked)) {
            pairs[one] = Some(at);
            return true;
        }
    }
    false
}

/// What the steps of `values`' workflow name that isn't there any more: a
/// prompt, a speech model no dictation here can use, a provider, a model of
/// DanyWhere's own without its file, a word list.
fn missing(
    settings: &AppSettings,
    values: &ProfileValues,
    speech_model: &dyn Fn(&str) -> SpeechModelHere,
) -> Vec<MissingPart> {
    let mut missing: Vec<MissingPart> = Vec::new();
    let mut note = |kind, name: Option<String>| {
        let part = MissingPart { kind, name };
        if !missing.contains(&part) {
            missing.push(part);
        }
    };
    let Some(workflow) = known(values) else {
        return missing;
    };
    for step in workflow.exits.iter().flat_map(|exit| &exit.steps) {
        let own = |name: &str| step.values.get(name);
        let named = |name: &str| {
            own(name)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
        };
        if let Some(prompt) = step.prompt_id.as_deref().map(str::trim) {
            let there = settings
                .post_process_prompts
                .iter()
                .any(|known| known.id == prompt);
            if !prompt.is_empty() && !there {
                note(MissingKind::Prompt, None);
            }
        }
        if let Some(model) = named("selected_model") {
            let here = speech_model(model);
            if !here.usable {
                let name = here.name.unwrap_or_else(|| model.to_string());
                note(MissingKind::SpeechModel, Some(name));
            }
        }
        if let Some(list) = named("active_word_list_id") {
            if !values.word_lists.iter().any(|known| known.id == list) {
                note(MissingKind::WordList, None);
            }
        }
        if own("post_process_provider_id").is_none() && own("post_process_models").is_none() {
            continue;
        }
        let provider =
            named("post_process_provider_id").unwrap_or(values.post_process_provider_id.trim());
        let known = values
            .post_process_providers
            .iter()
            .find(|known| known.id == provider);
        let Some(known) = known else {
            note(MissingKind::Provider, None);
            continue;
        };
        if provider == crate::settings::LOCAL_MODEL_PROVIDER_ID {
            let model = match own("post_process_models") {
                Some(models) => models.get(provider).and_then(Value::as_str),
                None => values.post_process_models.get(provider).map(String::as_str),
            }
            .map(|model| model.trim())
            .unwrap_or_default();
            if !settings.local_models.on_disk(model) {
                // A blank id is the suggested model's.
                let name = if model.is_empty() {
                    &known.label
                } else {
                    model
                };
                note(MissingKind::LanguageModel, Some(name.to_string()));
            }
        }
    }
    missing
}

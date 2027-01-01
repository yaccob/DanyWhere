//! The changes of a workflow (W10): operations on the model ([`Edit`]), what to
//! tell the person of one ([`Told`]) and why it was refused ([`Refused`]).
//! [`super::change`] makes them to the box a person changed; here is what each
//! writes ([`change`]) and what a workflow has to say to be carried out.
//!
//! The operations know nothing of a picture: the page "Workflow" calls
//! them with exit ids, circle numbers and keys as the model has them, and
//! a later form of the picture (BPMN, a cut-out, circles for the phase
//! only) calls the same ones.
//!
//! What a change draws is stored where it can be read in one way (`change`): a
//! box that can't run as it stands doesn't ([`named`]), and every other one does.
//! Nor does an exit that starts, cuts or ends a recording and stands for nothing
//! the app can carry out: such an exit stands for the entry of the lists it was
//! made from, or for the one of the exit it was added like ([`LIKE`]), whose rule
//! for the pieces it takes too; an exit that starts a recording without either
//! ([`own_start`]), or at rest like one whose entry has its key there already,
//! starts under a binding of its own (`decide::own_binding`), and so do those a workflow
//! stored earlier notes one entry for. A changed workflow notes the entry each
//! exit stands for ([`STANDS_FOR`]), so it stays that entry whatever the
//! lists' numbering of their exits is later; undo ([`Edit::Replace`])
//! carries the entries a change took away from the lists
//! ([`ListEntry`]), which come back with it, and that a profile followed
//! the defaults' workflow, which it then follows again. An exit that ends a recording
//! has to say what the app carries out for its entry ([`carried_out`]):
//! whether the text is post-processed, inserted, typed after and which
//! keys follow, in that order; only the values its steps run with may
//! differ.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::checks::{faults, twice, CheckContext, KEY_TWICE};
use super::decide;
use super::from_lists::{Made, Origin};
use super::model::{Action, Exit, Extra, On, PiecesOverride, Step, Trigger, Workflow, REST};
use super::numbers::drawn;
use super::registration::ends_never_heard;
use super::runnable::{stays_at_rest, Lacks, Stopped};
use super::stored::NotedInProfiles;
use super::view::END_NOT_ON_LINUX;
use crate::key_sides::identical_press;

/// The shortest hold time the page takes.
pub const HOLD_MS_MIN: u64 = 50;
/// The longest hold time the page takes.
pub const HOLD_MS_MAX: u64 = 3000;
/// The longest name of a circle, in characters: the overlay and the tray
/// show it.
pub const CIRCLE_NAME_MAX: usize = 40;
/// The field of an exit added by a person that names the exit of the
/// lists whose entry it stands for (its end, its start, its instruction).
pub const LIKE: &str = "like";

/// A circle an exit leaves or reaches.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// A circle the workflow has.
    Circle(u32),
    /// A new circle: the next free number; within one [`Edit::Several`]
    /// the same `New(k)` is the same circle.
    New(u32),
}

/// One change of a workflow.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Edit {
    /// The exit's event and key (a hold time of its own goes where the
    /// event is no longer the time).
    SetEvent {
        exit: String,
        on: On,
        keys: Option<String>,
    },
    /// Every exit whose key is `from` gets `to`.
    RenameKey { from: String, to: String },
    /// The boxes `exits`, drawn as one, get the key `keys`; every other box on
    /// their key stays on it, the release of the old one too.
    ChangeKey { exits: Vec<String>, keys: String },
    /// The keys of the exit, any one of which does it, in their order: a key is
    /// added, taken away or another one here. Without `exit` those of the one
    /// added last, for a new one with several.
    SetKeys {
        #[serde(default)]
        exit: Option<String>,
        keys: Vec<String>,
    },
    /// The exit's steps, each with the values in which it differs from the
    /// workflow's defaults.
    SetSteps { exit: String, steps: Vec<Step> },
    /// Where the exit differs from the workflow's rule for the pieces.
    SetPieces {
        exit: String,
        pieces: Option<PiecesOverride>,
    },
    /// The circle the exit leads to.
    SetTarget { exit: String, to: Target },
    /// A new exit; `like` names an exit of the workflow whose entry of the
    /// lists it stands for, and whose rule for the pieces it has.
    AddExit {
        from: Target,
        on: On,
        keys: Option<String>,
        #[serde(default)]
        ms: Option<u64>,
        to: Target,
        #[serde(default)]
        steps: Vec<Step>,
        #[serde(default)]
        like: Option<String>,
    },
    /// The exit goes, and where the whole change only takes exits away, with it
    /// what one doesn't get to from rest any more (`change::leave_reached`).
    RemoveExit { exit: String },
    /// The workflow's hold time.
    SetHoldMs { ms: u64 },
    /// A time exit's own hold time; `None`: the workflow's.
    SetExitMs { exit: String, ms: Option<u64> },
    /// The steps of the exit, as [`Edit::SetSteps`]: of that one alone, which
    /// gets an end of its own where the others of its end do something else
    /// ([`of_end::untie`]).
    SetStepsOfEnd { exit: String, steps: Vec<Step> },
    /// Where the exit differs from the workflow's rule for the pieces, as
    /// [`Edit::SetPieces`], of that one alone as well.
    SetPiecesOfEnd {
        exit: String,
        pieces: Option<PiecesOverride>,
    },
    /// The workflow's default of whether earlier dictations go along with
    /// a post-processing ([`super::Defaults::earlier_dictations`]).
    SetEarlierDictations { value: bool },
    /// The workflow's default rule for the pieces
    /// ([`super::Defaults::pieces`]), as the file writes it.
    SetDefaultPieces { pieces: PiecesOverride },
    /// The name of a circle ([`Workflow::circle_name`]); `None`, an empty
    /// one or one of blanks takes the name away. Rest has no name of its
    /// own (`circle-name-of-rest`).
    SetCircleName {
        circle: Target,
        name: Option<String>,
    },
    /// Several changes, checked as one.
    Several { edits: Vec<Edit> },
    /// The whole workflow (undo: the one before a change), with the
    /// entries of the lists the change took away, which come back first
    /// (`stored::edit_layer`).
    Replace {
        workflow: Value,
        #[serde(default)]
        entries: Vec<ListEntry>,
        /// In a profile: it followed the defaults' workflow before the
        /// change, and follows it again, as it is by now; `workflow` is the
        /// one it takes where it got lists of its own since.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        follows: bool,
        /// In the defaults: what the change noted as own in the profiles.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        noted: NotedInProfiles,
    },
}

/// An entry of one of the lists, as it stood: in list `list` at `index`,
/// with how the layers held it, so it comes back coupled as it was.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct ListEntry {
    pub list: String,
    pub index: usize,
    pub entry: Value,
    /// In a profile: the entry was the defaults' and the profile followed
    /// it, rather than holding it as its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub followed: bool,
    /// The change left the entry in its list and gave it another
    /// combination: that one goes back, and what the entry got since stays.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub renamed: bool,
    /// In the defaults: the profiles that had the entry switched off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off_in: Vec<String>,
}

/// The field of a stored workflow that names, by exit id, the entry of
/// the lists each exit stands for ([`origins_of`]).
pub const STANDS_FOR: &str = "stands_for";

/// What to tell the person after a change.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Told {
    /// The change is in.
    Changed,
    /// Nothing changed.
    Unchanged,
}

/// Why a change was refused; nothing was stored. Its code names the
/// sentence the page says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub code: String,
}

impl Refused {
    /// A refusal of `code`.
    pub fn new(code: impl Into<String>) -> Self {
        Self { code: code.into() }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.code)
    }
}

/// A workflow after a change.
#[derive(Debug, Clone, PartialEq)]
pub struct Edited {
    pub workflow: Workflow,
    pub told: Told,
}

/// Where a change is checked: the checks' context and the workflow the
/// layer's lists make, whose entries the exits stand for.
pub struct EditContext<'a> {
    pub checks: CheckContext,
    pub lists: &'a Made,
}

/// The entries `workflow` notes its exits stand for ([`STANDS_FOR`]), by
/// exit id; `None` where it notes none (it is the lists', or of a form
/// before the note). An entry of a kind this build doesn't know (a newer
/// build's) is left out, so its exit stands for nothing here and the
/// workflow doesn't run, while it stays as that build wrote it.
pub fn noted_origins(workflow: &Workflow) -> Option<HashMap<String, Origin>> {
    let Value::Object(noted) = workflow.extra.get(STANDS_FOR)? else {
        return None;
    };
    Some(
        noted
            .iter()
            .filter_map(|(id, origin)| {
                serde_json::from_value(origin.clone())
                    .ok()
                    .map(|origin| (id.clone(), origin))
            })
            .collect(),
    )
}

/// Whether `workflow` notes anything for exit `id`, or for the exit it
/// was added `like`, readable here or not.
fn noted_at_all(workflow: &Workflow, id: &str, like: Option<&str>) -> bool {
    let Some(Value::Object(noted)) = workflow.extra.get(STANDS_FOR) else {
        return false;
    };
    noted.contains_key(id) || like.is_some_and(|like| noted.contains_key(like))
}

/// `workflow` noting the entry each of its exits stands for: as it notes
/// already, else as [`origins_of`] finds it in `lists` by the exit's id
/// (a workflow the lists make now, before its first change).
pub fn with_origins(workflow: &Workflow, lists: &Made) -> Workflow {
    if noted_origins(workflow).is_some() {
        return workflow.clone();
    }
    let origins: std::collections::BTreeMap<String, Origin> =
        origins_of(workflow, lists).into_iter().collect();
    let mut noted = workflow.clone();
    noted.extra.insert(
        STANDS_FOR.to_string(),
        serde_json::to_value(origins).unwrap_or(Value::Null),
    );
    noted
}

/// Leaves in `workflow`'s note only the exits it has.
pub(super) fn keep_origins_of_its_exits(workflow: &mut Workflow) {
    let ids: BTreeSet<String> = workflow.exits.iter().map(|exit| exit.id.clone()).collect();
    if let Some(Value::Object(noted)) = workflow.extra.get_mut(STANDS_FOR) {
        noted.retain(|id, _| ids.contains(id));
    }
}

/// `workflow` without what it notes beside its exits: what it was made
/// from, the entries they stand for, what a choice changed in them and which
/// numbers their states had; to compare two workflows by what they do.
pub fn bare(workflow: &Workflow) -> Workflow {
    let mut workflow = workflow.clone();
    workflow.extra.remove(super::stored::FROM_LISTS);
    workflow.extra.remove(STANDS_FOR);
    workflow.extra.remove(super::stored::BESIDE_CHOICE);
    workflow.extra.remove(drawn::DRAWN);
    workflow
}

/// The entry of the lists each exit of `workflow` stands for. Where the
/// workflow notes them ([`STANDS_FOR`]), as noted, each only while the
/// lists still have it (an entry another way took away stands for
/// nothing, and the workflow doesn't run); else by the exit's id in
/// `lists`, or the one of the exit it was added like. An exit that begins
/// a recording without either starts under a binding of its own ([`own_start`]),
/// and one that ends a recording like no other is an end of its own
/// ([`own_end`]).
pub fn origins_of(workflow: &Workflow, lists: &Made) -> HashMap<String, Origin> {
    let noted = noted_origins(workflow);
    let listed = |origin: &Origin| lists.origins.values().any(|other| other == origin);
    let mut origins = HashMap::new();
    for exit in &workflow.exits {
        let like = exit.extra.get(LIKE).and_then(Value::as_str);
        let own = || own_start(exit).or_else(|| own_end::of(exit));
        // An exit's own note decides, readable here or not; the note of
        // the exit it is like only where it has none of its own.
        let own_noted = noted_at_all(workflow, &exit.id, None);
        let origin = match &noted {
            Some(noted) => match if own_noted {
                noted.get(&exit.id)
            } else {
                like.and_then(|like| noted.get(like))
            } {
                Some(origin) if listed(origin) || own().as_ref() == Some(origin) => {
                    Some(origin.clone())
                }
                Some(_) => None,
                // A note this build can't read (a newer build's kind)
                // stands for nothing, not for a start of its own.
                None if noted_at_all(workflow, &exit.id, like) => None,
                None => own(),
            },
            None => lists
                .origins
                .get(&exit.id)
                .or_else(|| like.and_then(|like| lists.origins.get(like)))
                .cloned()
                .or_else(own),
        };
        if let Some(origin) = origin {
            origins.insert(exit.id.clone(), origin);
        }
    }
    tell_starts_apart(workflow, &mut origins);
    origins
}

/// The start of its own `exit` is: one of its steps begins a recording, whatever
/// becomes of the one before. Not where it stops that one first: a spoken
/// instruction begun then is cut from it, as an instruction key's.
fn own_start(exit: &Exit) -> Option<Origin> {
    let actions = exit.steps.iter().map(|step| &step.action);
    let mut before_a_stop = actions.take_while(|action| **action != Action::StopRecording);
    let starts = before_a_stop.any(|action| {
        use Action::{StartInstruction, StartRecording, StartSecret};
        matches!(action, StartRecording | StartSecret | StartInstruction)
    });
    starts.then(|| Origin::Starts {
        binding_id: decide::own_binding(exit),
    })
}

/// Gives every further start key of one entry of the lists a binding of its
/// own, as [`second_start`] does for one added now: a workflow stored
/// before that notes the entry for each of them, and its one binding would
/// go to the last. The entry stays with the key that is the lists' own,
/// else with the first one.
fn tell_starts_apart(workflow: &Workflow, origins: &mut HashMap<String, Origin>) {
    let presses = |added: bool| {
        workflow
            .exits_from(REST)
            .filter(move |exit| exit.on == On::Press && exit.extra.contains_key(LIKE) == added)
    };
    let mut bound: BTreeSet<String> = BTreeSet::new();
    for exit in presses(false).chain(presses(true)) {
        let Some(Origin::Starts { binding_id }) = origins.get(&exit.id) else {
            continue;
        };
        if !bound.insert(binding_id.clone()) && starts_openly(&exit.steps) {
            let binding_id = decide::binding_of_exit(&exit.id);
            origins.insert(exit.id.clone(), Origin::Starts { binding_id });
        }
    }
}

/// Whether `steps` start a recording that shows from the press on. Not a
/// secret start, which only a hold shortcut's binding has.
fn starts_openly(steps: &[Step]) -> bool {
    matches!(
        steps.first().map(|step| &step.action),
        Some(Action::StartRecording | Action::StartInstruction)
    )
}

/// `workflow`, read in `context`, with the entries its exits stand for in the
/// lists `read_by` gives for what of it runs, and with those of its boxes that
/// don't run as they stand ([`Made::not_carried_out`]): they are stored and
/// drawn, and every other box runs. First what is wrong with a box by itself
/// ([`faults`]); then, asked of what is left, since what doesn't run anyway
/// is in nobody's way, what the app can't carry out, an end Linux never hears,
/// and two boxes on one key in one state, neither of which is the one meant; but
/// beside one that leads somewhere or records, a press that stays at rest
/// ([`stays_at_rest`]) isn't, and stops alone.
pub fn named(
    workflow: &Workflow,
    context: &CheckContext,
    read_by: impl Fn(&Workflow) -> Made,
) -> Made {
    let faults = faults(workflow, context).into_iter();
    let mut made = Made {
        workflow: workflow.clone(),
        left_out: Vec::new(),
        origins: HashMap::new(),
        not_carried_out: faults
            .filter_map(|(name, code)| Some(fault(workflow.trigger(&name)?, code)))
            .collect(),
    };
    let (mut running, _) = super::stored::what_runs(made.clone());
    let lists = read_by(&running.workflow);
    made.left_out.clone_from(&lists.left_out);
    made.origins = origins_of(workflow, &lists);
    loop {
        let of_running = origins_of(&running.workflow, &lists);
        made.origins.extend(of_running.clone());
        running.origins = of_running;
        let more = stopping(&running, &lists, context);
        if more.is_empty() {
            return made;
        }
        made.not_carried_out.extend(more);
        (running, _) = super::stored::what_runs(made.clone());
    }
}

/// The boxes of `running`, all of which run, that can't beside the others, each
/// with what it lacks ([`named`]).
fn stopping(running: &Made, lists: &Made, context: &CheckContext) -> Stopped {
    let mut found = not_carried_out(running, lists);
    let unheard = ends_never_heard(running, context.platform, context.library).into_iter();
    found.extend(unheard.map(|(key, _)| fault(key, END_NOT_ON_LINUX)));
    if found.is_empty() {
        for keys in twice(&running.workflow) {
            let [one, other] = keys.map(|key| stays_at_rest(&key));
            let stop = keys.iter().filter(|key| one == other || stays_at_rest(key));
            found.extend(stop.map(|key| fault(*key, KEY_TWICE)));
        }
    }
    found
}

/// That something is wrong with `key` itself, by its `code`, under its name.
fn fault(key: Trigger, code: &str) -> (String, Lacks) {
    let lacks = Lacks::Fault {
        exit: key.id.clone(),
        code: code.to_string(),
    };
    (key.name().into_owned(), lacks)
}

/// The exits of `made`, all of which run, that the app can't carry out, each
/// with what it lacks: one that presses a key nobody can send
/// ([`own_end::key_not_sent`]), an end a dictation doesn't end by as it stands
/// ([`own_end::is_carried_out`]), one that says something else than the others
/// of its end ([`of_end::unlike_the_others`]), and one whose steps need an entry
/// of the lists and that stands for none ([`decide::of_exit`]).
pub fn not_carried_out(made: &Made, lists: &Made) -> Stopped {
    let unlike = of_end::unlike_the_others(made, lists);
    let mut found = Stopped::new();
    for key in made.workflow.triggers() {
        let ends = matches!(made.origins.get(&key.id), Some(Origin::Ends(_)));
        // The key first: with one that can't be sent an end isn't carried out.
        let lacks = own_end::key_not_sent(key).or_else(|| {
            let stands = decide::of_exit(made, &key).is_ok()
                && !(ends && !own_end::is_carried_out(&key))
                && !unlike.contains(&key.id);
            let exit = key.id.clone();
            (!stands).then_some(Lacks::NotCarriedOut { exit })
        });
        found.extend(lacks.map(|lacks| (key.name().into_owned(), lacks)));
    }
    found
}

/// Whether `action` takes the dictation's text where it goes once it is
/// recognized and post-processed (`end_run::plan`).
pub(super) fn delivers(action: &Action) -> bool {
    matches!(
        action,
        Action::Insert
            | Action::Clipboard
            | Action::TypeText
            | Action::SendKey
            | Action::AppendTyped
    )
}

/// Whether `action` sends the text to a language model.
pub(super) fn post_processes(action: &Action) -> bool {
    matches!(
        action,
        Action::PostProcess | Action::PostProcessWithInstruction
    )
}

/// The end a dictation reads an exit's steps by, which stands for `end`
/// out of a circle of `phase`, and whether it reads it after a spoken
/// instruction (`stored::end_steps`): out of a circle where the spoken
/// instruction is recorded, as `end` after an instruction key; out of any
/// other, a secret recording's among them, as `end` itself.
pub(super) fn read_as(
    end: &crate::end_keys::EndChoice,
    spoken: bool,
) -> (crate::end_keys::EndChoice, bool) {
    if spoken {
        (end.clone().with_instruction_key(), true)
    } else {
        (end.clone(), false)
    }
}

/// `steps` as an end carries them out: an exit out of a secret recording
/// shows the recording first, which the end needn't, since its recording
/// shows by then.
pub(super) fn as_carried_out(steps: &[Step]) -> &[Step] {
    match steps.first() {
        Some(step) if step.action == Action::RevealRecording => &steps[1..],
        _ => steps,
    }
}

/// The circles a change makes, by the names it gives them, and the numbers
/// they may not get.
pub(super) struct News<'a> {
    pub(super) made: HashMap<u32, u32>,
    pub(super) taken: &'a [u32],
}

impl News<'_> {
    /// The next free number.
    fn free(&self, workflow: &Workflow) -> u32 {
        workflow
            .free_circles()
            .find(|nr| {
                let made = self.made.values().any(|new| new == nr);
                !made && !self.taken.contains(nr)
            })
            .unwrap_or(REST)
    }
}

/// Carries out `edit` on `workflow`, unchecked.
pub(super) fn change(workflow: &mut Workflow, edit: &Edit, news: &mut News) -> Result<(), Refused> {
    match edit {
        Edit::SetEvent { exit, on, keys } => {
            let exit = exit_mut(workflow, exit)?;
            exit.on = on.clone();
            exit.set_keys(keys.iter().map(|keys| keys.trim().to_string()));
            if exit.on != On::Time {
                exit.ms = None;
            }
        }
        Edit::RenameKey { from, to } => {
            let exits = workflow.exits.iter();
            let on_it = exits.filter(|exit| exit.on != On::Command && is_on(exit, from));
            let exits: Vec<String> = on_it.map(|exit| exit.id.clone()).collect();
            if exits.is_empty() {
                return Err(Refused::new(format!("key-not-found:{from}")));
            }
            let to = to.trim().to_string();
            change_keys(workflow, &exits, |exit| {
                exit.rename_keys(|key| identical_press(key, from).then(|| to.clone()));
            })?;
        }
        Edit::ChangeKey { exits, keys } => {
            change_keys(workflow, exits, |exit| {
                exit.set_keys([keys.trim().to_string()]);
            })?;
        }
        Edit::SetKeys { exit, keys } => {
            let last = || workflow.exits.last().map(|exit| exit.id.clone());
            let exits: Vec<String> = exit.clone().or_else(last).into_iter().collect();
            let keys = keys.iter().map(|keys| keys.trim().to_string());
            let keys: Vec<String> = keys.filter(|keys| !keys.is_empty()).collect();
            if keys.is_empty() {
                return Err(Refused::new("exit-without-key"));
            }
            change_keys(workflow, &exits, |exit| exit.set_keys(keys.clone()))?;
        }
        Edit::SetSteps { exit, steps } => exit_mut(workflow, exit)?.steps = steps.clone(),
        Edit::SetPieces { exit, pieces } => exit_mut(workflow, exit)?.pieces = pieces.clone(),
        Edit::SetTarget { exit, to } => {
            let to = circle(workflow, *to, news)?;
            exit_mut(workflow, exit)?.to = to;
        }
        Edit::AddExit {
            from,
            on,
            keys,
            ms,
            to,
            steps,
            like,
        } => {
            let from = circle(workflow, *from, news)?;
            let to = circle(workflow, *to, news)?;
            if let Some(ms) = ms {
                hold_ms_in_range(*ms)?;
            }
            let mut extra = Extra::new();
            if let Some(like) = like {
                let Some(liked) = workflow.exits.iter().find(|exit| &exit.id == like) else {
                    return Err(Refused::new(format!("exit-not-found:{like}")));
                };
                // An exit added like one added like another stands for
                // that other's entry; like one with an end of its own, it
                // gets one too.
                let its_own = !noted_at_all(workflow, like, None) && own_end::of(liked).is_some();
                let of = liked.extra.get(LIKE).cloned();
                if !its_own {
                    let of = of.unwrap_or_else(|| Value::String(like.clone()));
                    extra.insert(LIKE.to_string(), of);
                }
            }
            let id = fresh_id(workflow);
            // What becomes of the pieces is part of what it does.
            let pieces = like
                .as_ref()
                .and_then(|like| workflow.exits.iter().find(|exit| &exit.id == like))
                .and_then(|exit| exit.pieces.clone());
            // It stands for the entry the exit it is like stands for; a
            // second start key for one of its own.
            let own = second_start(workflow, from, on, steps, like.as_deref());
            if let (Some(like), Some(Value::Object(noted))) =
                (like, workflow.extra.get_mut(STANDS_FOR))
            {
                let origin = if own {
                    serde_json::to_value(Origin::Starts {
                        binding_id: decide::binding_of_exit(&id),
                    })
                    .ok()
                } else {
                    noted.get(like).cloned()
                };
                if let Some(origin) = origin {
                    noted.insert(id.clone(), origin);
                }
            }
            let keys = keys.as_ref().map(|keys| keys.trim().to_string());
            let mut exit = Exit::new(id, from, on.clone(), keys, to);
            exit.ms = ms.filter(|_| *on == On::Time);
            (exit.steps, exit.pieces, exit.extra) = (steps.clone(), pieces, extra);
            workflow.exits.push(exit);
        }
        Edit::RemoveExit { exit } => {
            let before = workflow.exits.len();
            workflow.exits.retain(|other| &other.id != exit);
            if workflow.exits.len() == before {
                return Err(Refused::new(format!("exit-not-found:{exit}")));
            }
        }
        Edit::SetHoldMs { ms } => {
            hold_ms_in_range(*ms)?;
            workflow.hold_ms = *ms;
        }
        Edit::SetExitMs { exit, ms } => {
            if let Some(ms) = ms {
                hold_ms_in_range(*ms)?;
            }
            let exit = exit_mut(workflow, exit)?;
            if exit.on != On::Time {
                return Err(Refused::new(format!("ms-only-for-time:{}", exit.id)));
            }
            exit.ms = *ms;
        }
        Edit::SetStepsOfEnd { exit, steps } => exit_mut(workflow, exit)?.steps = steps.clone(),
        Edit::SetPiecesOfEnd { exit, pieces } => exit_mut(workflow, exit)?.pieces = pieces.clone(),
        Edit::SetEarlierDictations { value } => workflow.defaults.earlier_dictations = *value,
        Edit::SetDefaultPieces { pieces } => workflow.defaults.pieces = pieces.clone(),
        Edit::SetCircleName { circle: nr, name } => {
            let nr = circle(workflow, *nr, news)?;
            if nr == REST {
                return Err(Refused::new("circle-name-of-rest"));
            }
            let name = name.as_deref().unwrap_or_default().trim();
            if name.chars().count() > CIRCLE_NAME_MAX {
                return Err(Refused::new(format!(
                    "circle-name-too-long:{CIRCLE_NAME_MAX}"
                )));
            }
            if name.is_empty() {
                workflow.circle_names.remove(&nr);
            } else {
                workflow.circle_names.insert(nr, name.to_string());
            }
        }
        Edit::Several { edits } => {
            for edit in edits {
                change(workflow, edit, news)?;
            }
        }
        Edit::Replace {
            workflow: value, ..
        } => {
            let mut replaced = Workflow::from_json(value)
                .map_err(|reason| Refused::new(format!("unreadable:{reason}")))?;
            replaced.extra.remove(super::stored::FROM_LISTS);
            *workflow = replaced;
        }
    }
    Ok(())
}

/// Whether an exit out of circle `from` on a press, with `steps`, added
/// `like` another, starts a recording at rest as an entry of the lists for
/// which a press at rest stands already. An entry has one binding, and a
/// binding one combination: standing for that entry too, the new key would
/// take it from the key that is there. So it starts under a binding of its
/// own (`decide::binding_of_exit`), unless it starts secretly
/// ([`starts_openly`]).
fn second_start(
    workflow: &Workflow,
    from: u32,
    on: &On,
    steps: &[Step],
    like: Option<&str>,
) -> bool {
    if from != REST || *on != On::Press || !starts_openly(steps) {
        return false;
    }
    let noted = noted_origins(workflow).unwrap_or_default();
    let Some(origin @ Origin::Starts { .. }) = like.and_then(|like| noted.get(like)) else {
        return false;
    };
    workflow
        .exits_from(REST)
        .any(|exit| exit.on == On::Press && noted.get(&exit.id) == Some(origin))
}

/// Whether every hold time of `changed` is one the page takes, or one of
/// `before` has in the same place: the workflow before the change, and
/// the one the lists make, whose hold time the settings may hold outside
/// the page's range (undo, [`Edit::Replace`], brings such a one back).
pub(super) fn times_in_range(before: &[&Workflow], changed: &Workflow) -> Result<(), Refused> {
    if !before
        .iter()
        .any(|before| before.hold_ms == changed.hold_ms)
    {
        hold_ms_in_range(changed.hold_ms)?;
    }
    for exit in &changed.exits {
        let Some(ms) = exit.ms else { continue };
        let had = before.iter().any(|before| {
            before
                .exits
                .iter()
                .any(|other| other.id == exit.id && other.ms == Some(ms))
        });
        if !had {
            hold_ms_in_range(ms)?;
        }
    }
    Ok(())
}

/// The hold time `ms` where the page takes it.
fn hold_ms_in_range(ms: u64) -> Result<(), Refused> {
    if (HOLD_MS_MIN..=HOLD_MS_MAX).contains(&ms) {
        Ok(())
    } else {
        Err(Refused::new(format!(
            "hold-time-out-of-range:{HOLD_MS_MIN}-{HOLD_MS_MAX}"
        )))
    }
}

/// Whether `exit` waits for the key `keys`.
pub(super) fn is_on(exit: &Exit, keys: &str) -> bool {
    let mut on = exit.triggers().filter_map(|on| on.keys);
    on.any(|on| identical_press(on, keys))
}

/// Gives the boxes `exits` other keys by `change`, also where one of them lets
/// one it had through, and where any other box does once none waits for it any
/// more: there the new one. A key only taken away changes no other box, and one
/// of these lets the first through then, which stands for all of its keys
/// (`Trigger::key_of`).
pub(super) fn change_keys(
    workflow: &mut Workflow,
    exits: &[String],
    change: impl Fn(&mut Exit),
) -> Result<(), Refused> {
    let keys_of = |exit: &Exit| -> Vec<String> {
        let keys = exit.triggers().filter_map(|key| key.keys);
        keys.map(str::to_string).collect()
    };
    let (mut had, mut new, mut to) = (Vec::new(), None, None);
    for exit in exits {
        let exit = exit_mut(workflow, exit)?;
        had.extend(keys_of(exit));
        change(exit);
        let now = keys_of(exit);
        new = now.iter().find(|key| !had.contains(key)).cloned();
        to = new.clone().or(now.into_iter().next());
    }
    let waits = |key: &String| workflow.exits.iter().any(|exit| is_on(exit, key));
    let gone = had.iter().filter(|key| new.is_some() && !waits(key));
    let gone: Vec<String> = gone.cloned().collect();
    for exit in &mut workflow.exits {
        let old = if exits.contains(&exit.id) {
            &had
        } else {
            &gone
        };
        for step in &mut exit.steps {
            let is_old = |key: &String| old.iter().any(|old| identical_press(old, key));
            if step.action == Action::PassKey && step.key.as_ref().is_some_and(is_old) {
                step.key = to.clone();
            }
        }
    }
    Ok(())
}

fn exit_mut<'w>(workflow: &'w mut Workflow, id: &str) -> Result<&'w mut Exit, Refused> {
    workflow
        .exits
        .iter_mut()
        .find(|exit| exit.id == id)
        .ok_or_else(|| Refused::new(format!("exit-not-found:{id}")))
}

/// The number of `target` in `workflow`: a circle it has, or a new one.
fn circle(workflow: &Workflow, target: Target, news: &mut News) -> Result<u32, Refused> {
    match target {
        Target::Circle(nr) => {
            if workflow.circle_numbers().contains(&nr) || news.made.values().any(|new| *new == nr) {
                Ok(nr)
            } else {
                Err(Refused::new(format!("circle-not-found:{nr}")))
            }
        }
        Target::New(k) => {
            if let Some(nr) = news.made.get(&k) {
                return Ok(*nr);
            }
            let nr = news.free(workflow);
            news.made.insert(k, nr);
            Ok(nr)
        }
    }
}

/// An exit id no exit of `workflow` has.
pub(super) fn fresh_id(workflow: &Workflow) -> String {
    (1..)
        .map(|n| format!("w{n}"))
        .find(|id| workflow.exits.iter().all(|exit| &exit.id != id))
        .unwrap_or_default()
}

pub mod of_end;
pub(crate) mod own_end;

#[cfg(test)]
mod tests;

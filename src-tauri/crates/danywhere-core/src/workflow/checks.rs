//! The checks of a workflow, each with its reason: what the page that
//! changes a workflow will refuse or point out, and what the core will
//! check when it reads one. The page says a problem in the person's
//! language by its code ([`Problem::code`]) and what the problem names. A
//! problem is an error, and a box doesn't run for it ([`super::runnable`]; every
//! other one does), or a hint, and it runs all the same
//! ([`Problem::severity`]). What is wrong with a box by itself, whatever leads
//! to it, says [`faults`].
//!
//! Errors:
//! - no event twice in a circle ([`Problem::KeyTwice`]);
//! - no release of a key that isn't down there ([`Problem::ReleaseWithoutPress`]),
//!   where a modifier that is down as part of a held key counts as down;
//! - "time passed" only for a key that is down there and whose hold time
//!   runs, never at rest ([`Problem::TimeWhereNoneRuns`]);
//! - every circle is reached ([`Problem::Unreachable`]);
//! - each action only where what it needs is true ([`Problem::StepNeeds`]),
//!   by the recording's phase, which every way into a circle has to agree
//!   on ([`Problem::PhaseConflict`]), and no exit into rest, or another
//!   circle without a recording, that leaves one running
//!   ([`Problem::RecordingLeftRunning`]);
//! - a step's own value of a parameter this version doesn't know, of
//!   another action's, or that doesn't read as its kind
//!   ([`Problem::StepValue`], [`super::step_values::wrong`]); a prompt or
//!   "earlier dictations" on a step that doesn't post-process too;
//! - and the form: each exit's id once, a key for every event but a
//!   command's other than "any other key" readable as a combination, a
//!   command, event, action and piece rule this version knows.
//!
//! Hints:
//! - from a circle, with keys that can be down there, no way leads to rest
//!   ([`Problem::NoWayToRest`]), since a person may take every box away
//!   (user, 2026-12-27): "Back to Rest" in the tray's menu leads out, out of
//!   a recording Escape; and a hold time in a circle that is also reached
//!   without its key down ([`Problem::TimeNotAlways`]). What is added or
//!   changed is refused where it leaves no way to rest
//!   (`super::edit::taken_away`);
//! - a step's prompt the library doesn't hold (any more): the dictation is
//!   post-processed without it, as today ([`Problem::UnknownPrompt`]);
//! - a key this system doesn't register: the exit stays for another
//!   computer ([`Problem::NotOnThisSystem`]);
//! - a key that goes on to the app in front where nothing hands one on
//!   ([`Need::PassingKeys`]): the key stays taken, the rest runs;
//! - the text inserted before it is post-processed
//!   ([`Problem::InsertBeforePostProcess`]);
//! - a rule for the pieces the workflow's defaults leave in part to the
//!   factory ([`Problem::PiecesInPart`]);
//! - a spoken instruction started at rest in a profile that never
//!   post-processes: it records an ordinary dictation there
//!   ([`Problem::InstructionAsDictation`]).
//!
//! A spoken instruction (A8) starts after the text was recognized, or at
//! rest, where nothing records: there the recording is the instruction
//! from its first moment, and the steps that follow are those after a
//! cut (stop, recognize, post-process with the instruction, History,
//! insert or clipboard, a text, a key); post-processing without it (A9)
//! and a second instruction are refused there.
//!
//! Keys are compared as the run compares them ([`super::keys`],
//! [`super::walk`]), so what the checks let through never hangs.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::ops::Deref;

use serde::Serialize;
use specta::Type;

use super::happening::happening;
use super::keys::{readable, same_key};
use super::model::{
    Action, After, Exit, On, Trigger, Workflow, OTHER_KEY, REST, TOGGLE, TOGGLE_POST_PROCESS,
};
use super::rules::Recording;
use super::walk::Walk;
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;

/// Where a workflow runs: what the system and the keyboard library can do,
/// and the prompts the library holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckContext {
    pub platform: KeyPlatform,
    pub library: KeyboardImplementation,
    /// The ids of the prompts in the library; `None` leaves the steps'
    /// prompts unchecked.
    pub prompts: Option<BTreeSet<String>>,
    /// The profile never post-processes (`post_process_mode` "Never"): a
    /// spoken instruction started at rest records an ordinary dictation
    /// there ([`Problem::InstructionAsDictation`]).
    pub never_post_processes: bool,
    /// The press exits whose keys come to DanyWhere here
    /// (`registration::heard`), where the lists the workflow stands on are
    /// known; `None` goes by the workflow alone.
    pub heard: Option<HashSet<String>>,
}

impl CheckContext {
    /// `platform` with `library`, the prompts unchecked.
    pub fn new(platform: KeyPlatform, library: KeyboardImplementation) -> Self {
        Self {
            platform,
            library,
            prompts: None,
            never_post_processes: false,
            heard: None,
        }
    }

    /// This context in a profile that never post-processes.
    pub fn never_post_processing(self) -> Self {
        Self {
            never_post_processes: true,
            ..self
        }
    }

    /// Whether a key can go on to the app in front ([`Action::PassKey`]):
    /// only where a hold shortcut is registered tap-through
    /// (`key_combo::registration`, macOS with handy-keys).
    pub fn passes_keys(&self) -> bool {
        self.platform == KeyPlatform::Macos && self.library == KeyboardImplementation::HandyKeys
    }
}

/// What a step needs and doesn't have. The page is told the action that is
/// missing by its name in the file, where one is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Need {
    /// No recording may run (start, start secretly).
    NoRecording,
    /// A secret recording (reveal).
    SecretRecording,
    /// A recording, secret or not (discard).
    AnyRecording,
    /// A recording that shows (stop).
    ShownRecording,
    /// The recording discarded earlier in the exit (pass a key).
    #[serde(rename = "discard_recording")]
    Discarded,
    /// A system that hands a key on (pass a key).
    PassingKeys,
    /// The recording stopped earlier in the exit (recognize).
    #[serde(rename = "stop_recording")]
    Stopped,
    /// The speech recognized earlier in the exit.
    #[serde(rename = "recognize")]
    Recognized,
    /// The recording was of the text, not of an instruction (go on to the
    /// instruction, post-process without one).
    TextRecording,
    /// The recording was of a spoken instruction (post-process with it).
    InstructionRecording,
    /// The text's way not yet left for the instruction (history, insert,
    /// clipboard, post-process).
    NotOnToInstruction,
    /// The text inserted in the exit, before or after the step, or on the
    /// clipboard (type a text).
    #[serde(rename = "insert")]
    Delivered,
    /// The step once in an exit only.
    Once,
    /// Insert and clipboard exclude each other.
    InsertOrClipboard,
    /// The key it sends or hands on.
    Key,
    /// The text it types.
    Text,
    /// An exit that recognizes ends in History (recognize, then history).
    History,
    /// A stopped recording is recognized (stop, then recognize).
    Recognize,
    /// A secret recording shows or goes before it ends.
    RevealedOrDiscarded,
}

/// One problem a check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// Two exits of `circle` for the same event (one press fires both,
    /// `key_sides::same_press`).
    KeyTwice { circle: u32, exits: [String; 2] },
    /// The key the exit releases isn't down in its circle.
    ReleaseWithoutPress { exit: String },
    /// "Time passed" at rest, or for a key that is never down in its circle.
    TimeWhereNoneRuns { exit: String },
    /// No way leads from rest to `circle`.
    Unreachable { circle: u32 },
    /// Step `step` of the exit lacks what it needs.
    StepNeeds {
        exit: String,
        step: usize,
        need: Need,
    },
    /// Two ways into `circle` leave the recording in different phases.
    /// The exit leads to rest while a recording still runs.
    RecordingLeftRunning { exit: String },
    /// Another exit has this exit's id.
    ExitTwice { exit: String },
    /// A press, release, time or command without its key.
    MissingKey { exit: String },
    /// A key that doesn't read as a combination.
    UnreadableKey { exit: String },
    /// A command this version doesn't know.
    UnknownCommand { exit: String },
    /// An event this version doesn't know.
    UnknownEvent { exit: String },
    /// An action this version doesn't know.
    UnknownStep { exit: String, step: usize },
    /// A rule for the pieces this version doesn't know, in the workflow's
    /// defaults (no exit) or an exit's.
    UnknownPieceRule { exit: Option<String> },
    /// Step `step` holds a value of its own named `name` that can't run
    /// (`wrong`).
    StepValue {
        exit: String,
        step: usize,
        name: String,
        wrong: super::step_values::Wrong,
    },
    /// A prompt the library doesn't hold (any more). A hint.
    UnknownPrompt { exit: String, step: usize },
    /// A press of a key this system doesn't register with this keyboard
    /// library ([`super::registration`]). A hint.
    NotOnThisSystem { exit: String },
    /// Step `step` inserts the text, or puts it on the clipboard, before a
    /// later step post-processes it. A hint.
    InsertBeforePostProcess { exit: String, step: usize },
    /// The workflow's defaults leave a value of the pieces' rules out: the
    /// factory's holds for it. A hint.
    PiecesInPart,
    /// The exit starts a spoken instruction at rest in a profile that never
    /// post-processes: it records an ordinary dictation there. A hint.
    InstructionAsDictation { exit: String },
    /// Step `step` checks the names of the word lists
    /// ([`Action::CheckNames`]) elsewhere than right after the
    /// recognition, or twice.
    CheckNamesPlace { exit: String, step: usize },
    /// Step `step` checks the names of the word lists in an exit that
    /// post-processes, whose post-processing gets the word lists' terms
    /// itself: the check would never run there.
    CheckNamesBesidePostProcess { exit: String, step: usize },
}

/// How much a problem weighs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// A box doesn't run for it.
    Error,
    /// It runs all the same; the page points it out.
    Hint,
}

impl Problem {
    /// The problem's name, for the page's sentence.
    pub fn code(&self) -> &'static str {
        match self {
            Self::KeyTwice { .. } => KEY_TWICE,
            Self::ReleaseWithoutPress { .. } => "release-without-press",
            Self::TimeWhereNoneRuns { .. } => "time-where-none-runs",
            Self::Unreachable { .. } => "unreachable",
            Self::StepNeeds { .. } => "step-needs",
            Self::RecordingLeftRunning { .. } => "recording-left-running",
            Self::ExitTwice { .. } => "exit-twice",
            Self::MissingKey { .. } => "missing-key",
            Self::UnreadableKey { .. } => "unreadable-key",
            Self::UnknownCommand { .. } => "unknown-command",
            Self::UnknownEvent { .. } => "unknown-event",
            Self::UnknownStep { .. } => "unknown-step",
            Self::UnknownPieceRule { .. } => "unknown-piece-rule",
            Self::StepValue { wrong, .. } => match wrong {
                super::step_values::Wrong::Unknown => "unknown-step-value",
                super::step_values::Wrong::NotOfAction => "step-value-not-of-action",
                super::step_values::Wrong::Kind => "step-value-of-wrong-kind",
            },
            Self::UnknownPrompt { .. } => "unknown-prompt",
            Self::NotOnThisSystem { .. } => "not-on-this-system",
            Self::InsertBeforePostProcess { .. } => "insert-before-post-process",
            Self::PiecesInPart => "pieces-in-part",
            Self::InstructionAsDictation { .. } => "instruction-as-dictation",
            Self::CheckNamesPlace { .. } => "check-names-place",
            Self::CheckNamesBesidePostProcess { .. } => "check-names-beside-post-process",
        }
    }

    /// Whether every box runs with it.
    pub fn severity(&self) -> Severity {
        match self {
            // A key that can't go on to the app in front here (the system
            // or its shortcuts take it at once) keeps nothing else from
            // running, as a key that isn't registered here doesn't.
            Self::StepNeeds {
                need: Need::PassingKeys,
                ..
            }
            | Self::UnknownPrompt { .. }
            | Self::NotOnThisSystem { .. }
            | Self::InsertBeforePostProcess { .. }
            | Self::PiecesInPart
            | Self::InstructionAsDictation { .. } => Severity::Hint,
            _ => Severity::Error,
        }
    }

    /// Whether it is an error: a box doesn't run for it.
    pub fn is_error(&self) -> bool {
        self.severity() == Severity::Error
    }
}

impl Problem {
    /// The exit it names, if any; of two the first.
    pub(super) fn exit(&self) -> Option<&str> {
        match self {
            Self::ReleaseWithoutPress { exit }
            | Self::TimeWhereNoneRuns { exit }
            | Self::StepNeeds { exit, .. }
            | Self::RecordingLeftRunning { exit }
            | Self::ExitTwice { exit }
            | Self::MissingKey { exit }
            | Self::UnreadableKey { exit }
            | Self::UnknownCommand { exit }
            | Self::UnknownEvent { exit }
            | Self::UnknownStep { exit, .. }
            | Self::StepValue { exit, .. }
            | Self::UnknownPrompt { exit, .. }
            | Self::NotOnThisSystem { exit }
            | Self::InsertBeforePostProcess { exit, .. }
            | Self::InstructionAsDictation { exit }
            | Self::CheckNamesPlace { exit, .. }
            | Self::CheckNamesBesidePostProcess { exit, .. } => Some(exit),
            Self::UnknownPieceRule { exit } => exit.as_deref(),
            Self::KeyTwice { exits, .. } => Some(&exits[0]),
            Self::Unreachable { .. } | Self::PiecesInPart => None,
        }
    }
}

/// The code of a press the keyboard library doesn't take
/// (`registration::library_takes`): it never comes.
pub(super) const KEY_NOT_TAKEN: &str = "key-not-taken";
/// The code of [`Problem::KeyTwice`].
pub(super) const KEY_TWICE: &str = "key-twice";
/// The code of a box that post-processes in a profile that never does.
pub(super) const POST_PROCESS_NEVER: &str = "post-process-never";

/// What is wrong with the boxes of `workflow` in `context` by themselves,
/// whatever leads to them, by the names of their keys ([`Trigger::name`]): the
/// code of a problem, or one of those above. Such a key does nothing, or never
/// comes to it.
pub(super) fn faults(workflow: &Workflow, context: &CheckContext) -> HashMap<String, &'static str> {
    let mut faults = HashMap::new();
    let mut problems = form(workflow, context);
    // Whatever is recorded, its place is right after the recognition.
    let beside = |problem: &Problem| matches!(problem, Problem::CheckNamesBesidePostProcess { .. });
    let steps = workflow.exits.iter();
    let steps = steps.flat_map(|exit| simulate(exit, Phase::Text, context).1);
    problems.extend(steps.filter(beside));
    for problem in problems.iter().filter(|one| one.is_error()) {
        let of_one_key = matches!(problem, Problem::UnreadableKey { .. });
        let its = |key: &Trigger| problem.exit() == Some(&key.id);
        for key in workflow.triggers().filter(its) {
            if !of_one_key || !key.keys.is_some_and(readable) {
                let name = key.name().into_owned();
                faults.entry(name).or_insert(problem.code());
            }
        }
    }
    // Without a library no key comes at all, whichever it is.
    let takes = |keys: &str| {
        context.library == KeyboardImplementation::None
            || super::registration::library_takes(keys, context.library)
    };
    for exit in workflow.triggers() {
        let keys = exit.keys;
        let keys = keys.filter(|keys| exit.on == On::Press && *keys != OTHER_KEY);
        let fault = if !keys.is_none_or(takes) {
            KEY_NOT_TAKEN
        } else if context.never_post_processes && post_processes(&exit) {
            POST_PROCESS_NEVER
        } else if takes_an_unknown_rule(workflow, &exit) {
            Problem::UnknownPieceRule { exit: None }.code()
        } else {
            continue;
        };
        faults.entry(exit.name().into_owned()).or_insert(fault);
    }
    faults
}

/// Whether a step of `exit` sends the text to a language model.
fn post_processes(exit: &Exit) -> bool {
    let mut steps = exit.steps.iter();
    steps.any(|step| super::step_values::post_processes(&step.action))
}

/// The errors among `problems`.
pub fn errors(problems: &[Problem]) -> Vec<&Problem> {
    problems
        .iter()
        .filter(|problem| problem.is_error())
        .collect()
}

/// What of `workflow` can't be read in one way alone: what isn't there or this
/// version doesn't know ([`form`]), and two exits on one event.
pub(super) fn unclear(workflow: &Workflow, context: &CheckContext) -> Vec<Problem> {
    let mut problems = form(workflow, context);
    problems.retain(Problem::is_error);
    problems.extend(keys_twice(workflow));
    problems
}

/// Every problem of `workflow` in `context`; empty when it passes.
pub fn check(workflow: &Workflow, context: &CheckContext) -> Vec<Problem> {
    let mut problems = form(workflow, context);
    problems.extend(keys_twice(workflow));
    problems.extend(followed(workflow));
    problems.extend(phases(workflow, context));
    problems.extend(not_here(workflow, context));
    problems
}

/// The press exits of whose keys this system registers none.
fn not_here(workflow: &Workflow, context: &CheckContext) -> Vec<Problem> {
    let registers = |key: Trigger| match &context.heard {
        _ if key.is_other() => true,
        Some(heard) => key.is_heard(heard),
        None => super::registration::registers(workflow, key, context.platform, context.library),
    };
    let presses = workflow.exits.iter().filter(|exit| exit.on == On::Press);
    presses
        .filter(|exit| !exit.triggers().any(registers))
        .map(|exit| Problem::NotOnThisSystem {
            exit: exit.id.clone(),
        })
        .collect()
}

fn unknown_after(after: &After) -> bool {
    matches!(after, After::Unknown(_))
}

/// Whether `exit` ends a recording, or begins a spoken instruction, by a rule
/// for the pieces of the workflow's defaults that this version doesn't know.
fn takes_an_unknown_rule(workflow: &Workflow, exit: &Exit) -> bool {
    let takes =
        |action: &Action| matches!(action, Action::StopRecording | Action::StartInstruction);
    let pieces = workflow.pieces_of(exit);
    let rules = [pieces.text, pieces.context];
    exit.steps.iter().any(|step| takes(&step.action))
        && rules.iter().any(|rule| unknown_after(&rule.after))
}

/// The form: each exit's id once, keys where an event needs one and
/// readable, commands, events, actions and piece rules this version
/// knows, prompts the library has.
fn form(workflow: &Workflow, context: &CheckContext) -> Vec<Problem> {
    let mut problems = Vec::new();
    let pieces = &workflow.defaults.pieces;
    let unknown_rule = |pieces: &super::PiecesOverride| {
        [&pieces.text, &pieces.context]
            .into_iter()
            .flatten()
            .any(|change| change.after.as_ref().is_some_and(unknown_after))
    };
    if unknown_rule(pieces) {
        problems.push(Problem::UnknownPieceRule { exit: None });
    }
    if !pieces.is_whole() {
        problems.push(Problem::PiecesInPart);
    }
    let mut ids = HashSet::new();
    for exit in &workflow.exits {
        let id = || exit.id.clone();
        if !ids.insert(exit.id.as_str()) {
            problems.push(Problem::ExitTwice { exit: id() });
        }
        for keys in exit.triggers().map(|key| key.keys.map(str::trim)) {
            match (&exit.on, keys.filter(|keys| !keys.is_empty())) {
                (On::Unknown(_), _) => problems.push(Problem::UnknownEvent { exit: id() }),
                (_, None) => problems.push(Problem::MissingKey { exit: id() }),
                (On::Command, Some(name)) => {
                    if name != TOGGLE && name != TOGGLE_POST_PROCESS {
                        problems.push(Problem::UnknownCommand { exit: id() });
                    }
                }
                (On::Press, Some(OTHER_KEY)) => {}
                (_, Some(keys)) => {
                    if !readable(keys) {
                        problems.push(Problem::UnreadableKey { exit: id() });
                    }
                }
            }
        }
        if exit.pieces.as_ref().is_some_and(unknown_rule) {
            problems.push(Problem::UnknownPieceRule { exit: Some(id()) });
        }
        for (index, step) in exit.steps.iter().enumerate() {
            if matches!(step.action, Action::Unknown(_)) {
                problems.push(Problem::UnknownStep {
                    exit: id(),
                    step: index,
                });
            }
            let mut value_wrong = |name: &str, wrong| {
                problems.push(Problem::StepValue {
                    exit: id(),
                    step: index,
                    name: name.to_string(),
                    wrong,
                })
            };
            for (name, value) in &step.values {
                if let Some(wrong) = super::step_values::wrong(&step.action, name, value) {
                    value_wrong(name, wrong);
                }
            }
            if !super::step_values::post_processes(&step.action) {
                if step.prompt_id.is_some() {
                    value_wrong("prompt_id", super::step_values::Wrong::NotOfAction);
                }
                if step.earlier_dictations.is_some() {
                    value_wrong("earlier_dictations", super::step_values::Wrong::NotOfAction);
                }
            }
            let prompt = step.prompt_id.as_deref().map(str::trim);
            if let (Some(prompt), Some(known)) = (prompt, &context.prompts) {
                if !known.contains(prompt) {
                    problems.push(Problem::UnknownPrompt {
                        exit: id(),
                        step: index,
                    });
                }
            }
        }
    }
    problems
}

/// Whether `a` and `b` wait for the same event, by one key of each.
pub(super) fn same_event(a: &Exit, b: &Exit) -> bool {
    a.on == b.on
        && a.triggers()
            .any(|a| b.triggers().any(|b| same_key_of(a, b)))
}

/// Whether one press, release or command is both, at the same kind of event.
pub(super) fn same_key_of(a: Trigger, b: Trigger) -> bool {
    let (Some(x), Some(y)) = (a.keys, b.keys) else {
        return false;
    };
    match a.on {
        On::Press if x == OTHER_KEY || y == OTHER_KEY => x == y,
        On::Press | On::Release | On::Time => crate::key_sides::same_press(x, y),
        _ => x.trim() == y.trim(),
    }
}

/// The keys that are there twice in one circle, by the pairs.
pub(super) fn twice(workflow: &Workflow) -> Vec<[Trigger<'_>; 2]> {
    let mut found = Vec::new();
    for nr in workflow.circle_numbers() {
        let keys: Vec<Trigger> = workflow.triggers_from(nr).collect();
        for (index, a) in keys.iter().enumerate() {
            let same = |b: &&Trigger| a.on == b.on && same_key_of(*a, **b);
            found.extend(keys[index + 1..].iter().find(same).map(|b| [*a, *b]));
        }
    }
    found
}

fn keys_twice(workflow: &Workflow) -> Vec<Problem> {
    let problem = |keys: [Trigger; 2]| Problem::KeyTwice {
        circle: keys[0].from,
        exits: keys.map(|key| key.id.clone()),
    };
    twice(workflow).into_iter().map(problem).collect()
}

/// Follows every way from rest with the keys it presses and releases
/// ([`Walk`]): which releases and times can come, and which circles are
/// reached.
fn followed(workflow: &Workflow) -> Vec<Problem> {
    followed_by(workflow, &Walk::of(workflow))
}

/// [`followed`], read from `walk`, the walk through `workflow`.
pub(super) fn followed_by(workflow: &Workflow, walk: &Walk) -> Vec<Problem> {
    let reached: HashSet<u32> = walk.states.iter().map(|state| state.circle).collect();
    let mut problems = Vec::new();
    for nr in workflow.circle_numbers() {
        if !reached.contains(&nr) {
            problems.push(Problem::Unreachable { circle: nr });
        }
    }
    // The walk knows no key any other key's exit took: where it finds none, the
    // evaluator says whether there is one.
    let can = OnceCell::new();
    let happens = |exit: &Exit| {
        let can = can.get_or_init(|| happening(workflow).unwrap_or_default());
        exit.triggers().any(|key| can.contains(&*key.name()))
    };
    for exit in &workflow.exits {
        if !reached.contains(&exit.from) {
            continue;
        }
        if exit.on == On::Release && !walk.released.contains(&exit.id) && !happens(exit) {
            problems.push(Problem::ReleaseWithoutPress {
                exit: exit.id.clone(),
            });
        }
        if walk.time_without_key.contains(&exit.id) {
            let id = exit.id.clone();
            let mut keys = exit.triggers();
            let passes = keys.any(|key| passes_somewhere(key, walk));
            let passes = passes || exit.from != REST && happens(exit);
            if !passes {
                problems.push(Problem::TimeWhereNoneRuns { exit: id });
            }
        }
    }
    problems
}

/// Whether the hold time `exit` waits for runs in its circle on some way
/// there.
fn passes_somewhere(exit: Trigger, walk: &Walk) -> bool {
    let keys = exit.keys.unwrap_or_default();
    exit.from != REST
        && walk.states.iter().any(|state| {
            state.circle == exit.from && state.timing().iter().any(|down| same_key(down, keys))
        })
}

/// Where a recording is between two events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    /// None runs.
    Idle,
    /// Only the microphone runs.
    Secret,
    /// The text is recorded.
    Text,
    /// The spoken instruction is recorded.
    Instruction,
}

impl From<Recording> for Phase {
    fn from(recording: Recording) -> Self {
        match recording {
            Recording::None => Self::Idle,
            Recording::Secret => Self::Secret,
            Recording::Text => Self::Text,
            Recording::Instruction => Self::Instruction,
        }
    }
}

impl From<Phase> for Recording {
    fn from(phase: Phase) -> Self {
        match phase {
            Phase::Idle => Self::None,
            Phase::Secret => Self::Secret,
            Phase::Text => Self::Text,
            Phase::Instruction => Self::Instruction,
        }
    }
}

/// What the steps of one exit did so far.
#[derive(Default)]
struct Done {
    discarded: bool,
    /// The phase the recording was stopped in.
    stopped: Option<Phase>,
    recognized: bool,
    on_to_instruction: bool,
    post_processed: bool,
    history: bool,
    inserted: bool,
    clipboard: bool,
    /// A8 at rest started the spoken instruction.
    instruction_from_rest: bool,
}

/// The phase after `exit`'s steps from `phase`, with what they lack.
fn simulate(exit: &Exit, phase: Phase, context: &CheckContext) -> (Phase, Vec<Problem>) {
    let mut now = phase;
    let mut done = Done::default();
    let mut problems = Vec::new();
    // A key or a text may stand before the insertion (Tab, then the
    // text), so they ask whether the exit inserts at all.
    let inserts = exit.steps.iter().any(|step| step.action == Action::Insert);
    let clipboard = exit
        .steps
        .iter()
        .any(|step| step.action == Action::Clipboard);
    for (index, step) in exit.steps.iter().enumerate() {
        let mut lacks = |need: Need| {
            problems.push(Problem::StepNeeds {
                exit: exit.id.clone(),
                step: index,
                need,
            })
        };
        let recording = done.stopped.is_none() && !done.discarded;
        let text_way_open = done.recognized && !done.on_to_instruction;
        match &step.action {
            Action::StartRecording | Action::StartSecret => {
                if now != Phase::Idle {
                    lacks(Need::NoRecording);
                }
                now = if step.action == Action::StartRecording {
                    Phase::Text
                } else {
                    Phase::Secret
                };
            }
            Action::RevealRecording => {
                if now != Phase::Secret {
                    lacks(Need::SecretRecording);
                }
                now = Phase::Text;
            }
            Action::DiscardRecording => {
                if now == Phase::Idle || !recording {
                    lacks(Need::AnyRecording);
                }
                done.discarded = true;
                now = Phase::Idle;
            }
            Action::PassKey => {
                if !done.discarded {
                    lacks(Need::Discarded);
                }
                if !context.passes_keys() {
                    lacks(Need::PassingKeys);
                }
                if step.key.as_deref().is_none_or(|key| key.trim().is_empty()) {
                    lacks(Need::Key);
                }
            }
            Action::StopRecording => {
                if !matches!(now, Phase::Text | Phase::Instruction) || !recording {
                    lacks(Need::ShownRecording);
                }
                done.stopped = Some(now);
            }
            Action::Recognize => {
                if done.stopped.is_none() {
                    lacks(Need::Stopped);
                } else if done.recognized {
                    lacks(Need::Once);
                }
                done.recognized = true;
            }
            // A8 at rest: the recording is the instruction from its first
            // moment, nothing dictated before it.
            Action::StartInstruction
                if now == Phase::Idle
                    && done.stopped.is_none()
                    && !done.discarded
                    && !done.recognized =>
            {
                now = Phase::Instruction;
                done.instruction_from_rest = true;
            }
            Action::StartInstruction => {
                if !done.recognized {
                    lacks(Need::Recognized);
                } else if done.stopped != Some(Phase::Text) {
                    lacks(Need::TextRecording);
                } else if done.on_to_instruction || done.history || done.inserted || done.clipboard
                {
                    lacks(Need::NotOnToInstruction);
                }
                done.on_to_instruction = true;
            }
            Action::PostProcess | Action::PostProcessWithInstruction => {
                let wanted = if step.action == Action::PostProcess {
                    (Phase::Text, Need::TextRecording)
                } else {
                    (Phase::Instruction, Need::InstructionRecording)
                };
                if !text_way_open {
                    lacks(if done.recognized {
                        Need::NotOnToInstruction
                    } else {
                        Need::Recognized
                    });
                } else if done.stopped != Some(wanted.0) {
                    lacks(wanted.1);
                } else if done.post_processed {
                    lacks(Need::Once);
                }
                if done.inserted || done.clipboard {
                    problems.push(Problem::InsertBeforePostProcess {
                        exit: exit.id.clone(),
                        step: index,
                    });
                }
                done.post_processed = true;
            }
            Action::History => {
                if !text_way_open {
                    lacks(if done.recognized {
                        Need::NotOnToInstruction
                    } else {
                        Need::Recognized
                    });
                } else if done.history {
                    lacks(Need::Once);
                }
                done.history = true;
            }
            Action::Insert | Action::Clipboard => {
                if !text_way_open {
                    lacks(if done.recognized {
                        Need::NotOnToInstruction
                    } else {
                        Need::Recognized
                    });
                } else if done.inserted || done.clipboard {
                    lacks(Need::InsertOrClipboard);
                }
                if step.action == Action::Insert {
                    done.inserted = true;
                } else {
                    done.clipboard = true;
                }
            }
            Action::TypeText => {
                if !inserts && !clipboard {
                    lacks(Need::Delivered);
                }
                if step.text.as_deref().is_none_or(str::is_empty) {
                    lacks(Need::Text);
                }
            }
            Action::SendKey => {
                if step.key.as_deref().is_none_or(|key| key.trim().is_empty()) {
                    lacks(Need::Key);
                }
            }
            Action::CheckNames => {
                let after_recognition =
                    index > 0 && exit.steps[index - 1].action == Action::Recognize;
                let cuts = exit
                    .steps
                    .iter()
                    .any(|step| step.action == Action::StartInstruction);
                if !after_recognition || cuts {
                    problems.push(Problem::CheckNamesPlace {
                        exit: exit.id.clone(),
                        step: index,
                    });
                } else if post_processes(exit) {
                    problems.push(Problem::CheckNamesBesidePostProcess {
                        exit: exit.id.clone(),
                        step: index,
                    });
                }
            }
            Action::AppendTyped => {
                let mut before = exit.steps[..index].iter();
                // Also one begun here, after another was discarded.
                let records =
                    done.stopped.is_none() && matches!(now, Phase::Text | Phase::Instruction);
                if !records && !done.recognized {
                    lacks(Need::ShownRecording);
                } else if before.any(|step| step.action == Action::AppendTyped) {
                    lacks(Need::Once);
                }
            }
            Action::Unknown(_) => {}
        }
    }
    if done.instruction_from_rest && context.never_post_processes {
        problems.push(Problem::InstructionAsDictation {
            exit: exit.id.clone(),
        });
    }
    if let Some(stopped) = done.stopped {
        let last = exit.steps.len().saturating_sub(1);
        let mut lacks = |need: Need| {
            problems.push(Problem::StepNeeds {
                exit: exit.id.clone(),
                step: last,
                need,
            })
        };
        if !done.recognized {
            lacks(Need::Recognize);
        } else if !done.on_to_instruction && !done.history {
            lacks(Need::History);
        }
        now = if done.on_to_instruction && stopped == Phase::Text {
            Phase::Instruction
        } else {
            Phase::Idle
        };
    }
    (now, problems)
}

/// The first step of `exit`, begun in `phase`, that lacks something, with what
/// it needs. That a key can't go on to the app in front on this system
/// ([`Need::PassingKeys`]) is none: the box runs without it.
pub(super) fn first_lacking(exit: &Exit, phase: Phase) -> Option<(usize, Need)> {
    let context = CheckContext::new(KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let (_, problems) = simulate(exit, phase, &context);
    problems.into_iter().find_map(|problem| match problem {
        Problem::StepNeeds { step, need, .. } => Some((step, need)),
        // Where the recognition isn't right before it.
        Problem::CheckNamesPlace { step, .. } => Some((step, Need::Recognized)),
        _ => None,
    })
}

/// The recording's phase once `exit` was taken in `phase`. Where one of its
/// steps lacks something then, it doesn't run ([`super::runnable`]); it is
/// drawn as where none does.
pub(super) fn phase_after(exit: &Exit, phase: Phase) -> Phase {
    if exit.to == REST {
        return Phase::Idle;
    }
    let all = [
        phase,
        Phase::Idle,
        Phase::Secret,
        Phase::Text,
        Phase::Instruction,
    ];
    let mut runs = all
        .into_iter()
        .filter(|phase| first_lacking(exit, *phase).is_none());
    phase_by_steps(exit, runs.next().unwrap_or(phase))
}

/// The recording's phase the steps of `exit` leave, also into rest, where none
/// may run.
pub(super) fn phase_by_steps(exit: &Exit, phase: Phase) -> Phase {
    let context = CheckContext::new(KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    simulate(exit, phase, &context).0
}

/// [`phase_after`] for `exits`, taken one after the other.
pub(crate) fn phase_after_all(exits: &[impl Deref<Target = Exit>], phase: Phase) -> Phase {
    exits
        .iter()
        .fold(phase, |phase, exit| phase_after(exit, phase))
}

/// What a recording can be in, in each circle reached from rest: the phases
/// of all ways there, in the order they are found. Which one it is, says only
/// the way taken ([`super::evaluator::Place`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Phases(HashMap<u32, Vec<Phase>>);

impl Phases {
    /// Those of `circle`; none where nothing leads there.
    pub fn of(&self, circle: u32) -> &[Phase] {
        self.0.get(&circle).map(Vec::as_slice).unwrap_or_default()
    }

    /// Whether some way leads to `circle` without a recording.
    pub fn idle(&self, circle: u32) -> bool {
        self.of(circle).contains(&Phase::Idle)
    }

    /// Whether some way leads to `circle` with one, or none leads there.
    pub fn records(&self, circle: u32) -> bool {
        let phases = self.of(circle);
        phases.is_empty() || phases.iter().any(|phase| *phase != Phase::Idle)
    }

    /// Whether some way leads to `circle` with one that shows, whose keys are
    /// registered besides those of rest, or none leads there.
    pub fn shows(&self, circle: u32) -> bool {
        let phases = self.of(circle);
        let shows = |phase: &Phase| matches!(phase, Phase::Text | Phase::Instruction);
        phases.is_empty() || phases.iter().any(shows)
    }

    /// Whether an end out of `circle` ends the spoken instruction: once for
    /// each answer the ways there with a recording give.
    pub fn spoken(&self, circle: u32) -> Vec<bool> {
        let phases = self.of(circle).iter();
        let phases = phases.filter(|phase| **phase != Phase::Idle);
        let mut spoken: Vec<bool> = phases.map(|phase| *phase == Phase::Instruction).collect();
        spoken.sort_unstable();
        spoken.dedup();
        if spoken.is_empty() {
            spoken.push(false);
        }
        spoken
    }

    /// [`Self::spoken`] of the circle `exit` leaves, only for the recordings it
    /// can end there: none of its steps lacks anything then. Where it can end
    /// none, for all of them.
    pub fn ended_by(&self, exit: &Exit) -> Vec<bool> {
        let mut spoken = self.spoken(exit.from);
        let ends = |spoken: &bool| {
            let mut phases = self.of(exit.from).iter();
            phases.any(|phase| {
                *phase != Phase::Idle
                    && (*phase == Phase::Instruction) == *spoken
                    && first_lacking(exit, *phase).is_none()
            })
        };
        if spoken.iter().any(ends) {
            spoken.retain(ends);
        }
        spoken
    }

    /// The one of `circle`, where the four lists of keys made the workflow: no
    /// two ways differ there.
    pub fn get(&self, circle: &u32) -> Option<&Phase> {
        self.of(*circle).first()
    }

    /// The circles some way leads to in `phase`.
    pub fn circles(&self, phase: Phase) -> impl Iterator<Item = u32> + '_ {
        let there = self
            .0
            .iter()
            .filter(move |(_, phases)| phases.contains(&phase));
        there.map(|(circle, _)| *circle)
    }
}

#[cfg(test)]
impl std::ops::Index<&u32> for Phases {
    type Output = Phase;

    fn index(&self, circle: &u32) -> &Phase {
        self.get(circle).expect("some way leads there")
    }
}

/// The [`Phases`] of the circles of `workflow`.
pub(crate) fn phases_of(workflow: &Workflow) -> Phases {
    let mut found = HashMap::from([(REST, vec![Phase::Idle])]);
    let mut queue = VecDeque::from([(REST, Phase::Idle)]);
    while let Some((circle, phase)) = queue.pop_front() {
        for exit in workflow.exits_from(circle) {
            let after = phase_after(exit, phase);
            let known: &mut Vec<Phase> = found.entry(exit.to).or_default();
            if !known.contains(&after) {
                known.push(after);
                queue.push_back((exit.to, after));
            }
        }
    }
    Phases(found)
}

/// What the steps of each exit lack on every way it is come to, the least of
/// it: where one way lacks nothing, it runs there, and what the others lack
/// says the picture where it doesn't run ([`super::runnable`]).
fn phases(workflow: &Workflow, context: &CheckContext) -> Vec<Problem> {
    let phases = phases_of(workflow);
    let lacking = |exit: &Exit, phase: Phase| {
        let (after, mut problems) = simulate(exit, phase, context);
        let exit_id = || exit.id.clone();
        if exit.to == REST && after != Phase::Idle {
            problems.push(match phase {
                Phase::Secret => Problem::StepNeeds {
                    exit: exit_id(),
                    step: exit.steps.len().saturating_sub(1),
                    need: Need::RevealedOrDiscarded,
                },
                _ => Problem::RecordingLeftRunning { exit: exit_id() },
            });
        }
        problems
    };
    let of_each = workflow.exits.iter().filter_map(|exit| {
        let ways = phases.of(exit.from).iter();
        ways.map(|phase| lacking(exit, *phase)).min_by_key(Vec::len)
    });
    of_each.flatten().collect()
}

#[cfg(test)]
mod box_actions_tests;

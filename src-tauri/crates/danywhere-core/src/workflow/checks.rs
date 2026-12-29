//! The checks of a workflow, each with its reason: what the page that
//! changes a workflow will refuse or point out, and what the core will
//! check when it reads one. The page says a problem in the person's
//! language by its code ([`Problem::code`]) and what the problem names. A
//! problem is an error, and the workflow doesn't run, or a hint, and it
//! runs all the same ([`Problem::severity`]).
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

use super::happening::happening;
use super::keys::{readable, same_key};
use super::model::{
    Action, After, Exit, On, Step, Workflow, OTHER_KEY, REST, TOGGLE, TOGGLE_POST_PROCESS,
};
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

/// What a step needs and doesn't have.
#[derive(Debug, Clone, PartialEq, Eq)]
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
    Discarded,
    /// A system that hands a key on (pass a key).
    PassingKeys,
    /// The recording stopped earlier in the exit (recognize).
    Stopped,
    /// The speech recognized earlier in the exit.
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
    Delivered,
    /// The text inserted in the exit, before or after the key, and never
    /// on the clipboard (send a key): a key goes only where a text goes in.
    Inserted,
    /// An exit of a key DanyWhere can press (press the key that ended the
    /// recording): not one of modifiers alone or of a mouse button.
    PressableKey,
    /// The step once in an exit only.
    Once,
    /// Insert and clipboard exclude each other.
    InsertOrClipboard,
    /// The parameter of this name.
    Parameter(&'static str),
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
    /// "Time passed" for a key that may be up already in its circle, as
    /// where the box of its release was taken away: it passes wherever the
    /// key is down. A hint.
    TimeNotAlways { exit: String },
    /// With keys that can be down in `circle`, no way leads back to rest. A
    /// hint.
    NoWayToRest { circle: u32 },
    /// No way leads from rest to `circle`.
    Unreachable { circle: u32 },
    /// Step `step` of the exit lacks what it needs.
    StepNeeds {
        exit: String,
        step: usize,
        need: Need,
    },
    /// Two ways into `circle` leave the recording in different phases.
    PhaseConflict { circle: u32 },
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
    /// The workflow doesn't run.
    Error,
    /// It runs all the same; the page points it out.
    Hint,
}

impl Problem {
    /// The problem's name, for the page's sentence.
    pub fn code(&self) -> &'static str {
        match self {
            Self::KeyTwice { .. } => "key-twice",
            Self::ReleaseWithoutPress { .. } => "release-without-press",
            Self::TimeWhereNoneRuns { .. } | Self::TimeNotAlways { .. } => "time-where-none-runs",
            Self::NoWayToRest { .. } => "no-way-to-rest",
            Self::Unreachable { .. } => "unreachable",
            Self::StepNeeds { .. } => "step-needs",
            Self::PhaseConflict { .. } => "phase-conflict",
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

    /// Whether the workflow runs with it.
    pub fn severity(&self) -> Severity {
        match self {
            // A key that can't go on to the app in front here (the system
            // or its shortcuts take it at once) keeps nothing else from
            // running, as a key that isn't registered here doesn't.
            Self::StepNeeds {
                need: Need::PassingKeys,
                ..
            }
            | Self::NoWayToRest { .. }
            | Self::TimeNotAlways { .. }
            | Self::UnknownPrompt { .. }
            | Self::NotOnThisSystem { .. }
            | Self::InsertBeforePostProcess { .. }
            | Self::PiecesInPart
            | Self::InstructionAsDictation { .. } => Severity::Hint,
            _ => Severity::Error,
        }
    }

    /// Whether it is an error: the workflow doesn't run.
    pub fn is_error(&self) -> bool {
        self.severity() == Severity::Error
    }
}

/// The errors among `problems`.
pub fn errors(problems: &[Problem]) -> Vec<&Problem> {
    problems
        .iter()
        .filter(|problem| problem.is_error())
        .collect()
}

/// Every problem of `workflow` in `context`; empty when it passes.
pub fn check(workflow: &Workflow, context: &CheckContext) -> Vec<Problem> {
    let mut problems = form(workflow, context);
    if problems.iter().any(Problem::is_error) {
        return problems;
    }
    problems.extend(keys_twice(workflow));
    problems.extend(followed(workflow));
    problems.extend(phases(workflow, context));
    problems.extend(not_here(workflow, context));
    problems
}

/// The press exits whose keys this system doesn't register.
fn not_here(workflow: &Workflow, context: &CheckContext) -> Vec<Problem> {
    workflow
        .exits
        .iter()
        // One of any other key that hands it on to the app in front isn't
        // registered: it says what a secret recording does with a typed key.
        .filter(|exit| {
            exit.on == On::Press
                && (exit.keys.as_deref() != Some(OTHER_KEY)
                    || !exit.steps.iter().any(|step| step.action == Action::PassKey))
        })
        .filter(|exit| match &context.heard {
            Some(heard) => !heard.contains(&exit.id),
            None => {
                !super::registration::registers(workflow, exit, context.platform, context.library)
            }
        })
        .map(|exit| Problem::NotOnThisSystem {
            exit: exit.id.clone(),
        })
        .collect()
}

fn unknown_after(after: &After) -> bool {
    matches!(after, After::Unknown(_))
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
        let keys = exit
            .keys
            .as_deref()
            .map(str::trim)
            .filter(|keys| !keys.is_empty());
        match (&exit.on, keys) {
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

/// Whether `a` and `b` wait for the same event.
fn same_event(a: &Exit, b: &Exit) -> bool {
    if a.on != b.on {
        return false;
    }
    let (Some(x), Some(y)) = (a.keys.as_deref(), b.keys.as_deref()) else {
        return false;
    };
    match a.on {
        On::Press if x == OTHER_KEY || y == OTHER_KEY => x == y,
        On::Press | On::Release | On::Time => crate::key_sides::same_press(x, y),
        _ => x.trim() == y.trim(),
    }
}

fn keys_twice(workflow: &Workflow) -> Vec<Problem> {
    let mut problems = Vec::new();
    for nr in workflow.circle_numbers() {
        let exits: Vec<&Exit> = workflow.exits_from(nr).collect();
        for (index, a) in exits.iter().enumerate() {
            if let Some(b) = exits[index + 1..].iter().find(|b| same_event(a, b)) {
                problems.push(Problem::KeyTwice {
                    circle: nr,
                    exits: [a.id.clone(), b.id.clone()],
                });
            }
        }
    }
    problems
}

/// Follows every way from rest with the keys it presses and releases
/// ([`Walk`]): which releases and times can come, which circles are
/// reached, and from which of them, with the keys down there, rest is
/// reached.
fn followed(workflow: &Workflow) -> Vec<Problem> {
    followed_by(workflow, &Walk::of(workflow))
}

/// [`followed`], read from `walk`, the walk through `workflow`.
pub(super) fn followed_by(workflow: &Workflow, walk: &Walk) -> Vec<Problem> {
    let reached: HashSet<u32> = walk.states.iter().map(|state| state.circle).collect();
    let stuck: BTreeSet<u32> = (0..walk.states.len())
        .filter(|at| !walk.reaching.contains(at))
        .map(|at| walk.states[at].circle)
        .collect();
    let mut problems = Vec::new();
    for nr in workflow.circle_numbers() {
        if !reached.contains(&nr) {
            problems.push(Problem::Unreachable { circle: nr });
        } else if stuck.contains(&nr) {
            problems.push(Problem::NoWayToRest { circle: nr });
        }
    }
    // The walk knows no key any other key's exit took: where it finds none, the
    // evaluator says whether there is one.
    let can = OnceCell::new();
    let happens = |exit: &Exit| {
        let can = can.get_or_init(|| happening(workflow).unwrap_or_default());
        can.contains(&exit.id)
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
            let passes = passes_somewhere(exit, walk) || exit.from != REST && happens(exit);
            problems.push(if passes {
                Problem::TimeNotAlways { exit: id }
            } else {
                Problem::TimeWhereNoneRuns { exit: id }
            });
        }
    }
    problems
}

/// Whether the hold time `exit` waits for runs in its circle on some way
/// there.
fn passes_somewhere(exit: &Exit, walk: &Walk) -> bool {
    let keys = exit.keys.as_deref().unwrap_or_default();
    exit.from != REST
        && walk.states.iter().any(|state| {
            state.circle == exit.from && state.timing().iter().any(|down| same_key(down, keys))
        })
}

/// Where a recording is between two events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

/// Whether the key of `exit` can go on to the app in front once the text is
/// in: which one "any other key" was shows only then. A command from outside
/// has none and presses none; it may share its end with a key's box, whose
/// steps it then takes as they are.
fn has_a_key_to_press(exit: &Exit) -> bool {
    let keys = exit.keys.as_deref().unwrap_or_default().trim();
    exit.on == On::Command
        || keys == OTHER_KEY
        || keys
            .parse()
            .is_ok_and(|keys| crate::key_combo::key_codes::can_be_pressed(&keys))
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
                    lacks(Need::Parameter("key"));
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
                    lacks(Need::Parameter("text"));
                }
            }
            Action::SendKey => {
                if !inserts || clipboard {
                    lacks(Need::Inserted);
                } else if step.presses_the_pressed_key() {
                    if !done.inserted {
                        lacks(Need::Inserted);
                    } else if exit.steps[..index]
                        .iter()
                        .any(Step::presses_the_pressed_key)
                    {
                        lacks(Need::Once);
                    } else if !has_a_key_to_press(exit) {
                        lacks(Need::PressableKey);
                    }
                }
                if step.key.as_deref().is_none_or(|key| key.trim().is_empty()) {
                    lacks(Need::Parameter("key"));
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
                } else if exit.steps.iter().any(|step| {
                    matches!(
                        step.action,
                        Action::PostProcess | Action::PostProcessWithInstruction
                    )
                }) {
                    problems.push(Problem::CheckNamesBesidePostProcess {
                        exit: exit.id.clone(),
                        step: index,
                    });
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

/// The recording's phase in each circle reached from rest, as the first
/// way into it leaves it.
pub(crate) fn phases_of(workflow: &Workflow) -> HashMap<u32, Phase> {
    let context = CheckContext::new(KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let mut phase_of: HashMap<u32, Phase> = HashMap::from([(REST, Phase::Idle)]);
    let mut queue = VecDeque::from([REST]);
    while let Some(nr) = queue.pop_front() {
        let phase = phase_of[&nr];
        for exit in workflow.exits_from(nr) {
            let (after, _) = simulate(exit, phase, &context);
            if let std::collections::hash_map::Entry::Vacant(entry) = phase_of.entry(exit.to) {
                entry.insert(after);
                queue.push_back(exit.to);
            }
        }
    }
    phase_of
}

/// The recording's phase in each circle, followed from rest; every step
/// checked against it.
fn phases(workflow: &Workflow, context: &CheckContext) -> Vec<Problem> {
    let mut phase_of: HashMap<u32, Phase> = HashMap::from([(REST, Phase::Idle)]);
    let mut conflicts: BTreeSet<u32> = BTreeSet::new();
    let mut problems = Vec::new();
    // The boxes that take a recording along into another circle than rest
    // which another way reaches without one.
    let mut left_in: Vec<(u32, Problem)> = Vec::new();
    let mut queue = VecDeque::from([REST]);
    let mut done: HashSet<u32> = HashSet::new();
    while let Some(nr) = queue.pop_front() {
        if !done.insert(nr) {
            continue;
        }
        let phase = phase_of[&nr];
        for exit in workflow.exits_from(nr) {
            let (after, lacks) = simulate(exit, phase, context);
            problems.extend(lacks);
            // Into rest, or another circle reached without a recording.
            if phase_of.get(&exit.to) == Some(&Phase::Idle) && after != Phase::Idle {
                let lost = if phase == Phase::Secret {
                    Problem::StepNeeds {
                        exit: exit.id.clone(),
                        step: exit.steps.len().saturating_sub(1),
                        need: Need::RevealedOrDiscarded,
                    }
                } else {
                    Problem::RecordingLeftRunning {
                        exit: exit.id.clone(),
                    }
                };
                if exit.to == REST {
                    problems.push(lost);
                } else {
                    left_in.push((exit.to, lost));
                }
                continue;
            }
            match phase_of.get(&exit.to) {
                Some(known) if *known != after => {
                    conflicts.insert(exit.to);
                }
                Some(_) => {}
                None => {
                    phase_of.insert(exit.to, after);
                    queue.push_back(exit.to);
                }
            }
        }
    }
    // Where the boxes from there on need no recording, that recording is
    // left running; where one does, the circle is a recording's, and the
    // way into it without one is what is wrong.
    let of_a_recording = |circle: u32| {
        let (mut seen, mut open) = (HashSet::from([circle]), vec![circle]);
        while let Some(nr) = open.pop() {
            for exit in workflow.exits_from(nr) {
                let (after, lacks) = simulate(exit, Phase::Idle, context);
                if !lacks.is_empty() {
                    return true;
                }
                if after == Phase::Idle && exit.to != REST && seen.insert(exit.to) {
                    open.push(exit.to);
                }
            }
        }
        false
    };
    for (circle, lost) in left_in {
        if of_a_recording(circle) {
            conflicts.insert(circle);
        } else {
            problems.push(lost);
        }
    }
    // A circle in two phases says so, and its exits' steps aren't judged
    // by a phase it may not have.
    let mut judged_wrongly: HashSet<u32> = conflicts.clone().into_iter().collect();
    let mut changed = true;
    while changed {
        changed = false;
        for exit in &workflow.exits {
            if judged_wrongly.contains(&exit.from) && judged_wrongly.insert(exit.to) {
                changed = true;
            }
        }
    }
    let exit_from: HashMap<&str, u32> = workflow
        .exits
        .iter()
        .map(|exit| (exit.id.as_str(), exit.from))
        .collect();
    problems.retain(|problem| match problem {
        Problem::StepNeeds { exit, .. } | Problem::RecordingLeftRunning { exit } => exit_from
            .get(exit.as_str())
            .is_none_or(|from| !judged_wrongly.contains(from)),
        _ => true,
    });
    problems.extend(
        conflicts
            .into_iter()
            .map(|circle| Problem::PhaseConflict { circle }),
    );
    problems
}

#[cfg(test)]
mod box_actions_tests;

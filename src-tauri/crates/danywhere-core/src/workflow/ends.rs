//! How a workflow ends a recording, read from its exits, for whoever has to
//! say it before the recording ends: the overlay's sign of the end that is
//! expected (`end_keys::expected_end`, `dictation_start::plan_tapped`), and
//! what the prompt editor says goes along with a prompt, over every end the
//! workflow has ([`ends_taken`], `prompt_along`).
//! What it reads is what the exit's steps do; the run that takes the exit
//! is [`super::run::step`].

use std::collections::{HashSet, VecDeque};

use super::checks::{phase_after, phase_after_all, phase_by_steps, Phase};
use super::from_lists::{Made, Origin};
use super::model::{Action, Exit, On, Workflow, OTHER_KEY, REST};
use super::run::{step, Event, Position};
use super::step_values::Along;
use crate::end_keys::EndChoice;

/// What an exit that ends a recording does with its text, in the terms the
/// overlay shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EndOf {
    /// A language model gets the text.
    pub post_processes: bool,
    /// The prompt it names, where it names one.
    pub prompt_id: Option<String>,
    /// The post-processing gets earlier dictations as context.
    pub earlier_dictations: bool,
    /// The collected context goes along with the post-processing.
    pub context_along: bool,
    /// The text typed after the dictation's.
    pub text: Option<String>,
    /// The keys pressed after it, in their order.
    pub keys: Vec<String>,
}

/// Whether `exit` ends a dictation: it stops the recording and none runs on
/// after it, as one does that goes on to the spoken instruction.
pub fn ends_a_recording(exit: &Exit) -> bool {
    let mut steps = exit.steps.iter();
    steps.any(|step| step.action == Action::StopRecording)
        && phase_by_steps(exit, Phase::Text) == Phase::Idle
}

/// Whether a new end of `workflow` appends what was typed meanwhile, as its
/// other ends do: where none does, the first would have the others throw it
/// away (`Kept::holds_typed`).
pub fn new_end_appends_typed(workflow: &Workflow) -> bool {
    let mut exits = workflow.exits.iter();
    exits.clone().any(Exit::appends_typed) || !exits.any(ends_a_recording)
}

/// What `exit` of `workflow` does with the text, where it ends a recording
/// (it stops it without discarding it); else `None`.
pub fn end_of(workflow: &Workflow, exit: &Exit) -> Option<EndOf> {
    let has = |action: Action| exit.steps.iter().any(|step| step.action == action);
    if !has(Action::StopRecording) || has(Action::DiscardRecording) {
        return None;
    }
    let post = exit
        .steps
        .iter()
        .any(|step| super::step_values::post_processes(&step.action));
    // What goes along, by the one rule the dictation's end reads too.
    let along = Along::of(&exit.steps, exit.pieces.as_ref(), &workflow.defaults);
    let mut end = EndOf {
        post_processes: post,
        prompt_id: along.prompt_id.filter(|_| post),
        earlier_dictations: post && along.earlier_dictations,
        context_along: post && along.collected_context,
        ..EndOf::default()
    };
    for step in &exit.steps {
        match step.action {
            Action::TypeText => end.text = step.text.clone(),
            Action::SendKey => end.keys.extend(step.key.clone()),
            _ => {}
        }
    }
    Some(end)
}

/// How a recording that a tap of `combo` began at rest ends at the next tap
/// of the same key: the end a start shortcut's recording is expected to
/// take. `None` where a tap of `combo` begins no recording that runs on, or
/// its next tap doesn't end it.
pub fn when_tapped(workflow: &Workflow, combo: &str) -> Option<EndOf> {
    let (mut position, mut phase) = (Position::rest(), Phase::Idle);
    let events = [
        Event::Press(combo),
        Event::Release(combo),
        Event::Press(combo),
        Event::Release(combo),
    ];
    for (nr, event) in events.into_iter().enumerate() {
        let ran = step(workflow, &position, event, nr as u64 * 10);
        if let Some(end) = ran.taken.iter().find_map(|exit| end_of(workflow, exit)) {
            return (nr >= 2).then_some(end);
        }
        // A press that takes no exit begins nothing; a release that takes
        // none leaves the recording running (a start shortcut alone), which
        // the check below the position tells.
        if nr == 0 && ran.taken.is_empty() {
            return None;
        }
        position = ran.position;
        phase = phase_after_all(&ran.taken, phase);
        if nr == 1 && phase == Phase::Idle {
            return None;
        }
    }
    None
}

/// How a recording that goes on to a spoken instruction came to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Said {
    /// After a dictation: an instruction shortcut cut the recording.
    AfterDictation,
    /// Out of a circle without a recording: the recording is the
    /// instruction from its first moment.
    Alone,
}

/// One way a recording of the workflow ends.
#[derive(Debug, Clone, Copy)]
pub struct TakenEnd<'a> {
    pub exit: &'a Exit,
    /// The entry of the lists it stands for.
    pub choice: &'a EndChoice,
    /// Whether a spoken instruction was recorded, and how.
    pub said: Option<Said>,
}

impl TakenEnd<'_> {
    /// Whether a command from outside takes it, no key.
    pub fn by_command(&self) -> bool {
        self.exit.on == On::Command
    }
}

/// Every end a recording of `made`'s workflow can take where the keys of
/// the exits `heard` come to DanyWhere (`registration::heard`), each exit
/// once per way to it ([`Said`]), in the order they are reached from rest: a
/// key this system doesn't register leads nowhere, a release and a passing
/// hold time belong to a key that went down.
pub fn ends_taken<'a>(made: &'a Made, heard: &HashSet<String>) -> Vec<TakenEnd<'a>> {
    let workflow = &made.workflow;
    let has = |exit: &Exit, action: &Action| exit.steps.iter().any(|step| step.action == *action);
    let mut seen = HashSet::from([(REST, Phase::Idle, None)]);
    let mut queue = VecDeque::from([(REST, Phase::Idle, None)]);
    let mut ends = Vec::new();
    while let Some((circle, phase, said)) = queue.pop_front() {
        for exit in workflow.triggers_from(circle) {
            let (exit, keys) = (exit.exit, exit.keys);
            let dead = exit.on == On::Press && keys != Some(OTHER_KEY) && !heard.contains(&exit.id);
            if dead {
                continue;
            }
            let origin = made.origins.get(&exit.id);
            if let Some(Origin::Ends(choice)) = origin.filter(|_| phase != Phase::Idle) {
                ends.push(TakenEnd { exit, choice, said });
            }
            let after = phase_after(exit, phase);
            // No recording runs before it: out of rest or another circle
            // without one, or a secret recording another of rest's keys
            // interrupts is gone, and that key starts at rest.
            let from_rest = phase == Phase::Idle || has(exit, &Action::DiscardRecording);
            let said_then = if after == Phase::Idle {
                None
            } else if has(exit, &Action::StartInstruction) {
                Some(if from_rest {
                    Said::Alone
                } else {
                    Said::AfterDictation
                })
            } else if from_rest {
                None
            } else {
                said
            };
            if seen.insert((exit.to, after, said_then)) {
                queue.push_back((exit.to, after, said_then));
            }
        }
    }
    ends
}

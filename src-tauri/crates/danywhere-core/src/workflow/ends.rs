//! How a workflow ends a recording, read from its exits, for whoever has to
//! say it before the recording ends: the overlay's sign of the end that is
//! expected (`end_keys::expected_end`, `dictation_start::plan_tapped`).
//! What it reads is what the exit's steps do; the run that takes the exit
//! is [`super::run::step`].

use super::model::{Action, Exit, Workflow};
use super::run::{step, Event, Position};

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

/// What `exit` of `workflow` does with the text, where it ends a recording
/// (it stops it without discarding it); else `None`.
pub fn end_of(workflow: &Workflow, exit: &Exit) -> Option<EndOf> {
    let has = |action: Action| exit.steps.iter().any(|step| step.action == action);
    if !has(Action::StopRecording) || has(Action::DiscardRecording) {
        return None;
    }
    let post = exit.steps.iter().find(|step| {
        matches!(
            step.action,
            Action::PostProcess | Action::PostProcessWithInstruction
        )
    });
    let mut end = EndOf {
        post_processes: post.is_some(),
        prompt_id: post.and_then(|step| step.prompt_id.clone()),
        earlier_dictations: post.is_some_and(|step| {
            step.earlier_dictations
                .unwrap_or(workflow.defaults.earlier_dictations)
        }),
        context_along: post.is_some() && workflow.pieces_of(exit).context.along,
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
    let mut position = Position::rest();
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
        if nr == 1 && position.circle == super::REST {
            return None;
        }
    }
    None
}

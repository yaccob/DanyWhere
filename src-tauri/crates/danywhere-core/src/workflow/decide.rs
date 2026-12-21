//! What whoever runs a workflow carries out for the exits a run took
//! ([`run::Ran::taken`](super::run::Ran)), in the coordinator's terms: a
//! recording started under a binding, started secretly, shown, discarded,
//! a key handed on, the cut to a spoken instruction of an instruction
//! shortcut, and the end as an [`EndChoice`]. The binding, the instruction
//! shortcut and the end come from the entry of the lists the exit stands
//! for ([`Made::origins`]); what the end does with the text stays with the
//! dictation's snapshot, which resolves the `EndChoice` (until an exit's
//! steps say all of it).
//!
//! An exit whose steps start, cut or end a recording and that stands for
//! no entry can't be carried out: [`Unnamed`] names it. A workflow made of
//! lists has none (`workflow/tests/decide.rs`).
//!
//! An exit at rest whose steps begin with A8 starts the recording as the
//! spoken instruction from its first moment ([`Decision::StartInstruction`]):
//! under the binding it stands for, or, where it stands for none, under a
//! binding named after it ([`binding_of_exit`]). The exit that ends such a
//! recording ends it as the end it stands for, as every end does; one that
//! stands for none is [`Unnamed`] until an end can be read from an exit's
//! steps alone.

use super::from_lists::{Made, Origin};
use super::model::{Action, Exit, Pieces, REST};
use crate::end_keys::EndChoice;

/// One thing to carry out, in the order of the exits and their steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// A recording begins under this binding.
    Start { binding_id: String },
    /// Only the microphone runs under this binding, while a tap-through
    /// key is down.
    StartSecret { binding_id: String },
    /// The secret recording shows.
    Reveal,
    /// The recording is dropped.
    Discard,
    /// A key goes on to the application in front:
    /// [`OTHER_KEY`](super::OTHER_KEY) for the one pressed.
    PassKey(String),
    /// The recording is cut to the spoken instruction of this instruction
    /// shortcut.
    Instruction { id: String },
    /// The recording ends as this choice does.
    Stop(EndChoice),
    /// A recording begins under this binding as a spoken instruction from
    /// its first moment: nothing is dictated before it (A8 at rest).
    StartInstruction { binding_id: String },
}

/// The binding a recording runs under that an exit at rest starts without
/// standing for an entry of the lists: named after the exit.
pub fn binding_of_exit(exit_id: &str) -> String {
    format!("{EXIT_BINDING}{exit_id}")
}

/// What [`binding_of_exit`] puts before an exit's id.
const EXIT_BINDING: &str = "workflow:";

/// Whether `binding_id` is a binding of an exit at rest's own
/// ([`binding_of_exit`]), which goes to the coordinator as a start
/// shortcut's does.
pub fn is_exit_binding(binding_id: &str) -> bool {
    binding_id
        .strip_prefix(EXIT_BINDING)
        .is_some_and(|exit| !exit.is_empty())
}

/// What becomes of the pieces for a spoken instruction from rest that
/// started under `binding_id` in `made`'s workflow: the rule of the exit at
/// rest that starts it (the workflow's defaults with the exit's own changes
/// laid over them), the workflow's defaults where no such exit is found.
pub fn pieces_at_instruction_start(made: &Made, binding_id: &str) -> Pieces {
    made.workflow
        .exits
        .iter()
        .find(|exit| {
            matches!(
                of_exit(made, exit).as_deref(),
                Ok([Decision::StartInstruction { binding_id: of }, ..]) if of == binding_id
            )
        })
        .map(|exit| made.workflow.pieces_of(exit))
        .unwrap_or_else(|| made.workflow.default_pieces())
}

/// An exit whose steps need an entry of the lists and that stands for none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unnamed {
    pub exit: String,
}

/// What to carry out for `taken`, exits of `made`'s workflow, in their
/// order.
pub fn decisions(made: &Made, taken: &[&Exit]) -> Result<Vec<Decision>, Unnamed> {
    let mut decisions = Vec::new();
    for exit in taken {
        decisions.extend(of_exit(made, exit)?);
    }
    Ok(decisions)
}

/// What to carry out for `exit`.
pub fn of_exit(made: &Made, exit: &Exit) -> Result<Vec<Decision>, Unnamed> {
    let origin = made.origins.get(&exit.id);
    let unnamed = || Unnamed {
        exit: exit.id.clone(),
    };
    let binding = || match origin {
        Some(Origin::Starts { binding_id }) => Ok(binding_id.clone()),
        _ => Err(unnamed()),
    };
    let mut decisions = Vec::new();
    let mut ends = false;
    for step in &exit.steps {
        match step.action {
            Action::StartRecording => decisions.push(Decision::Start {
                binding_id: binding()?,
            }),
            Action::StartSecret => decisions.push(Decision::StartSecret {
                binding_id: binding()?,
            }),
            Action::RevealRecording => decisions.push(Decision::Reveal),
            Action::DiscardRecording => decisions.push(Decision::Discard),
            Action::PassKey => {
                decisions.push(Decision::PassKey(step.key.clone().unwrap_or_default()))
            }
            // A8 at rest: the recording is the spoken instruction from its
            // first moment, under the binding the exit stands for, or one
            // named after the exit where it stands for none.
            Action::StartInstruction if exit.from == REST && decisions.is_empty() => decisions
                .push(Decision::StartInstruction {
                    binding_id: match origin {
                        Some(Origin::Starts { binding_id }) => binding_id.clone(),
                        _ => binding_of_exit(&exit.id),
                    },
                }),
            Action::StartInstruction => match origin {
                Some(Origin::Instructs { id }) => {
                    decisions.push(Decision::Instruction { id: id.clone() })
                }
                _ => return Err(unnamed()),
            },
            // Stopping before the instruction is part of the cut; a stop
            // that leads to rest ends the recording.
            Action::StopRecording => ends = exit.to == REST,
            _ => {}
        }
    }
    if ends {
        match origin {
            Some(Origin::Ends(end)) => decisions.push(Decision::Stop(end.clone())),
            _ => return Err(unnamed()),
        }
    }
    Ok(decisions)
}

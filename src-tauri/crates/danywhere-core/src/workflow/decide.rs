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

use super::from_lists::{Made, Origin};
use super::model::{Action, Exit, REST};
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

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
//! An exit out of a circle without a recording whose steps begin with A8
//! starts the recording as the spoken instruction from its first moment
//! ([`Decision::StartInstruction`]):
//! under the binding it stands for, or, where it stands for none, under a
//! binding named after it ([`binding_of_exit`]). The exit that ends such a
//! recording ends it as the end it stands for, as every end does; one added
//! like no other stands for an end of its own ([`EndChoice::OfBox`]).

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

/// The binding of an exit out of another circle without a recording than
/// rest (`states`): its key is registered under it and a recording it
/// starts runs under it; and that of a key of a recording no entry of the
/// lists has (`registration::recording_bindings_of`). Its name differs from [`binding_of_exit`]'s, since
/// a letter alone may be a key there, but not at rest
/// (`key_combo::registration`).
pub fn binding_in_state(exit_id: &str) -> String {
    format!("{STATE_BINDING}{exit_id}")
}

/// What [`binding_in_state`] puts before an exit's id.
const STATE_BINDING: &str = "workflow_state:";

/// The binding of a key that is taken only as any other key, by a number
/// (`registration::by_state`): a binding stands in the log, and no line there
/// says which key a person typed.
pub fn binding_of_other(number: u32) -> String {
    binding_in_state(&format!("{OTHER_BINDING}{number}"))
}

const OTHER_BINDING: &str = "other:";

/// Whether `binding_id` is one of [`binding_of_other`].
pub fn is_binding_of_other(binding_id: &str) -> bool {
    let exit = binding_id.strip_prefix(STATE_BINDING);
    exit.is_some_and(|exit| exit.starts_with(OTHER_BINDING))
}

/// What stands in the log and in errors for a binding, its keys or what went
/// wrong with it: itself, but for a key taken only as any other key, whose
/// number, name and error would each say which one somebody typed. Neither
/// `Display` nor `Debug` gives that away, so whatever is written about a
/// binding whose keys follow the workflow goes through here
/// (`scripts/tapped-key-log.test.ts`).
#[derive(Clone, PartialEq, Eq)]
pub struct Said(Option<String>);

impl Said {
    /// `what`, of the binding `binding_id`.
    pub fn of(binding_id: &str, what: &str) -> Self {
        Self((!is_binding_of_other(binding_id)).then(|| what.to_string()))
    }
}

impl std::fmt::Display for Said {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.as_deref().unwrap_or("a key taken as any other key"))
    }
}

impl std::fmt::Debug for Said {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self}")
    }
}

/// The binding id `binding_id` as it may be written.
pub fn said_id(binding_id: &str) -> Said {
    Said::of(binding_id, binding_id)
}

/// The keys of `binding` as they may be written.
pub fn said_keys(binding: &crate::settings::ShortcutBinding) -> Said {
    Said::of(&binding.id, &binding.current_binding)
}

/// The ids of `bindings` for the log; of the keys taken only as any other key
/// how many, since the last one taken off is the one somebody pressed.
pub fn for_the_log(bindings: &[crate::settings::ShortcutBinding]) -> Vec<String> {
    let ids = bindings.iter().map(|one| one.id.clone());
    let (others, mut named): (Vec<_>, Vec<_>) = ids.partition(|id| is_binding_of_other(id));
    if !others.is_empty() {
        named.push(format!("{} other keys", others.len()));
    }
    named
}

/// Whether `binding_id` is one of [`binding_in_state`].
pub fn is_state_binding(binding_id: &str) -> bool {
    binding_id
        .strip_prefix(STATE_BINDING)
        .is_some_and(|exit| !exit.is_empty())
}

/// The binding of an exit at rest that starts nothing: its key only leads
/// to another circle. Like a start's it needs a modifier where rest asks
/// for one, but it is no way out of a recording (`key_lock::way_out`).
pub fn binding_of_switch(exit_id: &str) -> String {
    format!("{SWITCH_BINDING}{exit_id}")
}

/// What [`binding_of_switch`] puts before an exit's id.
const SWITCH_BINDING: &str = "workflow_switch:";

/// Whether `binding_id` is one of [`binding_of_switch`].
pub fn is_switch_binding(binding_id: &str) -> bool {
    binding_id
        .strip_prefix(SWITCH_BINDING)
        .is_some_and(|exit| !exit.is_empty())
}

/// Whether `binding_id` is a binding of an exit's own ([`binding_of_exit`],
/// [`binding_in_state`], [`binding_of_switch`]), which goes to the
/// coordinator as a start shortcut's does.
pub fn is_exit_binding(binding_id: &str) -> bool {
    is_state_binding(binding_id)
        || is_switch_binding(binding_id)
        || binding_id
            .strip_prefix(EXIT_BINDING)
            .is_some_and(|exit| !exit.is_empty())
}

/// The binding of its own `exit`, out of a circle without a recording, has.
pub fn own_binding(exit: &Exit) -> String {
    if exit.from == REST {
        binding_of_exit(&exit.id)
    } else {
        binding_in_state(&exit.id)
    }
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
    let idle = std::cell::OnceCell::new();
    of_exit_in(made, exit, &|circle| {
        circle == REST
            || idle
                .get_or_init(|| super::states::without_recording(&made.workflow))
                .contains(&circle)
    })
}

/// [`of_exit`], where `idle` says whether no recording runs in a circle.
pub fn of_exit_in(
    made: &Made,
    exit: &Exit,
    idle: &dyn Fn(u32) -> bool,
) -> Result<Vec<Decision>, Unnamed> {
    let origin = made.origins.get(&exit.id);
    let unnamed = || Unnamed {
        exit: exit.id.clone(),
    };
    let in_state = || exit.from != REST && idle(exit.from);
    let binding = || match origin {
        Some(Origin::Starts { .. }) if in_state() => Ok(binding_in_state(&exit.id)),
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
            // A8 where no recording runs: the recording is the spoken
            // instruction from its first moment, under the binding the exit
            // stands for, or one named after the exit where it stands for
            // none or leaves another circle than rest.
            Action::StartInstruction if decisions.is_empty() && idle(exit.from) => {
                decisions.push(Decision::StartInstruction {
                    binding_id: binding().unwrap_or_else(|_| own_binding(exit)),
                })
            }
            Action::StartInstruction => match origin {
                Some(Origin::Instructs { id }) => {
                    decisions.push(Decision::Instruction { id: id.clone() })
                }
                _ => return Err(unnamed()),
            },
            // Stopping before the instruction is part of the cut; a stop
            // that leads to a circle without a recording, rest or another,
            // ends the recording.
            Action::StopRecording => ends = idle(exit.to),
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

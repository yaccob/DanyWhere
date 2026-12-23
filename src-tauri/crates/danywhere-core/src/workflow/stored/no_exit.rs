//! What a dictation does with its text that ends through no exit of a
//! workflow a person changed. Two kinds of ends come so:
//!
//! - the overlay's button "Insert" and a start shortcut's press as the way
//!   out, while another app holds the keys (`EndChoice::InsertOnly`,
//!   `key_lock::way_out`);
//! - "Copy Last Transcript" during a recording and the services that end
//!   one, as a press of its own key would, though none is pressed
//!   (`EndChoice::ByNoKey`).
//!
//! Whether the text goes to a language model, what goes along and which
//! values its steps run with are then those of a key's exit, which the
//! page's picture shows: of the end the recording's own key would take (the
//! second kind), else of the first end shortcut the workflow has an exit
//! for, else those of the command from outside; without any of them the text
//! goes in as it was spoken. Where the text goes stays the end's own, with
//! the text it appends, but no key is pressed after it: a Return could send
//! a message unasked (user, 2026-12-15).
//!
//! A command from outside ends as the exit that stands for it says, and an
//! end that names post-processing (`EndChoice::AfterInstructionKey`: the
//! service and the command with it) keeps its meaning; neither comes here.
//! In a workflow the lists make, the profile's mode and the end's entry
//! decide as before (`end_keys::resolve`).

use super::super::checks::{phases_of, Phase};
use super::super::commands;
use super::super::edit::{as_carried_out, delivers, read_as};
use super::super::from_lists::{Made, Origin};
use super::super::model::{Action, TOGGLE};
use crate::append_text::KeyPlatform;
use crate::end_keys::{choice_of_id, resolve, EndChoice, EndKey};
use crate::end_steps::{delivery_steps, steps_of, ExitSteps};
use crate::profiles::ProfileValues;
use crate::settings::PostProcessMode;

/// Whether `choice` ends a recording by no key and no command, so that no
/// exit stands for it; after an instruction shortcut too.
fn without_an_exit(choice: &EndChoice) -> bool {
    match choice {
        EndChoice::InsertOnly | EndChoice::ByNoKey(_) => true,
        EndChoice::AfterInstructionKey(inner) => without_an_exit(inner),
        _ => false,
    }
}

/// The steps and the pieces' rule the end `choice` takes in `made`, the
/// changed workflow that runs for `values`, after a spoken instruction where
/// `spoken` (see the module's head); `None` for an end an exit may stand
/// for.
pub(super) fn steps_for(
    made: &Made,
    values: &ProfileValues,
    choice: &EndChoice,
    spoken: bool,
) -> Option<ExitSteps> {
    if !without_an_exit(choice) {
        return None;
    }
    let phases = phases_of(&made.workflow);
    let instruction = spoken.then_some(&Phase::Instruction);
    let ends_as = |choice: &EndChoice| {
        let read = read_as(choice, instruction);
        made.workflow
            .exits
            .iter()
            .filter(|exit| match made.origins.get(&exit.id) {
                Some(Origin::Ends(end)) => read_as(end, phases.get(&exit.from)) == read,
                _ => false,
            })
            .min_by_key(|exit| exit.from)
    };
    let entry = resolve(values, choice, "");
    let exit = std::iter::once(choice_of_id(values, &entry.id))
        .chain(
            values
                .end_keys
                .iter()
                .map(|end| EndChoice::Key(end.id.clone())),
        )
        .chain(commands::toggle(made, TOGGLE).map(|toggle| toggle.end))
        .find_map(|end| ends_as(&end));
    let platform = KeyPlatform::current();
    let (steps, pieces) = match exit {
        Some(exit) => (as_carried_out(&exit.steps).to_vec(), exit.pieces.clone()),
        None => steps_of(
            &EndKey::default(),
            PostProcessMode::Never,
            false,
            false,
            platform,
        ),
    };
    let delivery = delivery_steps(&entry, platform)
        .into_iter()
        .filter(|step| step.action != Action::SendKey);
    Some(ExitSteps {
        steps: steps
            .into_iter()
            .filter(|step| !delivers(&step.action))
            .chain(delivery)
            .collect(),
        pieces,
    })
}

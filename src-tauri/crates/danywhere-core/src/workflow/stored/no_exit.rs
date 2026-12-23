//! What a dictation does with its text that ends through no exit of a
//! workflow a person changed, or through one the page "Workflow" doesn't
//! show. Two kinds of ends have no exit:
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
//! The command from outside `--toggle-transcription` has an exit, but the
//! page only names it: where no key ends a recording as it does, no change
//! there reaches what it does with the text. Its text then goes to a language
//! model only as the exit of the end shortcut it ends as says, else the first
//! end shortcut's, and never where the command's own exit asks no model
//! ([`command_as_its_key`]); where the text goes, and a key pressed after it,
//! stay the command's.
//!
//! An end that names post-processing (`EndChoice::AfterInstructionKey`: the
//! service and the command with it) keeps its meaning and doesn't come here.
//! In a workflow the lists make, the profile's mode and the end's entry
//! decide as before (`end_keys::resolve`).

use std::collections::HashMap;

use super::super::checks::{phases_of, Phase};
use super::super::commands;
use super::super::edit::{as_carried_out, delivers, read_as};
use super::super::from_lists::{Made, Origin};
use super::super::model::{Action, Exit, On, Step, TOGGLE};
use super::super::step_values::post_processes;
use crate::append_text::KeyPlatform;
use crate::end_keys::{choice_of_id, resolve, EndChoice, EndKey};
use crate::end_steps::{checks_names, delivery_steps, steps_of, ExitSteps};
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

/// The exits of a changed workflow by the end a dictation reads them as.
struct Ends<'a> {
    made: &'a Made,
    phases: HashMap<u32, Phase>,
    /// Whether they are read after a spoken instruction.
    spoken: bool,
}

impl<'a> Ends<'a> {
    fn of(made: &'a Made, spoken: bool) -> Self {
        Self {
            made,
            phases: phases_of(&made.workflow),
            spoken,
        }
    }

    /// The exits that stand for `choice`, the lowest circle's first.
    fn standing_for(&self, choice: &EndChoice) -> Vec<&'a Exit> {
        let read = read_as(choice, self.spoken.then_some(&Phase::Instruction));
        let mut exits: Vec<_> = self
            .made
            .workflow
            .exits
            .iter()
            .filter(|exit| match self.made.origins.get(&exit.id) {
                Some(Origin::Ends(end)) => read_as(end, self.phases.get(&exit.from)) == read,
                _ => false,
            })
            .collect();
        exits.sort_by_key(|exit| exit.from);
        exits
    }
}

/// The end whose entry is `entry`, then the end shortcuts in their order.
fn its_own_then_the_end_shortcuts<'a>(
    values: &'a ProfileValues,
    entry: &EndKey,
) -> impl Iterator<Item = EndChoice> + 'a {
    std::iter::once(choice_of_id(values, &entry.id)).chain(
        values
            .end_keys
            .iter()
            .map(|end| EndChoice::Key(end.id.clone())),
    )
}

/// The steps and the pieces' rule the end `choice` takes in `made`, the
/// changed workflow that runs for `values`, after a spoken instruction where
/// `spoken` (see the module's head); `None` for an end whose own exit says
/// it.
pub(super) fn steps_for(
    made: &Made,
    values: &ProfileValues,
    choice: &EndChoice,
    spoken: bool,
) -> Option<ExitSteps> {
    let ends = Ends::of(made, spoken);
    if !without_an_exit(choice) {
        return command_as_its_key(&ends, values, choice);
    }
    let entry = resolve(values, choice, "");
    let exit = its_own_then_the_end_shortcuts(values, &entry)
        .chain(commands::toggle(made, TOGGLE).map(|toggle| toggle.end))
        .find_map(|end| ends.standing_for(&end).into_iter().next());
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
        steps: delivering(steps, delivery),
        pieces,
    })
}

/// `steps` with `delivery` for what delivers the text there.
fn delivering(steps: Vec<Step>, delivery: impl IntoIterator<Item = Step>) -> Vec<Step> {
    steps
        .into_iter()
        .filter(|step| !delivers(&step.action))
        .chain(delivery)
        .collect()
}

/// How much `steps` ask of a language model: nothing, to check the names of
/// the word lists, or to post-process the text.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Asks {
    Nothing,
    Names,
    Text,
}

impl Asks {
    fn of(steps: &[Step]) -> Self {
        if post_processing(steps).is_some() {
            Self::Text
        } else if checks_names(steps) {
            Self::Names
        } else {
            Self::Nothing
        }
    }
}

fn post_processing(steps: &[Step]) -> Option<&Step> {
    steps.iter().find(|step| post_processes(&step.action))
}

/// What the plain command's end `choice` takes where only a command's exit
/// stands for it and that exit asks a language model as the lists make it:
/// what a key's exit says instead, unless that asks the same or more. `None`
/// where a key ends so too (its box is changed for both), where the command's
/// exit was changed itself, and where no end shortcut has an exit: the
/// command's own exit says it then.
fn command_as_its_key(
    ends: &Ends<'_>,
    values: &ProfileValues,
    choice: &EndChoice,
) -> Option<ExitSteps> {
    if !matches!(choice, EndChoice::Start(_) | EndChoice::Held(_)) {
        return None;
    }
    let own = ends.standing_for(choice);
    let command = *own.first()?;
    if own.iter().any(|exit| exit.on != On::Command) {
        return None;
    }
    let entry = resolve(values, choice, "");
    let (listed, pieces) = steps_of(
        &entry,
        values.post_process_mode,
        ends.spoken,
        false,
        KeyPlatform::current(),
    );
    let asks = Asks::of(&command.steps);
    if asks == Asks::Nothing
        || command.pieces != pieces
        || post_processing(&command.steps) != post_processing(&listed)
    {
        return None;
    }
    let key = its_own_then_the_end_shortcuts(values, &entry).find_map(|end| {
        ends.standing_for(&end)
            .into_iter()
            .find(|exit| exit.on != On::Command)
    })?;
    let asks_the_same = Asks::of(&key.steps) == asks
        && post_processing(&key.steps) == post_processing(&command.steps)
        && key.pieces == command.pieces;
    if asks_the_same || Asks::of(&key.steps) > asks {
        return None;
    }
    let delivery = as_carried_out(&command.steps)
        .iter()
        .filter(|step| delivers(&step.action))
        .cloned();
    Some(ExitSteps {
        steps: delivering(as_carried_out(&key.steps).to_vec(), delivery),
        pieces: key.pieces.clone(),
    })
}

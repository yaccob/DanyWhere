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
//! second kind), else of the first end shortcut, else of the first hold
//! shortcut the workflow has an exit for; without any of them the text goes
//! in as it was spoken. A command's exit never says it, since the page only
//! names the commands and no change there reaches what they do with the
//! text. Where the text goes stays the end's own, with the text it appends,
//! but no key is pressed after it: a Return could send a message unasked
//! (user, 2026-12-15).
//!
//! The command from outside `--toggle-transcription` has an exit, but none
//! a person can change: where no key ends a recording as it does, its text
//! goes to a language model as the same key's exit says
//! ([`command_as_its_key`]); where the text goes, and a key pressed after
//! it, stay the command's.
//!
//! An end whose key Linux never hears (`view::END_NOT_ON_LINUX`) doesn't run,
//! but it is drawn and says it all the same ([`with_unheard_ends`]).
//!
//! Neither ever sends more than the command's exit alone would, which
//! follows the profile's mode ([`no_more_than`]): where that asks no model,
//! or keeps earlier dictations or the pieces back, so do they.
//!
//! A workflow without any key's exit, a start's among them (the keyboard
//! library switched off, `None`), has no box that could say it: the commands
//! are all of it, and their exits say it themselves.
//!
//! A box a change gave an end of its own (`edit::of_end::ENDED_AS`) still says
//! it for the end it was, where no key's box stands for that end any more.
//!
//! An end that names post-processing (`EndChoice::AfterInstructionKey`: the
//! service and the command with it) keeps its meaning and doesn't come here.
//! In a workflow the lists make, the profile's mode and the end's entry
//! decide as before (`end_keys::resolve`).

use super::super::checks::{phases_of, Phases};
use super::super::commands;
use super::super::edit::of_end::ended_as;
use super::super::edit::{as_carried_out, delivers, read_as};
use super::super::from_lists::{Made, Origin};
use super::super::model::{
    Action, Exit, On, RuleOverride, Step, Workflow, TOGGLE, TOGGLE_POST_PROCESS,
};
use super::super::runnable::Lacks;
use super::super::step_values::{post_processes, Along};
use super::super::view::END_NOT_ON_LINUX;
use super::check_names::{changed, MadeBy};
use super::{what_runs, TakenExit};
use crate::append_text::KeyPlatform;
use crate::end_keys::{choice_of_id, resolve, EndChoice, EndKey};
use crate::end_steps::{checks_names, delivery_steps, steps_of, ExitSteps};
use crate::model_choice::only_here;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, PostProcessMode};
use crate::step_models::{named_by, named_in};

/// Whether `choice` ends a recording by no key and no command, so that no
/// exit stands for it; after an instruction shortcut too.
fn without_an_exit(choice: &EndChoice) -> bool {
    match choice {
        EndChoice::InsertOnly | EndChoice::ByNoKey(_) => true,
        EndChoice::AfterInstructionKey(inner) => without_an_exit(inner),
        _ => false,
    }
}

/// The exits of `made` that say what `choice` does, after a spoken instruction
/// where `spoken`, as an instruction shortcut's end always comes: the one
/// `taken` where it stands for it.
pub(super) fn standing_for<'a>(
    made: &'a Made,
    choice: &EndChoice,
    spoken: bool,
    taken: Option<&'a TakenExit>,
) -> Vec<&'a Exit> {
    let spoken = spoken || matches!(choice, EndChoice::Instruction(_));
    let ends = Ends {
        taken,
        ..Ends::of(made, spoken)
    };
    ends.standing_for(choice)
}

/// The exits of a changed workflow by the end a dictation reads them as.
struct Ends<'a> {
    made: &'a Made,
    phases: Phases,
    /// Whether they are read after a spoken instruction.
    spoken: bool,
    /// The one the recording ended through, where it is known.
    taken: Option<&'a TakenExit>,
}

impl<'a> Ends<'a> {
    fn of(made: &'a Made, spoken: bool) -> Self {
        Self {
            made,
            phases: phases_of(&made.workflow),
            spoken,
            taken: None,
        }
    }

    /// Whether no key has an exit in the workflow, only commands. One that
    /// doesn't run counts: it is gone from the exits, but not from the origins.
    fn of_commands_only(&self) -> bool {
        let exits = &self.made.workflow.exits;
        let is_there = |id: &String| exits.iter().any(|exit| exit.id == *id);
        exits.iter().all(|exit| exit.on == On::Command) && self.made.origins.keys().all(is_there)
    }

    /// The first exit a key takes that stands for one of `ends`, in their
    /// order.
    fn of_a_key(&self, ends: impl Iterator<Item = EndChoice>) -> Option<&'a Exit> {
        ends.flat_map(|end| self.saying(&end))
            .find(|exit| exit.on != On::Command)
    }

    /// The exits that say what `choice` does: those that stand for it, and
    /// where no key's does, before the commands' the boxes that did.
    fn saying(&self, choice: &EndChoice) -> Vec<&'a Exit> {
        let mut exits = self.standing_for(choice);
        if exits.iter().all(|exit| exit.on == On::Command) {
            let mut once = self.once_standing_for(choice);
            once.append(&mut exits);
            return once;
        }
        exits
    }

    /// The exits that stood for `choice` until a change gave them an end of
    /// their own, the lowest circle's first.
    fn once_standing_for(&self, choice: &EndChoice) -> Vec<&'a Exit> {
        self.reading_as(choice, |exit| match self.made.origins.get(&exit.id) {
            Some(Origin::Ends(EndChoice::OfBox(_))) => ended_as(exit),
            _ => None,
        })
    }

    /// The exits that stand for `choice`, the lowest circle's first.
    fn standing_for(&self, choice: &EndChoice) -> Vec<&'a Exit> {
        self.reading_as(choice, |exit| match self.made.origins.get(&exit.id) {
            Some(Origin::Ends(end)) => Some(end.clone()),
            _ => None,
        })
    }

    /// The exits whose end by `end_of` reads as `choice`: of them those that do
    /// what the one taken did, and one out of a circle the text and the
    /// instruction lead into only where no other does.
    fn reading_as(
        &self,
        choice: &EndChoice,
        end_of: impl Fn(&Exit) -> Option<EndChoice>,
    ) -> Vec<&'a Exit> {
        let read = read_as(choice, self.spoken);
        let mut exits: Vec<_> = self
            .made
            .workflow
            .exits
            .iter()
            .filter(|exit| {
                let mut spoken = self.phases.ended_by(exit).into_iter();
                end_of(exit).is_some_and(|end| spoken.any(|spoken| read_as(&end, spoken) == read))
            })
            .collect();
        let of_both = |exit: &&Exit| self.phases.spoken(exit.from).len() > 1;
        let taken = |exit: &&Exit| self.taken.is_some_and(|taken| taken.is(exit));
        if exits.iter().any(taken) {
            exits.retain(taken);
        }
        if !exits.iter().all(of_both) {
            exits.retain(|exit| !of_both(exit));
        }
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

/// The ends whose key's exit says it for the end of `entry`, in their order:
/// its own, the end shortcuts', the hold shortcuts'.
fn whose_key_says_it<'a>(
    values: &'a ProfileValues,
    entry: &EndKey,
) -> impl Iterator<Item = EndChoice> + 'a {
    let holds = values.hold_keys.iter();
    its_own_then_the_end_shortcuts(values, entry)
        .chain(holds.map(|hold| EndChoice::Held(hold.id.clone())))
}

/// `made` with the ends again, as they are drawn, that don't run only because
/// Linux never hears their keys: a command and the overlay's button end a
/// dictation there too, and these say what becomes of its text. `None` where
/// there are none.
fn with_unheard_ends(made: &Made, values: &ProfileValues) -> Option<Made> {
    let unheard =
        |lacks: &Lacks| matches!(lacks, Lacks::Fault { code, .. } if code == END_NOT_ON_LINUX);
    let stopped = &made.not_carried_out;
    stopped.values().find(|lacks| unheard(lacks))?;
    let drawn = Workflow::from_json(values.workflow.as_ref()?).ok()?;
    let ends = drawn.exits.into_iter();
    let mut all = made.clone();
    all.workflow
        .exits
        .extend(ends.filter(|exit| stopped.get(&exit.id).is_some_and(unheard)));
    Some(all)
}

/// The steps and the pieces' rule the end `choice` takes in `made`, the
/// changed workflow that runs for `values`, after a spoken instruction where
/// `spoken` (see the module's head); `None` for an end whose own exit says
/// it, as the one `taken` does where a key took it.
pub(super) fn steps_for(
    made: &Made,
    values: &ProfileValues,
    choice: &EndChoice,
    spoken: bool,
    taken: Option<&TakenExit>,
) -> Option<ExitSteps> {
    let drawn = with_unheard_ends(made, values);
    let ends = Ends::of(drawn.as_ref().unwrap_or(made), spoken);
    if !without_an_exit(choice) {
        let by_a_key = |exit: &&Exit| exit.on != On::Command;
        // Of those that run (`made`, not `drawn`): the caller looks there.
        let says_it = |taken| {
            let exits = standing_for(made, choice, spoken, Some(taken)).into_iter();
            exits.filter(by_a_key).any(|exit| taken.is(exit))
        };
        if taken.is_some_and(says_it) {
            return None;
        }
        if let (true, Some(once)) = (
            ends.standing_for(choice).is_empty(),
            ends.once_standing_for(choice).first(),
        ) {
            return Some(as_it_says(once));
        }
        return command_as_its_key(&ends, values, choice);
    }
    let entry = resolve(values, choice, "");
    // The most it may send: what the first of its own end, the end shortcuts
    // and the command from outside says, whoever takes that exit.
    let most = its_own_then_the_end_shortcuts(values, &entry)
        .chain(commands::toggle(made, TOGGLE).map(|toggle| toggle.end))
        .find_map(|end| ends.saying(&end).into_iter().next());
    let key = ends.of_a_key(whose_key_says_it(values, &entry));
    let says = match (key, most) {
        (Some(key), Some(most)) => no_more_than(made, key, most),
        (None, Some(most)) if ends.of_commands_only() => as_it_says(most),
        _ => as_spoken(),
    };
    let delivery = delivery_steps(&entry, KeyPlatform::current())
        .into_iter()
        .filter(|step| step.action != Action::SendKey);
    Some(ExitSteps {
        steps: delivering(says.steps, delivery),
        pieces: says.pieces,
    })
}

/// The speech model a dictation with `values`, their workflow among them, is
/// recognized with once it ended as `choice`, through `taken`, after a spoken
/// instruction where `spoken`; `None`: the profile's. The one place that says
/// it, for the end itself and for each later look at it (`profile_redo`, and
/// `entry_app_profile::hear_as_its_end`, where the model in use stands for the
/// profile's).
///
/// - The model of the box that stands for the end. A command, and an end
///   without a box, go by the key's box that says what they do; a command that
///   keeps the recording on this computer itself sends nothing out.
/// - Where the end has no box there, or nobody chose it, as where the
///   microphone closes by itself: this computer, as long as any box there
///   recognizes here. A command that does something else there than where it
///   was taken counts as its key, which [`TakenExit`] doesn't tell it from.
pub(crate) fn model_at_end(
    stored: &AppSettings,
    values: &ProfileValues,
    choice: &EndChoice,
    spoken: bool,
    taken: Option<&TakenExit>,
) -> Option<String> {
    // First, and cheap: most workflows name no model at all.
    if named_in(values.workflow.as_ref()?).is_empty() {
        return None;
    }
    let (made, _) = what_runs(changed(values, &MadeBy::of(stored))?);
    let made = with_unheard_ends(&made, values).unwrap_or(made);
    let mut ends = Ends::of(&made, spoken || matches!(choice, EndChoice::Instruction(_)));
    ends.taken = taken;
    let mut boxes = ends.saying(choice);
    ends.taken = None;
    let commanded = |exit: &Exit| exit.on == On::Command && taken.is_some_and(|it| it.is(exit));
    if without_an_exit(choice) || boxes.iter().any(|exit| commanded(exit)) {
        let entry = resolve(values, choice, "");
        boxes.splice(0..0, ends.of_a_key(whose_key_says_it(values, &entry)));
    } else {
        boxes.retain(|exit| exit.on != On::Command);
    }
    let says = boxes.first().copied();
    if says.is_none() {
        boxes.extend(&made.workflow.exits);
    }
    let named = |exit: &Exit| named_by(&exit.steps).next().map(str::to_string);
    let here = |exit: &&Exit| only_here(named(exit).as_ref().unwrap_or(&values.selected_model));
    boxes.into_iter().find(here).or(says).and_then(named)
}

/// What `exit` says itself.
fn as_it_says(exit: &Exit) -> ExitSteps {
    ExitSteps {
        steps: as_carried_out(&exit.steps).to_vec(),
        pieces: exit.pieces.clone(),
    }
}

/// The text goes in as it was spoken: no language model is asked. Also what
/// `EndChoice::AsSpoken` does in every workflow, the lists' too.
pub(super) fn as_spoken() -> ExitSteps {
    let (steps, pieces) = steps_of(
        &EndKey::default(),
        PostProcessMode::Never,
        false,
        false,
        KeyPlatform::current(),
    );
    ExitSteps { steps, pieces }
}

/// What the key's exit `key` says, as far as `most` sends as much: `most`'s
/// own steps where `key` asks more of a language model, and earlier
/// dictations and the pieces stay behind where `most` keeps them back.
fn no_more_than(made: &Made, key: &Exit, most: &Exit) -> ExitSteps {
    let mut says = as_it_says(key);
    if key.id == most.id || Asks::of(&key.steps) == Asks::Nothing {
        return says;
    }
    if Asks::of(&key.steps) > Asks::of(&most.steps) {
        return as_it_says(most);
    }
    if Asks::of(&key.steps) != Asks::Text {
        return says;
    }
    let along = Along::of(&most.steps, most.pieces.as_ref(), &made.workflow.defaults);
    if !along.earlier_dictations {
        for step in &mut says.steps {
            if post_processes(&step.action) {
                step.earlier_dictations = Some(false);
            }
        }
    }
    let keep_back = |rule: &mut Option<RuleOverride>| {
        rule.get_or_insert_default().along = Some(false);
    };
    if !along.pieces.text.along {
        keep_back(&mut says.pieces.get_or_insert_default().text);
    }
    if !along.pieces.context.along {
        keep_back(&mut says.pieces.get_or_insert_default().context);
    }
    says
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

/// Whether `steps` ask no language model for anything.
pub(super) fn asks_nobody(steps: &[Step]) -> bool {
    Asks::of(steps) == Asks::Nothing
}

fn post_processing(steps: &[Step]) -> Option<&Step> {
    steps.iter().find(|step| post_processes(&step.action))
}

/// What the plain command's end `choice` takes where only a command's exit
/// stands for it and that exit asks a language model, as the lists make it
/// or as a box it shared with a key left it: what a key's exit says instead
/// ([`no_more_than`]), and without one the text goes in as it was spoken.
/// `None` where the command's own exit says it: a key ends so too (its box
/// is changed for both), it is the command that names post-processing, no
/// key has an exit at all, or the key's says the same or asks more.
fn command_as_its_key(
    ends: &Ends<'_>,
    values: &ProfileValues,
    choice: &EndChoice,
) -> Option<ExitSteps> {
    if !matches!(
        choice,
        EndChoice::Start(_) | EndChoice::Held(_) | EndChoice::Key(_)
    ) {
        return None;
    }
    let own = ends.standing_for(choice);
    let command = *own.first()?;
    let names_it = |exit: &&Exit| exit.keys.as_deref().map(str::trim) == Some(TOGGLE_POST_PROCESS);
    if own.iter().any(|exit| exit.on != On::Command)
        || own.iter().all(names_it)
        || ends.of_commands_only()
    {
        return None;
    }
    let asks = Asks::of(&command.steps);
    if asks == Asks::Nothing {
        return None;
    }
    let entry = resolve(values, choice, "");
    let says = match ends.of_a_key(whose_key_says_it(values, &entry)) {
        Some(key) => {
            let asks_the_same = Asks::of(&key.steps) == asks
                && post_processing(&key.steps) == post_processing(&command.steps)
                && key.pieces == command.pieces;
            if asks_the_same || Asks::of(&key.steps) > asks {
                return None;
            }
            no_more_than(ends.made, key, command)
        }
        None => as_spoken(),
    };
    let delivery = as_carried_out(&command.steps)
        .iter()
        .filter(|step| delivers(&step.action))
        .cloned();
    Some(ExitSteps {
        steps: delivering(says.steps, delivery),
        pieces: says.pieces,
    })
}

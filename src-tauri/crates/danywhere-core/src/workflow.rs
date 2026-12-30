//! DanyWhere: a workflow, the keys of a profile as one formal state
//! diagram (user, 2026-12-16: "ein formales Zustandsdiagramm").
//!
//! A workflow has numbered circles; circle 0 is rest, where no recording
//! runs, and the others are the numbers its exits name. Each circle has
//! exits, and an exit has exactly one event, the steps it takes in their
//! order, and the circle it leads to. There are four events: a key pressed,
//! a key released (its main key going up, user, 519 a), a key held for the
//! hold time since its press, and a command from outside
//! (`--toggle-transcription`, its signal, a service), which counts as a
//! press. An exit names only the key that moves: what is held already is
//! what the way into the circle pressed. Every action is a
//! step of its own ([`Action`]); a step names only the parameters in which
//! it differs from the workflow's defaults ([`Defaults`]), or that it can't
//! do without (the text it types, the key it sends).
//!
//! What becomes of the collected pieces is no step (user, 2026-12-16,
//! 23:47: "Ohne die Textbausteine in den Kästen"): the workflow's defaults
//! say, for the text pieces and for the context apart, whether they go
//! along and what becomes of them afterwards ([`PieceRule`]: disabled,
//! removed or kept as they are), and an exit may differ from them
//! ([`PiecesOverride`]). Nothing collected is ever removed by itself: only a
//! person sets [`After::Removed`].
//!
//! Outside the workflow, kept by whoever runs it (`transcription_coordinator`,
//! `shortcut::profile_sync`):
//! - Escape, and the whole app's keys (`app_keys`), which go before every
//!   key of a workflow: an end or instruction key on their combination
//!   isn't registered;
//! - the way out while another app holds the keys (`key_lock::way_out`);
//! - the presses remembered while a dictation is processed;
//! - the 50 ms after a release in which a press of the same key is the
//!   system's repeat (`RELEASE_GRACE`), and the 30 ms in which a second
//!   press counts as the first (`DEBOUNCE`);
//! - a start that didn't begin (no microphone, a model that doesn't load)
//!   and a cut to the instruction that failed: the run is at rest again;
//! - "Insert only" on the overlay's button and at that way out, "Copy Last
//!   Transcript" during a recording and DanyWhere's "end dictation" services
//!   (`start_keys::service_end`): where no exit stands for that end, what
//!   happens to the text before it goes where it goes is read from a key's
//!   exit (`stored::end_steps`, `stored`'s `no_exit`);
//! - of the secret recording at a tap whatever goes beyond the steps that
//!   start, show and discard it (`TapThroughPhase`).
//!
//! A profile follows the defaults' workflow or has a whole one of its own;
//! it doesn't inherit exit by exit (user, 2026-12-16, question 1 a).
//!
//! What the app uses already: which combinations are registered, at rest and
//! during a recording (`shortcut::profile_sync` asks
//! [`registration::registered_now`] of the workflow of the profile that
//! applies now), with the workflows worked out at each stored change of the
//! settings and kept ([`KeptWorkflows`]), so that a press never waits for
//! one; a workflow with an error doesn't run, and the lists' keys are
//! registered then ([`registration::list_bindings`]). A key held while the
//! profile changes follows its key, as [`same_state`] does: it ends as
//! what it means in the new profile (`end_keys::followed`), and where it
//! means nothing there, the profile it began in stays until it is let go
//! of (`app_profiles::HeldKey`).
//! The commands from outside (`--toggle-transcription`, its signal)
//! start and end a recording with what the workflow's exits for them stand
//! for ([`commands::command`], by [`Made::origins`]), the lists' only where
//! the workflow has an error; each does what the circle the dictation is in
//! has for it, and nothing where that circle has no exit for it.
//! What a press of a start or hold key is, by which the coordinator
//! decides what it does in a recording (whether it starts, holds, which
//! end it is and which instruction it cuts to), is read from the workflow
//! of the profile whose keys apply now ([`roles::roles`], by playing it
//! and by [`Made::origins`]), the lists' only where the workflow has an
//! error.
//! What the exits a run took come to in the coordinator's terms, the
//! binding a recording starts under, the instruction shortcut it is cut
//! to and the end as an `EndChoice`, says [`decide`], by the entry of the
//! lists each such exit stands for ([`Made::origins`]); the proof's runner
//! of the workflow carries out what it says. The coordinator holds a run of
//! the workflow of the profile whose keys apply now (`transcription_coordinator::follow`):
//! [`run::step`] with every key's edge and command as the coordinator takes
//! it, the profile's change through [`same_state`], and what [`decide`] makes
//! of its exits held against what the coordinator did, a difference said in
//! the log (the coordinator still decides by its own rules, which the proof
//! holds alike, at every key of every sequence).
//!
//! An exit at rest whose steps begin with A8 starts the recording as the
//! spoken instruction from its first moment ([`decide::Decision::StartInstruction`]),
//! nothing dictated before it; the coordinator and the dictation's flow
//! carry it out. The lists never make one: only a workflow built otherwise
//! has it.
//!
//! What is here, and nothing uses yet:
//! - the types and their file form ([`Workflow`]), which keeps every field
//!   it doesn't know, so a newer app's workflow survives an older one, and
//!   a workflow of a newer form, or one it can't read, whole and unrun
//!   ([`Stored`]);
//! - the checks ([`check`]), each with its reason ([`Problem`]), errors and
//!   hints apart ([`Severity`]), for the page that will change a workflow;
//! - the run ([`run::step`]): an event at a moment gives the exits taken
//!   and where the run is then ([`run::Position`]); pure, with the time and
//!   the keys down handed in;
//! - what a circle means ([`meaning_of`]) and the same state in another
//!   workflow ([`same_state`]), for a change of the profile during a
//!   recording;
//! - which combinations the system registers in each circle
//!   ([`registration`]), worked out of the workflow (only the sum of the
//!   circles of a recording is used yet);
//! - [`from_lists`]: the workflow today's four lists of keys, the
//!   post-processing mode and the hold time make, per system and keyboard
//!   library, for the defaults and each profile;
//! - [`Workflow::merged`]: equal circles as one, numbered from rest;
//! - how an exit ends a recording in the overlay's terms
//!   ([`ends::end_of`]), and the end a tapped start key's recording takes
//!   at its next tap ([`ends::when_tapped`]), which is the lists'
//!   `end_keys::expected_end` wherever that tap ends it;
//! - what the page "Workflow" shows of a layer, only to look at
//!   ([`view::view`]), with the workflow unfolded by the keys down for the
//!   drawing ([`diagram::diagram`]);
//! - the values a step runs with ([`step_values`]): the workflow's
//!   defaults, a view of the layer's values, with a step's own laid over
//!   them ([`ExitValues::of`]), which the dictation's start and end read
//!   through.

pub mod change;
mod checks;
mod circle_now;
pub mod commands;
pub mod complete;
pub mod decide;
pub mod diagram;
mod down;
pub mod edit;
pub mod ends;
pub mod evaluator;
pub(crate) mod from_lists;
mod happening;
mod kept;
pub(crate) mod keys;
pub mod keys_at;
mod meaning;
mod merge;
mod model;
mod numbers;
pub mod orders;
pub mod page;
pub mod planned;
pub mod registration;
pub mod roles;
mod rules;
pub mod run;
pub mod runnable;
mod states;
pub mod step_values;
pub mod stored;
pub mod templates;
pub mod view;
mod walk;
pub(crate) mod without_end;

pub(crate) use checks::{phases_of, Phases};
pub use checks::{check, errors, CheckContext, Need, Phase, Problem, Severity};
pub use circle_now::{CircleChange, WorkflowCircleNow};
pub use from_lists::{
    for_settings, from_lists, LayerWorkflows, ListProblem, Made, Origin,
    OWN_KEY_IN_SECRET_DOES_ITS_OWN, SHORT_HOLD_WITH_INSTRUCTION_SENDS,
};
pub use kept::{during_recording, make, Followed, Kept, KeptWorkflows};
pub use meaning::{meaning_of, same_state, Meaning};
pub use model::{
    skipped_fields, Action, After, Defaults, Exit, On, PieceRule, Pieces, PiecesOverride,
    RuleOverride, Step, Stored, Workflow, FORMAT, OTHER_KEY, PRESSED_KEY, REST, TOGGLE,
    TOGGLE_POST_PROCESS,
};
#[cfg(test)]
pub(crate) use numbers::drawn::testing::numbers_of_the_picture;
#[cfg(test)]
pub(crate) use numbers::same_but_for_numbers;
pub(crate) use states::drives;
#[cfg(test)]
pub(crate) use states::without_recording;
pub use states::Drives;
pub use step_values::{ExitValues, Parameter, PARAMETERS};

#[cfg(test)]
pub(crate) mod tests;

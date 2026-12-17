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
//! - "Insert only" on the overlay's button;
//! - DanyWhere's "end dictation" services (`start_keys::service_end`);
//! - of the secret recording at a tap whatever goes beyond the steps that
//!   start, show and discard it (`TapThroughPhase`).
//!
//! A profile follows the defaults' workflow or has a whole one of its own;
//! it doesn't inherit exit by exit (user, 2026-12-16, question 1 a).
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
//! - which combinations the system registers ([`registration`]), worked
//!   out of the workflow;
//! - [`from_lists`]: the workflow today's four lists of keys, the
//!   post-processing mode and the hold time make, per system and keyboard
//!   library, for the defaults and each profile;
//! - [`Workflow::merged`]: equal circles as one, numbered from rest.

mod checks;
pub(crate) mod from_lists;
mod keys;
mod meaning;
mod merge;
mod model;
pub mod registration;
pub mod run;
mod walk;

pub use checks::{check, errors, CheckContext, Need, Phase, Problem, Severity};
pub use from_lists::{
    for_settings, from_lists, LayerWorkflows, ListProblem, Made, OWN_KEY_IN_SECRET_DOES_ITS_OWN,
    SHORT_HOLD_WITH_INSTRUCTION_SENDS,
};
pub use meaning::{meaning_of, same_state, Meaning};
pub use model::{
    Action, After, Defaults, Exit, On, PieceRule, Pieces, PiecesOverride, RuleOverride, Step,
    Stored, Workflow, FORMAT, OTHER_KEY, REST, TOGGLE, TOGGLE_POST_PROCESS,
};

#[cfg(test)]
pub(crate) mod tests;

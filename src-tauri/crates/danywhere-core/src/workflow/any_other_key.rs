//! Where a box of any other key ([`OTHER_KEY`]) may be put: read from
//! `any-other-key.json`, which the page reads too, so neither has a rule of
//! its own. Only a change that brings such a box is held to it
//! ([`super::impossible`]); a workflow that has one elsewhere keeps it.

use std::sync::LazyLock;

use serde::Deserialize;

use super::keys_at::StatePhase;
use super::model::{Action, Exit, On, OTHER_KEY};

#[derive(Deserialize)]
struct Rules {
    events: Vec<On>,
    recording: Vec<StatePhase>,
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    serde_json::from_str(include_str!("any-other-key.json")).expect("the file of this build")
});

/// Whether `exit` is one of any other key in a state that records `phase`
/// where none may be. One that hands the key on to the app in front stands
/// in a secret recording, as the lists make it.
pub(super) fn is_misplaced(exit: &Exit, phase: StatePhase) -> bool {
    let other = |keys: Option<&str>| keys.map(str::trim) == Some(OTHER_KEY);
    let mut steps = exit.steps.iter();
    let hands_on = steps.any(|step| step.action == Action::PassKey && other(step.key.as_deref()));
    exit.on != On::Command
        && other(exit.keys.as_deref())
        && !hands_on
        && !(RULES.events.contains(&exit.on) && RULES.recording.contains(&phase))
}

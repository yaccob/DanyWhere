//! An end of a box's own (user, 2026-12-27): whoever adds a recording says how
//! it ends, also where the workflow has no end it could be like. The exit is
//! added without the exit it is like ([`super::LIKE`]), and its steps say all
//! of it: stop, recognize, post-process or not, History, and what takes the
//! text where it goes. It stands for no entry of the lists but for itself
//! ([`EndChoice::OfBox`]), so it is coupled with no other end, and its steps
//! change alone.
//!
//! It is read from the exit each time and needs no note of its own, so it
//! stays what it is through undo, export and import.

use std::collections::HashSet;

use super::{as_carried_out, frame_of, LIKE};
use crate::end_keys::EndChoice;
use crate::profiles::ProfileValues;
use crate::workflow::from_lists::Origin;
use crate::workflow::model::{Action, Exit, On, Workflow};

/// The end of its own `exit` is, where it ends a recording by a key and is
/// like no other; `idle` are the circles without a recording.
pub(super) fn of(exit: &Exit, idle: &HashSet<u32>) -> Option<Origin> {
    let by_key = matches!(exit.on, On::Press | On::Release | On::Time);
    let stops = as_carried_out(&exit.steps)
        .first()
        .is_some_and(|step| step.action == Action::StopRecording);
    let ends = by_key && stops && !idle.contains(&exit.from) && idle.contains(&exit.to);
    (ends && !exit.extra.contains_key(LIKE))
        .then(|| Origin::Ends(EndChoice::OfBox(exit.id.clone())))
}

/// Whether the steps of `exit` that the dictation's end runs in its own
/// order are those it runs: stop, recognize, History, out of a secret
/// recording after showing it.
pub(super) fn is_framed(exit: &Exit) -> bool {
    let frame = frame_of(exit);
    let actions: Vec<&Action> = frame.iter().map(|(action, ..)| action).collect();
    let shown = match actions.split_first() {
        Some((Action::RevealRecording, rest)) => rest,
        _ => &actions[..],
    };
    shown == [&Action::StopRecording, &Action::Recognize, &Action::History]
}

/// Whether the workflow of `values` has the exit `id` as an end of its own.
pub(crate) fn is_in(values: &ProfileValues, id: &str) -> bool {
    let stored = values.workflow.as_ref();
    let workflow = stored.and_then(|stored| Workflow::from_json(stored).ok());
    workflow.is_some_and(|workflow| {
        let idle = crate::workflow::without_recording(&workflow);
        let mut exits = workflow.exits.iter();
        exits.any(|exit| exit.id == id && of(exit, &idle).is_some())
    })
}

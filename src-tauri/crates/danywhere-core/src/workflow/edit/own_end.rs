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
use crate::workflow::model::{Action, Exit, On, Workflow, OTHER_KEY};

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

/// The exit `id` of the workflow of `values`, where it is an end of its own.
fn find(values: &ProfileValues, id: &str) -> Option<Exit> {
    let workflow = Workflow::from_json(values.workflow.as_ref()?).ok()?;
    let idle = crate::workflow::without_recording(&workflow);
    let mut exits = workflow.exits.into_iter();
    exits.find(|exit| exit.id == id && of(exit, &idle).is_some())
}

/// Whether the workflow of `values` has the exit `id` as an end of its own.
pub(crate) fn is_in(values: &ProfileValues, id: &str) -> bool {
    find(values, id).is_some()
}

/// The key the exit `id` of the workflow of `values` ends a recording by,
/// where it is an end of its own. None is known where any other key does.
pub(crate) fn key_of(values: &ProfileValues, id: &str) -> Option<String> {
    let keys = find(values, id)?.keys?;
    let keys = keys.trim();
    (keys != OTHER_KEY).then(|| keys.to_string())
}

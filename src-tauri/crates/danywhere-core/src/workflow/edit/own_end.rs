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

use super::{as_carried_out, post_processes, LIKE};
use crate::end_keys::EndChoice;
use crate::key_sides::same_press;
use crate::profiles::ProfileValues;
use crate::workflow::checks::{phase_after, same_event, Phase};
use crate::workflow::from_lists::Origin;
use crate::workflow::keys::same_key;
use crate::workflow::model::{Action, Exit, On, Step, Trigger, Workflow, OTHER_KEY};
use crate::workflow::runnable::Lacks;
use crate::workflow::stored::TakenExit;

/// The end of its own `exit` is, where it ends a recording by a key and is
/// like no other.
pub(super) fn of(exit: &Exit) -> Option<Origin> {
    let by_key = matches!(exit.on, On::Press | On::Release | On::Time);
    let stops = as_carried_out(&exit.steps)
        .first()
        .is_some_and(|step| step.action == Action::StopRecording);
    let ends = by_key && stops && phase_after(exit, Phase::Text) == Phase::Idle;
    (ends && !exit.extra.contains_key(LIKE))
        .then(|| Origin::Ends(EndChoice::OfBox(exit.id.clone())))
}

/// Whether the dictation's end runs the steps of `exit` as they stand: first
/// those it runs in its own order (stop, recognize, History; out of a secret
/// recording after showing it), with the check of the names or one
/// post-processing right after the recognition, then what delivers the text, as
/// far as `end_run::plan` runs it.
pub(super) fn is_carried_out(exit: &Exit) -> bool {
    let steps = as_carried_out(&exit.steps);
    let delivers = |step: &Step| super::delivers(&step.action);
    let (own, delivery) = steps.split_at(steps.iter().position(delivers).unwrap_or(steps.len()));
    let after = |at: usize| at > 0 && own[at - 1].action == Action::Recognize;
    let post_processed = own.iter().enumerate();
    let mut post_processed = post_processed.filter(|(_, step)| post_processes(&step.action));
    let placed = post_processed.next().is_none_or(|(at, _)| after(at));
    // Where the check of the names stands say the checks (`check-names-place`).
    let frame = own.iter().map(|step| &step.action);
    let frame = frame.filter(|action| !post_processes(action) && **action != Action::CheckNames);
    frame.eq(&[Action::StopRecording, Action::Recognize, Action::History])
        && placed
        && post_processed.next().is_none()
        && delivery.iter().all(delivers)
        && crate::end_run::plan(delivery).is_ok()
}

/// The first key `exit` presses that can't be sent here, its own too, with why;
/// a command has none of its own, and none follows, and which one any other key is
/// shows only once it is pressed. Where the step names none, only that it isn't
/// carried out.
pub(super) fn key_not_sent(exit: Trigger) -> Option<Lacks> {
    let mut sent = exit
        .steps
        .iter()
        .filter(|step| step.action == Action::SendKey);
    sent.find_map(|step| {
        let own = step.presses_its_key();
        if own && (exit.on == On::Command || exit.is_other()) {
            return None;
        }
        let keys = if own { exit.keys } else { step.key.as_deref() };
        let keys = keys.unwrap_or_default().trim();
        let why = crate::end_run::sent_here(keys).err()?;
        let exit = exit.id.clone();
        Some(if keys.is_empty() || keys == OTHER_KEY {
            Lacks::NotCarriedOut { exit }
        } else {
            let keys = keys.to_string();
            Lacks::KeyNotSent { exit, keys, why }
        })
    })
}

/// The exit `id` of the workflow of `values`, where it is an end of its own.
fn find(values: &ProfileValues, id: &str) -> Option<Exit> {
    let workflow = Workflow::from_json(values.workflow.as_ref()?).ok()?;
    let mut exits = workflow.exits.into_iter();
    exits.find(|exit| exit.id == id && of(exit).is_some())
}

/// Whether the workflow of `values` has the exit `id` as an end of its own.
pub(crate) fn is_in(values: &ProfileValues, id: &str) -> bool {
    find(values, id).is_some()
}

/// The key pressed as `keys` of those the workflow of `values` has for `end`, one of
/// the lists or its own, as it is written there: a release and a hold time go by the
/// main key. None where `keys` are none of them.
pub(crate) fn pressed(values: &ProfileValues, end: &EndChoice, keys: &str) -> Option<String> {
    let workflow = Workflow::from_json(values.workflow.as_ref()?).ok()?;
    let noted = super::noted_origins(&workflow).unwrap_or_default();
    let its = workflow.triggers().filter(|key| {
        let origin = noted.get(&key.id).cloned().or_else(|| of(key));
        origin == Some(Origin::Ends(end.clone())) && is_key(*key, keys)
    });
    let exactly = |key: &Trigger| key.keys.is_some_and(|own| same_press(own, keys));
    its.max_by_key(exactly)?.keys.map(str::to_string)
}

/// Whether `key` is the one pressed as `keys`.
fn is_key(key: Trigger, keys: &str) -> bool {
    let same = |own| same_press(own, keys) || key.on != On::Press && same_key(own, keys);
    key.keys.is_some_and(same)
}

/// Whether the exit `id` of the workflow of `values` is the end of its own a
/// recording ended by on `keys`: one of its keys is that press, or, on others
/// since, it still does what that end did (`taken`). Every workflow counts its
/// exits alike, a copy takes them all and the number of one that is gone is given
/// again, so the number alone says nothing.
pub(crate) fn is(values: &ProfileValues, id: &str, keys: &str, taken: Option<&TakenExit>) -> bool {
    // None is named where any other key ends it, as the entry says it then.
    let first = key_of(values, id).unwrap_or_default();
    let its = pressed(values, &EndChoice::OfBox(id.to_string()), keys);
    let on = same_press(&first, keys) || its.is_some();
    find(values, id).is_some_and(|exit| on || taken.is_some_and(|taken| taken.is(&exit)))
}

/// Whether the exit `id` is the same end of its own in the workflows of `a` and
/// `b`: at the same event of the same press, of several keys in `a` of `keys`, the
/// one pressed (any, where that is none of them). Every workflow counts its exits
/// alike and a copy takes them all, so the number alone says nothing.
pub(crate) fn is_same_in(a: &ProfileValues, b: &ProfileValues, id: &str, keys: &str) -> bool {
    let (Some(mut a), Some(b)) = (find(a, id), find(b, id)) else {
        return false;
    };
    a.keep_keys(|key| is_key(key, keys));
    same_event(&a, &b)
}

/// The key the exit `id` of the workflow of `values` ends a recording by,
/// where it is an end of its own. None is known where any other key does.
pub(crate) fn key_of(values: &ProfileValues, id: &str) -> Option<String> {
    let exit = find(values, id)?;
    let keys = exit.triggers().next()?.keys?.trim();
    (keys != OTHER_KEY).then(|| keys.to_string())
}

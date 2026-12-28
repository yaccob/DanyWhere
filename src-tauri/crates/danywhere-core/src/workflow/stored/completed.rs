//! Where a stored workflow becomes the one that is used as it is read, and
//! what the lists make with it, its circles numbered
//! ([`crate::workflow::numbers`]).

use serde_json::Value;

use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::KeyboardImplementation;
use crate::workflow::complete::{self, whole};
use crate::workflow::from_lists::{from_lists, Made};
use crate::workflow::model::{Stored, Workflow};
use crate::workflow::numbers;

/// `stored` as the page, the checks and the picture have it: complete
/// ([`complete`]), one of an older file too; where the coordinator decides,
/// one stored complete as it was before ([`whole`]). The file keeps it as it
/// was until a person changes it; one that can't run stays as it is.
pub(super) fn completed(stored: Value) -> Value {
    if complete::switched_on() == stored.get(complete::COMPLETE).is_some() {
        return stored;
    }
    match Stored::read(&stored) {
        Stored::Known(workflow) => whole(&workflow).to_json(),
        _ => stored,
    }
}

/// What the lists of `values` make ([`from_lists`]), complete; the factory's
/// workflow numbered as its picture is read.
pub(super) fn lists_make(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Made {
    lists_make_after(values, hold_ms, platform, library, None)
}

/// [`lists_make`] where the lists make another workflow than `was`, or that
/// one again: its circles keep their numbers but in the factory's.
pub(super) fn lists_make_after(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    was: Option<&Workflow>,
) -> Made {
    let made = from_lists(values, hold_ms, platform, library);
    let workflow = whole(&made.workflow);
    let workflow = if numbers::is_factory(&made.workflow, platform, library) {
        numbers::in_reading_order(&workflow, platform, library)
    } else if let Some(was) = was {
        let was = whole(was);
        let mut workflow = numbers::numbered_like(&workflow, &was);
        numbers::drawn::keep_seen(&was, &mut workflow);
        workflow
    } else {
        workflow
    };
    Made { workflow, ..made }
}

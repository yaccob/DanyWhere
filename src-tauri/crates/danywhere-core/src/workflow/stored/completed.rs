//! Where a stored workflow becomes the one that is used as it is read, and
//! what the lists make with it.

use serde_json::Value;

use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::KeyboardImplementation;
use crate::workflow::complete::{self, is_marked, whole};
use crate::workflow::from_lists::{from_lists, Made};
use crate::workflow::model::Stored;

/// `stored` as the page, the checks and the picture have it: complete
/// ([`complete`]), one of an older file too; where the coordinator decides,
/// one stored complete as it was before ([`whole`]). The file keeps it as it
/// was until a person changes it; one that can't run stays as it is.
pub(super) fn completed(stored: Value) -> Value {
    if !complete::switched_on() && stored.get(complete::COMPLETE).is_none() {
        return stored;
    }
    match Stored::read(&stored) {
        Stored::Known(workflow) if is_marked(&workflow) != complete::switched_on() => whole(&workflow).to_json(),
        _ => stored,
    }
}

/// What the lists of `values` make ([`from_lists`]), complete.
pub(super) fn lists_make(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Made {
    let made = from_lists(values, hold_ms, platform, library);
    Made {
        workflow: whole(&made.workflow),
        ..made
    }
}

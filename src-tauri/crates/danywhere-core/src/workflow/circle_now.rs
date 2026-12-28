//! The circle without a recording the workflow whose keys apply is in now,
//! for the windows, the overlay and the tray: rest, or another a key led
//! to. While a recording runs it stays the one the recording came from,
//! which Escape leads back to; the dictation's own phase says that one runs.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::kept::Kept;
use super::model::REST;

/// The circle without a recording the workflow whose keys apply is in.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct WorkflowCircleNow {
    /// Whose keys apply: `default`, or a profile's id.
    pub layer: String,
    /// The circle's number in that layer's workflow; 0 is rest.
    pub circle: u32,
    /// The name a person gave it ([`super::Workflow::circle_name`]).
    pub name: Option<String>,
}

impl WorkflowCircleNow {
    /// Circle `circle` of `kept`, the workflow of `layer`; rest where it only
    /// waits for a release on the way there ([`Kept::only_waits`]).
    pub fn of(layer: &str, kept: &Kept, circle: u32) -> Self {
        if kept.only_waits(circle) {
            return Self::at_rest(layer);
        }
        Self {
            layer: layer.to_string(),
            circle,
            name: kept.made.workflow.circle_name(circle).map(str::to_string),
        }
    }

    /// Rest of the workflow of `layer`.
    pub fn at_rest(layer: &str) -> Self {
        Self {
            layer: layer.to_string(),
            circle: REST,
            name: None,
        }
    }
}

/// Why the circle is another one now.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum CircleChange {
    /// A key led from one circle without a recording to another.
    Switched,
    /// A dictation ended in another circle than the one it came from.
    Dictation,
    /// Another workflow applies: another profile's (the application in
    /// front, or the one in use), or the same layer's after a change.
    Workflow,
    /// It was brought back to rest from the window or the tray.
    ToRest,
}

impl CircleChange {
    /// Why `now` applies after `before`, `None` where nothing changed or it
    /// is the first told and rest: `why` is the coordinator's word on the
    /// last circle a key, a dictation or the way back to rest led to, which
    /// counts while the same layer applies.
    pub fn between(
        before: Option<&WorkflowCircleNow>,
        now: &WorkflowCircleNow,
        why: Option<CircleChange>,
    ) -> Option<Self> {
        match before {
            Some(before) if before == now => None,
            None if now.circle == REST => None,
            Some(before) if before.layer == now.layer && before.circle != now.circle => {
                Some(why.unwrap_or(Self::Workflow))
            }
            _ => Some(Self::Workflow),
        }
    }
}

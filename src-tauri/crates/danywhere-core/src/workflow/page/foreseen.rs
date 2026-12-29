//! What a change of a workflow would leave, before it is made: the page says
//! it beside the button that makes it, so nobody finds out afterwards. The
//! change is made to a copy by [`edit`](super::edit) itself, so what goes along
//! is what is told once it went in ([`Told`]), and what the copy's picture
//! shows and warns of is what the page would show then ([`Drawing`]).

use std::collections::BTreeSet;

use serde::Serialize;
use serde_json::Value;
use specta::Type;

use super::left_picture::touched;
use crate::append_text::KeyPlatform;
use crate::profile_layers::Scope;
use crate::settings::AppSettings;
use crate::workflow::diagram::{WorkflowMoves, WorkflowState};
use crate::workflow::edit::{Edit, Told};
use crate::workflow::keys::same_key;
use crate::workflow::stored;
use crate::workflow::view::Drawing;

/// What a change would leave.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct WorkflowForeseen {
    /// What would be told of it: what goes along.
    pub told: Told,
    /// Of the exits it takes away those whose box stays: a key that is down is
    /// let go of, and each release is drawn, also where nothing waits for it.
    pub stays: Vec<String>,
    /// The states in which a recording would run that no key ends with its
    /// text any more, though one does now, or that aren't there yet.
    pub without_end: Vec<StateForeseen>,
}

/// A state of the picture as it would be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct StateForeseen {
    pub circle: u32,
    /// The number it would be called by, where that isn't its circle's
    /// (`WorkflowState::number`).
    pub number: Option<u32>,
}

/// What [`edit`](super::edit) would leave of `scope`'s workflow, or the code
/// it is refused with; nothing is changed. `wayland` and `by_rules` as for
/// `view::view_by`.
pub fn foreseen(
    settings: &AppSettings,
    scope: &Scope,
    edit: &Value,
    platform: KeyPlatform,
    wayland: bool,
    by_rules: bool,
) -> Result<WorkflowForeseen, String> {
    let mut next = settings.clone();
    let told = super::edit(&mut next, scope, edit, platform)?.told;
    // As every write to the settings' file does.
    stored::settle(&mut next, platform, None);
    let drawn = |settings: &AppSettings| Drawing::of(settings, scope, platform, wayland, by_rules);
    let (was, is) = drawn(settings).zip(drawn(&next)).ok_or("layer-not-found")?;
    let edit: Edit =
        serde_json::from_value(edit.clone()).map_err(|error| format!("unreadable:{error}"))?;
    Ok(WorkflowForeseen {
        told,
        stays: staying(&edit, &was, &is),
        without_end: losing_their_end(&was, &is),
    })
}

/// The exits `edit` names that `was` has and `is` hasn't, though `is` draws the
/// release of their key where they were.
fn staying(edit: &Edit, was: &Drawing, is: &Drawing) -> Vec<String> {
    let mut named = BTreeSet::new();
    touched(edit, &mut named);
    let there = |id: &str| is.made.workflow.exits.iter().any(|exit| exit.id == id);
    let drawn = |circle: u32, keys: &str| {
        is.diagram.transitions.iter().any(|way| {
            way.on == WorkflowMoves::Release
                && way.exit.is_none()
                && is.diagram.states[way.from as usize].circle == circle
                && same_key(&way.keys, keys)
        })
    };
    let releases = was.diagram.transitions.iter();
    let releases = releases.filter(|way| way.on == WorkflowMoves::Release);
    let staying: BTreeSet<&String> = releases
        .filter_map(|way| Some((way, way.exit.as_ref()?)))
        .filter(|(way, id)| {
            let circle = was.diagram.states[way.from as usize].circle;
            named.contains(id.as_str()) && !there(id) && drawn(circle, &way.keys)
        })
        .map(|(_, id)| id)
        .collect();
    staying.into_iter().cloned().collect()
}

/// The states of `is` the page would warn of, for a recording no key ends, and
/// doesn't warn of in `was`: one is the same with the same keys down, or, where
/// `was` has none like it, as another state of its circle.
fn losing_their_end(was: &Drawing, is: &Drawing) -> Vec<StateForeseen> {
    let had = was.without_end();
    let is_known = |state: &WorkflowState| {
        let states = was.diagram.states.iter().zip(0u32..);
        let of_circle: Vec<_> = states
            .filter(|(one, _)| one.circle == state.circle)
            .collect();
        let alike = |one: &WorkflowState| one.held == state.held;
        let exact = of_circle.iter().any(|(one, _)| alike(one));
        of_circle
            .iter()
            .filter(|(one, _)| !exact || alike(one))
            .any(|(_, index)| had.iter().any(|end| end.state == *index))
    };
    let mut found: Vec<StateForeseen> = Vec::new();
    for end in is.without_end() {
        let state = &is.diagram.states[end.state as usize];
        let one = StateForeseen {
            circle: state.circle,
            number: state.number,
        };
        if !is_known(state) && !found.contains(&one) {
            found.push(one);
        }
    }
    found
}

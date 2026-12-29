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
use crate::workflow::edit::{key_of_box, Edit, Told};
use crate::workflow::keys::same_key;
use crate::workflow::mend::dead_in;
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
    /// The states those boxes lead to then, without anything they do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stays_to: Vec<StateForeseen>,
    /// The states in which a recording would run that no key ends with its
    /// text any more, though one does now, or that aren't there yet.
    pub without_end: Vec<StateForeseen>,
    /// The states no key would lead back to rest from any more, though one does
    /// now, or that aren't there yet: who comes there can't start a recording.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub without_rest: Vec<StateForeseen>,
    /// The states other boxes lead other keys to as well, in which a box's
    /// other key would get a release or a hold time of its own beside theirs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared: Vec<SharedState>,
    /// How many boxes of other keys would hand on a box's other key to the app
    /// in front in place of the one it has.
    #[serde(default, skip_serializing_if = "is_none")]
    pub handing_on: u32,
    /// The hold time or the release whose other key is asked about belongs to
    /// as many presses, so it is changed at one of those; 0 where it isn't so.
    #[serde(default, skip_serializing_if = "is_none")]
    pub pressed_at: u32,
}

fn is_none(count: &u32) -> bool {
    *count == 0
}

/// A state of the picture as it is, which other boxes lead to as well.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct SharedState {
    pub state: StateForeseen,
    /// How many others there are.
    pub others: u32,
}

/// The keys one of which stands for any where a box's other key is asked about
/// without one ([`foreseen`]).
const ANY: [&str; 6] = [
    "f13",
    "f14",
    "ctrl+alt+shift+f9",
    "ctrl+alt+shift+f10",
    "ctrl+alt+shift+f11",
    "ctrl+alt+shift+f12",
];

/// A state of the picture as it would be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct StateForeseen {
    pub circle: u32,
    /// The number it would be called by, where that isn't its circle's
    /// (`WorkflowState::number`).
    pub number: Option<u32>,
}

/// What [`edit`](super::edit) would leave of `scope`'s workflow, or the code
/// it is refused with; nothing is changed. A box's other key that is left out
/// (`"keys": ""`) stands for any that no box is on: the page asks before the
/// person chooses one. `wayland` and `by_rules` as for `view::view_by`.
pub fn foreseen(
    settings: &AppSettings,
    scope: &Scope,
    edit: &Value,
    platform: KeyPlatform,
    wayland: bool,
    by_rules: bool,
) -> Result<WorkflowForeseen, String> {
    let drawn = |settings: &AppSettings| Drawing::of(settings, scope, platform, wayland, by_rules);
    let was = drawn(settings).ok_or("layer-not-found")?;
    let mut next = settings.clone();
    let mut asked = edit.clone();
    let told = if is_open(edit) {
        let on = |key: &str| {
            let exits = was.made.workflow.exits.iter();
            exits
                .filter_map(|exit| exit.keys.as_deref())
                .any(|keys| same_key(keys, key))
        };
        let mut told = Err("no-key".to_string());
        for key in ANY.into_iter().filter(|key| !on(key)) {
            next = settings.clone();
            asked["keys"] = key.into();
            told = super::edit(&mut next, scope, &asked, platform);
            if told.is_ok() {
                break;
            }
        }
        let code = told.as_ref().err();
        if let Some(pressed_at) = code.and_then(|code| key_of_box::several_presses(code)) {
            return Ok(WorkflowForeseen {
                told: Told::Unchanged,
                stays: Vec::new(),
                stays_to: Vec::new(),
                without_end: Vec::new(),
                without_rest: Vec::new(),
                shared: Vec::new(),
                handing_on: 0,
                pressed_at,
            });
        }
        told?.told
    } else {
        super::edit(&mut next, scope, edit, platform)?.told
    };
    // As every write to the settings' file does.
    stored::settle(&mut next, platform, None);
    let is = drawn(&next).ok_or("layer-not-found")?;
    let edit: Edit =
        serde_json::from_value(asked).map_err(|error| format!("unreadable:{error}"))?;
    let (shared, handing_on) = beside(&edit, &was)?;
    let (stays, stays_to) = staying(&edit, &was, &is);
    Ok(WorkflowForeseen {
        told,
        stays,
        stays_to,
        without_end: losing_their_end(&was, &is),
        without_rest: newly((&was, &dead_in(&was)), (&is, &dead_in(&is))),
        shared,
        handing_on,
        pressed_at: 0,
    })
}

/// Whether `edit` asks for a box's other key and leaves out which.
fn is_open(edit: &Value) -> bool {
    edit["op"] == "change_key" && edit["keys"] == ""
}

/// The states of `was` in which the other key `edit` gives a box would be let
/// go of beside others, called as they are drawn, and how many boxes of other
/// keys would hand it on.
fn beside(edit: &Edit, was: &Drawing) -> Result<(Vec<SharedState>, u32), String> {
    let Edit::ChangeKey { exits, keys } = edit else {
        return Ok((Vec::new(), 0));
    };
    let mut changed = was.made.workflow.clone();
    let along = key_of_box::change(&mut changed, exits, keys);
    let named = |circle: u32| {
        let mut drawn = was.diagram.states.iter();
        let state = drawn.find(|state| state.circle == circle);
        let number = state.and_then(|state| state.number);
        StateForeseen { circle, number }
    };
    let along = along.map_err(|refused| refused.code)?;
    let count = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
    let of = |one: key_of_box::Shared| SharedState {
        state: named(one.circle),
        others: count(one.others),
    };
    let shared = along.shared.into_iter().map(of).collect();
    Ok((shared, count(along.handing_on.len())))
}

/// The exits `edit` names that `was` has and `is` hasn't, though `is` draws the
/// release of their key where they were, and the states that leads to.
fn staying(edit: &Edit, was: &Drawing, is: &Drawing) -> (Vec<String>, Vec<StateForeseen>) {
    let mut named = BTreeSet::new();
    touched(edit, &mut named);
    let there = |id: &str| is.made.workflow.exits.iter().any(|exit| exit.id == id);
    let mut leads: Vec<StateForeseen> = Vec::new();
    let mut drawn = |circle: u32, keys: &str| {
        let ways = is.diagram.transitions.iter().filter(|way| {
            way.on == WorkflowMoves::Release
                && way.exit.is_none()
                && is.diagram.states[way.from as usize].circle == circle
                && same_key(&way.keys, keys)
        });
        let before = ways.clone().count();
        for to in ways.filter_map(|way| way.to) {
            let state = &is.diagram.states[to as usize];
            let one = StateForeseen {
                circle: state.circle,
                number: state.number,
            };
            if !leads.contains(&one) {
                leads.push(one);
            }
        }
        before > 0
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
    (staying.into_iter().cloned().collect(), leads)
}

/// The states of `is` the page would warn of, for a recording no key ends, and
/// doesn't warn of in `was`.
fn losing_their_end(was: &Drawing, is: &Drawing) -> Vec<StateForeseen> {
    let of = |drawing: &Drawing| -> Vec<u32> {
        let ends = drawing.without_end().into_iter();
        ends.map(|end| end.state).collect()
    };
    newly((was, &of(was)), (is, &of(is)))
}

/// The states `has` of `is`, by their indices, that aren't among the states
/// `had` of `was`: one is the same with the same keys down, or, where `was` has
/// none like it, as another state of its circle.
fn newly((was, had): (&Drawing, &[u32]), (is, has): (&Drawing, &[u32])) -> Vec<StateForeseen> {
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
            .any(|(_, index)| had.contains(index))
    };
    let mut found: Vec<StateForeseen> = Vec::new();
    for &index in has {
        let state = &is.diagram.states[index as usize];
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

//! Where a way back to rest can be added that a state of the drawing lacks
//! ([`super::dead_ends`]): in the state itself, or, where nothing there leads
//! to rest, in one it leads on to. So the page asks for an exit only where the
//! form takes one.
//!
//! Nothing is judged here: each way the form of a new exit offers to rest is
//! tried on a copy of the settings by the page's own change ([`page::edit`]),
//! and a state counts where the change is taken and leads it back. Tried are
//! the release of a key that is down there alone, by what
//! [`keys_at`] says, and, where none is, a key tapped: its press and its
//! release. Where a recording runs, each ends it as the form proposes.

use std::collections::{HashSet, VecDeque};

use serde::Serialize;
use serde_json::{json, Value};
use specta::Type;

use super::dead_ends::no_way_to_rest;
use super::diagram::{WorkflowDiagram, WorkflowState};
use super::keys::same_key;
use super::keys_at::{keys_at, KeysAt, StatePhase};
use super::model::{On, Workflow, REST};
use super::page;
use super::view::Drawing;
use crate::append_text::KeyPlatform;
use crate::profile_layers::Scope;
use crate::settings::AppSettings;

/// A state of the drawing no key leads back to rest from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct StateWithoutRest {
    /// Its index in the drawing.
    pub state: u32,
    /// The index of the state where an exit to rest can be added that leads
    /// it back: itself, else the nearest it leads to; none where the page
    /// can add none.
    pub mend: Option<u32>,
}

/// Function keys to try, of which the first two the workflow doesn't name
/// are taken: what is asked is whether some key can lead to rest.
const TRIED: [&str; 6] = ["f9", "f8", "f7", "f6", "f10", "f4"];

/// The states of `drawing`, `scope`'s in `settings`, no key leads back to
/// rest from, each with where that can be mended.
pub(super) fn without_rest(
    settings: &AppSettings,
    scope: &Scope,
    platform: KeyPlatform,
    wayland: bool,
    drawing: &Drawing,
) -> Vec<StateWithoutRest> {
    let dead = dead_in(drawing);
    if dead.is_empty() {
        return Vec::new();
    }
    let (workflow, diagram) = (&drawing.made.workflow, &drawing.diagram);
    let keys = keys_at(workflow);
    let leads_back = |index: u32| {
        let state = &diagram.states[index as usize];
        let here = keys.iter().find(|keys| keys.circle == state.circle);
        here.is_some_and(|here| {
            ways_to_rest(workflow, here).iter().any(|way| {
                let mut tried = settings.clone();
                page::edit(&mut tried, scope, way, platform).is_ok()
                    && Drawing::of(&tried, scope, platform, wayland, drawing.by_rules)
                        .is_some_and(|after| !is_dead_in(state, &after))
            })
        })
    };
    let mendable: HashSet<u32> = dead.iter().copied().filter(|at| leads_back(*at)).collect();
    dead.iter()
        .map(|&state| StateWithoutRest {
            state,
            mend: nearest(diagram, state, &mendable),
        })
        .collect()
}

/// The states of `drawing` no key leads back to rest from.
pub(super) fn dead_in(drawing: &Drawing) -> Vec<u32> {
    no_way_to_rest(
        &drawing.made.workflow,
        &drawing.diagram,
        drawing.keys_unheard.is_none().then_some(&drawing.heard),
        &drawing.unreached.states,
    )
}

/// Whether `state` is one without a way to rest in `after`, where it has to
/// be drawn still.
fn is_dead_in(state: &WorkflowState, after: &Drawing) -> bool {
    // A key the added exit waits for is named there only since.
    let same = |other: &WorkflowState| {
        other.circle == state.circle && state.held.iter().all(|key| other.held.contains(key))
    };
    !after.diagram.states.iter().any(same)
        || dead_in(after)
            .iter()
            .any(|index| same(&after.diagram.states[*index as usize]))
}

/// The state of `among` that is reached from `from` by the fewest ways, `from`
/// itself first.
fn nearest(diagram: &WorkflowDiagram, from: u32, among: &HashSet<u32>) -> Option<u32> {
    let mut known = HashSet::from([from]);
    let mut todo = VecDeque::from([from]);
    while let Some(at) = todo.pop_front() {
        if among.contains(&at) {
            return Some(at);
        }
        let ways = diagram.transitions.iter().filter(|way| way.from == at);
        todo.extend(ways.filter_map(|way| way.to).filter(|to| known.insert(*to)));
    }
    None
}

/// The changes that add an exit to rest at `here`, as the form hands them
/// over.
fn ways_to_rest(workflow: &Workflow, here: &KeysAt) -> Vec<Value> {
    let circle = json!({ "circle": here.circle });
    let rest = json!({ "circle": REST });
    let actions: &[&str] = match here.phase {
        StatePhase::Idle => &[],
        StatePhase::Secret => &["discard_recording"],
        StatePhase::Text => &["stop_recording", "recognize", "history", "insert"],
        StatePhase::Instruction => &[
            "stop_recording",
            "recognize",
            "post_process_with_instruction",
            "history",
            "insert",
        ],
    };
    let steps: Vec<Value> = actions.iter().map(|step| json!({ "do": step })).collect();
    let add = |from: &Value, on: &str, keys: &str, to: &Value, steps: &[Value]| {
        json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
            "steps": steps, "like": null })
    };
    let surely: Vec<&str> = here
        .down
        .iter()
        .filter(|key| key.always)
        .map(|key| key.keys.as_str())
        .collect();
    let alone = |keys: &str| surely.iter().all(|other| same_key(other, keys));
    let mut ways: Vec<Value> = here
        .down
        .iter()
        .filter(|key| alone(&key.keys))
        .map(|key| add(&circle, "release", &key.keys, &rest, &steps))
        .collect();
    if surely.is_empty() {
        let named = |key: &&&str| {
            let mut keys = workflow
                .exits
                .iter()
                .filter_map(|exit| exit.keys.as_deref());
            keys.any(|keys| same_key(keys, key))
        };
        let free = TRIED.iter().filter(|key| !named(key)).take(2).copied();
        // On Linux a recording hears the keys of rest alone.
        let starts = workflow
            .exits_from(REST)
            .filter(|exit| exit.on == On::Press);
        let starts = starts.filter_map(|exit| exit.keys.as_deref()).take(3);
        let down = json!({ "new": 1 });
        ways.extend(free.chain(starts).map(|keys| {
            json!({ "op": "several", "edits": [
                add(&circle, "press", keys, &down, &steps),
                add(&down, "release", keys, &rest, &[]),
            ] })
        }));
    }
    ways
}

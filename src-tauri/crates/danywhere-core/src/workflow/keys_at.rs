//! What the page "Workflow" may take for granted in each state of a
//! workflow: which keys are down there, whether on every way there or only
//! on some, which of them nobody can press there, and whether rest can be
//! reached from there. The form of a new exit and the drawing read it, so
//! neither works out by itself what is down.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::diagram::main_key;
use super::evaluator::Evaluator;
use super::keys::same_key;
use super::model::{Exit, On, Workflow, OTHER_KEY, REST};
use super::rules::Recording;
use super::walk::Walk;
use crate::key_sides::identical_press;

/// What records in a state.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum StatePhase {
    /// Nothing.
    Idle,
    /// The microphone, and nothing shows it yet.
    Secret,
    /// The text.
    Text,
    /// The spoken instruction.
    Instruction,
}

/// One state, rest among them, with the keys down in it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct KeysAt {
    /// The state's number in the workflow; 0 is rest.
    pub circle: u32,
    pub phase: StatePhase,
    /// The keys that are down there on some way at least, in the order the
    /// exits name them; empty where none can be.
    pub down: Vec<KeyDownAt>,
    /// Whether some row of steps leads from there to rest, however the state
    /// was come to.
    pub leads_to_rest: bool,
}

/// A key that can be down in a state.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct KeyDownAt {
    /// The combination as the exit writes it whose press put it down.
    pub keys: String,
    /// The main key of `keys`: the key that goes up.
    pub main_key: String,
    /// Whether it is down on every way there, as the state is come to; else
    /// only on some. Where no exit waits for its release it may go up later.
    pub always: bool,
    /// Whether its hold time has passed already on every way there on which
    /// it is down: it can't be held a second time.
    pub held: bool,
    /// Whether anybody can press its main key there: not where it is down as
    /// long as the state lasts, by this combination or by others.
    pub pressable: bool,
}

/// How often a key was found down in a state.
#[derive(Default)]
struct Found {
    down: usize,
    /// Of `down`, how often as the state is come to.
    arrived: usize,
    /// Of `down`, how often its hold time had passed.
    passed: usize,
}

impl From<Recording> for StatePhase {
    fn from(recording: Recording) -> Self {
        match recording {
            Recording::None => Self::Idle,
            Recording::Secret => Self::Secret,
            Recording::Text => Self::Text,
            Recording::Instruction => Self::Instruction,
        }
    }
}

/// Every state of `workflow`, rest first, with the keys down in it. One whose
/// release has no exit there yet is down there all the same (`always`), so
/// that its release is what the page proposes next; but it can go up without
/// an exit, and then be pressed again (`pressable`).
pub fn keys_at(workflow: &Workflow) -> Vec<KeysAt> {
    let evaluator = Evaluator::of(workflow);
    let walk = Walk::of(workflow);
    let mut stuck = without_way_to_rest(workflow, |_| true);
    for (at, state) in walk.states.iter().enumerate() {
        if walk.reaching.contains(&at) {
            continue;
        }
        stuck.insert(state.circle);
    }
    let mut states: Vec<KeysAt> = workflow
        .circle_numbers()
        .into_iter()
        .map(|circle| KeysAt {
            circle,
            phase: evaluator.records(circle),
            down: Vec::new(),
            leads_to_rest: !stuck.contains(&circle),
        })
        .collect();

    let pressed = pressed_keys(workflow);
    let mut downs: Vec<Vec<Option<KeyDownAt>>> = states.iter().map(|_| Vec::new()).collect();
    for down in &mut downs {
        down.resize(pressed.len(), None);
    }
    for (keys, walk) in walks(workflow) {
        // How often each state is found, and how often as it is come to.
        let mut times: HashMap<u32, (usize, usize)> = HashMap::new();
        let mut found: HashMap<(u32, usize), Found> = HashMap::new();
        let come_to = walk.come_to();
        for (at, state) in walk.states.iter().enumerate() {
            if walk.passed.contains(&at) {
                continue;
            }
            let arrived = usize::from(come_to.contains(&at));
            let times = times.entry(state.circle).or_default();
            times.0 += 1;
            times.1 += arrived;
            for (name, passed) in &state.held {
                if !same_key(name, keys) {
                    continue;
                }
                if let Some(at) = pressed.iter().position(|keys| identical_press(keys, name)) {
                    let found = found.entry((state.circle, at)).or_default();
                    found.down += 1;
                    found.arrived += arrived;
                    found.passed += usize::from(*passed);
                }
            }
        }
        for (state, downs) in states.iter().zip(&mut downs) {
            let (times, arrivals) = times.get(&state.circle).copied().unwrap_or_default();
            let here = |at: usize| found.get(&(state.circle, at));
            let together: usize = (0..pressed.len())
                .filter_map(here)
                .map(|found| found.down)
                .sum();
            for (at, keys) in pressed.iter().enumerate() {
                if let Some(found) = here(at) {
                    downs[at] = Some(KeyDownAt {
                        keys: keys.to_string(),
                        main_key: main_key(keys),
                        always: found.arrived == arrivals,
                        held: found.passed == found.down,
                        pressable: together < times,
                    });
                }
            }
        }
    }
    for (state, down) in states.iter_mut().zip(downs) {
        state.down = down.into_iter().flatten().collect();
    }
    states
}

/// One walk for each main key the exits press, by the first combination
/// that presses it: with all of them in one, the states would double with
/// every key.
pub(super) fn walks(workflow: &Workflow) -> Vec<(&str, Walk)> {
    let mut walks: Vec<(&str, Walk)> = Vec::new();
    for keys in pressed_keys(workflow) {
        if !walks.iter().any(|(done, _)| same_key(done, keys)) {
            walks.push((keys, Walk::of_key(workflow, keys)));
        }
    }
    walks
}

/// The combinations the exits press, each once, as they write them.
fn pressed_keys(workflow: &Workflow) -> Vec<&str> {
    let mut pressed: Vec<&str> = Vec::new();
    for exit in workflow.exits.iter().filter(|exit| exit.on == On::Press) {
        let Some(keys) = exit.keys.as_deref().map(str::trim) else {
            continue;
        };
        if keys != OTHER_KEY && !pressed.iter().any(|known| identical_press(known, keys)) {
            pressed.push(keys);
        }
    }
    pressed
}

/// The states no row of exits that count leads to rest from, whatever keys
/// are down: the one answer for a state nothing leads to, where no walk
/// comes.
pub(super) fn without_way_to_rest(
    workflow: &Workflow,
    counts: impl Fn(&Exit) -> bool,
) -> HashSet<u32> {
    let mut stuck: HashSet<u32> = workflow.circle_numbers().into_iter().collect();
    let mut todo = vec![REST];
    stuck.remove(&REST);
    while let Some(circle) = todo.pop() {
        let into = workflow.exits.iter().filter(|exit| exit.to == circle);
        for exit in into.filter(|exit| counts(exit)) {
            if stuck.remove(&exit.from) {
                todo.push(exit.from);
            }
        }
    }
    stuck
}

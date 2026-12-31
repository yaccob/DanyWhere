//! What the page "Workflow" may take for granted in each state it draws: which
//! keys are down there, whether on every way there or only on some, and which
//! of them nobody can press there. The form of a new exit and the hints read
//! it, so neither works out by itself what is down.

use std::cmp::Reverse;
use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::checks::{phase_after, Phase};
use super::diagram::{diagram, main_key, WorkflowDiagram, WorkflowState};
use super::keys::same_key;
use super::model::{Exit, On, Trigger, Workflow, OTHER_KEY, REST};
use super::rules::Recording;
use super::walk::{Walk, WalkState};
use crate::key_sides::identical_press;

/// What records in a state.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, Type)]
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

/// One state as the picture draws it, rest among them, with the keys down in
/// it. A state of the workflow drawn more than once is one of these for each.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct KeysAt {
    /// The state's number in the workflow; 0 is rest.
    pub circle: u32,
    /// The number the picture calls it by, where that is another one
    /// (`WorkflowState::number`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    /// The keys that are down there on some way at least, in the order the
    /// exits name them; empty where none can be.
    pub down: Vec<KeyDownAt>,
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

impl From<Phase> for StatePhase {
    fn from(phase: Phase) -> Self {
        Recording::from(phase).into()
    }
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

impl From<StatePhase> for Recording {
    fn from(phase: StatePhase) -> Self {
        match phase {
            StatePhase::Idle => Self::None,
            StatePhase::Secret => Self::Secret,
            StatePhase::Text => Self::Text,
            StatePhase::Instruction => Self::Instruction,
        }
    }
}

/// Every state of `workflow` as it is drawn, rest first, with the keys down in
/// it. One whose release has no exit there yet is down there all the same
/// (`always`), so that its release is what the page proposes next; but it can
/// go up without an exit, and then be pressed again (`pressable`).
pub fn keys_at(workflow: &Workflow) -> Vec<KeysAt> {
    let picture = Picture::of(workflow);
    let pressed = pressed_keys(workflow);
    let mut downs: Vec<Vec<Option<KeyDownAt>>> =
        vec![vec![None; pressed.len()]; picture.states.len()];
    for (keys, walk) in walks(workflow) {
        // How often each state is found, and how often as it is come to.
        let mut times: HashMap<usize, (usize, usize)> = HashMap::new();
        let mut found: HashMap<(usize, usize), Found> = HashMap::new();
        for ((state, drawn), arrived) in picture.followed(&walk, keys) {
            let arrived = usize::from(arrived);
            let times = times.entry(drawn).or_default();
            times.0 += 1;
            times.1 += arrived;
            for (name, passed) in &walk.states[state].held {
                if !same_key(name, keys) {
                    continue;
                }
                if let Some(at) = pressed.iter().position(|keys| identical_press(keys, name)) {
                    let found = found.entry((drawn, at)).or_default();
                    found.down += 1;
                    found.arrived += arrived;
                    found.passed += usize::from(*passed);
                }
            }
        }
        for (&(drawn, at), here) in &found {
            let (times, arrivals) = times[&drawn];
            let together = found.iter().filter(|((of, _), _)| *of == drawn);
            let together: usize = together.map(|(_, found)| found.down).sum();
            downs[drawn][at] = Some(KeyDownAt {
                keys: pressed[at].to_string(),
                main_key: main_key(pressed[at]),
                always: here.arrived == arrivals,
                held: here.passed == here.down,
                pressable: together < times,
            });
        }
    }
    let mut states: Vec<KeysAt> = picture
        .states
        .iter()
        .zip(downs)
        .map(|(state, down)| KeysAt {
            circle: state.circle,
            number: state.number,
            down: down.into_iter().flatten().collect(),
        })
        .collect();
    let circles = workflow.circle_numbers();
    states.sort_by_key(|state| circles.iter().position(|circle| *circle == state.circle));
    states
}

/// The picture of a workflow, as a walk through the workflow is followed in it.
struct Picture<'w> {
    /// Every key of its exits, by which the walk counts.
    exits: Vec<Trigger<'w>>,
    /// Its states, rest first, and those it leaves out: the circles only a
    /// command leads to.
    states: Vec<WorkflowState>,
    /// The state each exit leads to, by the one it leaves and its id.
    leads: HashMap<(usize, String), usize>,
}

impl<'w> Picture<'w> {
    fn of(workflow: &'w Workflow) -> Self {
        let WorkflowDiagram {
            mut states,
            transitions,
        } = diagram(workflow);
        for circle in workflow.circle_numbers() {
            if !states.iter().any(|state| state.circle == circle) {
                states.push(WorkflowState {
                    circle,
                    phase: StatePhase::Idle,
                    number: None,
                    held: Vec::new(),
                    main_keys: Vec::new(),
                    one_of: Vec::new(),
                });
            }
        }
        let leads = transitions.into_iter().filter_map(|way| {
            let to = way.to.map_or(0, |to| to as usize);
            Some(((way.from as usize, way.exit?), to))
        });
        Self {
            exits: workflow.triggers().collect(),
            leads: leads.collect(),
            states,
        }
    }

    /// Every state of `walk` in each drawn one a way leads to it in, with whether
    /// `keys` are there as one comes to that state: at rest as it begins, and
    /// where an exit leads. A key that goes up where no exit waits for it doesn't
    /// count, and what leaves the key, the state and the recording as they are is
    /// no other way there. A way that leads to rest with a key down ends there, as
    /// in the picture, where every key is up at rest.
    fn followed(&self, walk: &Walk, keys: &str) -> HashMap<(usize, usize), bool> {
        let place = |(at, drawn): (usize, usize)| {
            let mut held = walk.states[at].held.iter();
            let key = held.find(|(name, _)| same_key(name, keys));
            let state = &self.states[drawn];
            (state.circle, state.phase, key)
        };
        let mut found = HashMap::from([((0, 0), true)]);
        let mut queue = VecDeque::from([(0, 0)]);
        while let Some(from) = queue.pop_front() {
            for (&to, by) in walk.edges[from.0].iter().zip(&walk.by[from.0]) {
                let after = by.map_or(from.1, |exit| {
                    self.after(from.1, &self.exits[exit], &walk.states[to])
                });
                let to = (to, after);
                let arrives = match place(from) == place(to) {
                    true => found[&from],
                    false => by.is_some(),
                };
                if found.get(&to).is_none_or(|known| arrives && !known) {
                    found.insert(to, arrives);
                    if to.0 == 0 || walk.states[to.0].circle != REST {
                        queue.push_back(to);
                    }
                }
            }
        }
        found
    }

    /// The drawn state `exit` leads to from `drawn`, with the keys of `to` down
    /// after it. What the picture doesn't draw, a command or an exit in a place
    /// no key brings, leads to the state that shows the same recording and no
    /// key that is up, before others the one it leaves, then the one that shows
    /// the most.
    fn after(&self, drawn: usize, exit: &Exit, to: &WalkState) -> usize {
        if let Some(to) = self.leads.get(&(drawn, exit.id.clone())) {
            return *to;
        }
        let phase = phase_after(exit, Recording::from(self.states[drawn].phase).into());
        let is_down = |keys: &String| to.keys().iter().any(|down| identical_press(down, keys));
        let states = self.states.iter().enumerate();
        let there = states.filter(|(_, state)| state.circle == exit.to);
        let nearest = there.min_by_key(|(at, state)| {
            let up = state.held.iter().filter(|keys| !is_down(keys)).count();
            let other = state.phase != StatePhase::from(phase);
            (other, up, *at != drawn, Reverse(state.held.len()))
        });
        nearest.map_or(drawn, |(at, _)| at)
    }
}

/// One walk for each main key the exits press, by the first combination
/// that presses it: with all of them in one, the states would double with
/// every key.
fn walks(workflow: &Workflow) -> Vec<(&str, Walk)> {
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
    for exit in workflow.triggers().filter(|exit| exit.on == On::Press) {
        let Some(keys) = exit.keys.map(str::trim) else {
            continue;
        };
        if keys != OTHER_KEY && !pressed.iter().any(|known| identical_press(known, keys)) {
            pressed.push(keys);
        }
    }
    pressed
}

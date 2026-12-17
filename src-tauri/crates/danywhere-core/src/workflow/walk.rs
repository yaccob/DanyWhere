//! Every way through a workflow from rest, with the keys each way holds
//! down, as the run goes it ([`super::run`]: the same comparisons of keys,
//! [`super::keys`]): which circles are reached with which keys down, which
//! releases and hold times can come, and which states reach rest again. The
//! checks and [`super::meaning`] read it.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use super::keys::{can_press, release_of, same_key, Up};
use super::model::{On, Workflow, OTHER_KEY, REST};

/// At most this many combinations down at once while the walk follows
/// the ways, and at most this many states: a person has ten fingers, and
/// a workflow a page made is far smaller.
const MOST_HELD: usize = 6;
const MOST_STATES: usize = 50_000;

/// A circle with the keys down in it, each with whether its hold time
/// passed already (it passes once per press).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct WalkState {
    pub circle: u32,
    pub held: BTreeSet<(String, bool)>,
}

impl WalkState {
    fn down(&self) -> impl Iterator<Item = &str> {
        self.held.iter().map(|(keys, _)| keys.as_str())
    }

    /// The keys down, by their names.
    pub fn keys(&self) -> Vec<&str> {
        self.down().collect()
    }

    /// The keys down whose hold time still runs.
    pub fn timing(&self) -> Vec<&str> {
        self.held
            .iter()
            .filter(|(_, passed)| !passed)
            .map(|(keys, _)| keys.as_str())
            .collect()
    }
}

/// Every state reached from rest, the ways between them, and what came up
/// on the way.
pub(super) struct Walk {
    pub states: Vec<WalkState>,
    pub edges: Vec<Vec<usize>>,
    /// The states from which rest is reached; a state with a way the caps
    /// cut off counts as reaching it, since that isn't known.
    pub reaching: HashSet<usize>,
    /// The release exits whose release can come.
    pub released: HashSet<String>,
    /// The time exits taken somewhere without their key's time running.
    pub time_without_key: BTreeSet<String>,
}

impl Walk {
    /// The walk through `workflow`.
    pub fn of(workflow: &Workflow) -> Self {
        let mut index: HashMap<WalkState, usize> = HashMap::new();
        let mut walk = Walk {
            states: Vec::new(),
            edges: Vec::new(),
            reaching: HashSet::new(),
            released: HashSet::new(),
            time_without_key: BTreeSet::new(),
        };
        let mut cut: HashSet<usize> = HashSet::new();
        let mut queue = VecDeque::new();
        let mut add = |state: WalkState, walk: &mut Walk, queue: &mut VecDeque<usize>| {
            if let Some(found) = index.get(&state) {
                return Some(*found);
            }
            if walk.states.len() >= MOST_STATES {
                return None;
            }
            let at = walk.states.len();
            index.insert(state.clone(), at);
            walk.states.push(state);
            walk.edges.push(Vec::new());
            queue.push_back(at);
            Some(at)
        };
        add(
            WalkState {
                circle: REST,
                held: BTreeSet::new(),
            },
            &mut walk,
            &mut queue,
        );
        while let Some(at) = queue.pop_front() {
            let state = walk.states[at].clone();
            let mut next: Vec<WalkState> = Vec::new();
            let to = |circle: u32, held: BTreeSet<(String, bool)>| WalkState { circle, held };
            for exit in workflow.exits_from(state.circle) {
                let keys = exit.keys.as_deref().unwrap_or_default();
                match exit.on {
                    On::Press if keys == OTHER_KEY => next.push(to(exit.to, state.held.clone())),
                    On::Press => {
                        if state.held.len() < MOST_HELD && can_press(state.down(), keys) {
                            let mut held = state.held.clone();
                            held.insert((keys.trim().to_string(), false));
                            next.push(to(exit.to, held));
                        }
                    }
                    On::Release => match release_of(state.down(), keys) {
                        Up::Held(index) => {
                            walk.released.insert(exit.id.clone());
                            let mut held = state.held.clone();
                            let gone = held.iter().nth(index).cloned();
                            if let Some(gone) = gone {
                                held.remove(&gone);
                            }
                            next.push(to(exit.to, held));
                        }
                        Up::Modifiers => {
                            walk.released.insert(exit.id.clone());
                            next.push(to(exit.to, state.held.clone()));
                        }
                        Up::Nothing => {}
                    },
                    On::Time => {
                        let timing = state
                            .held
                            .iter()
                            .find(|(down, passed)| !passed && same_key(down, keys))
                            .cloned();
                        match timing {
                            Some(down) if state.circle != REST => {
                                let mut held = state.held.clone();
                                held.remove(&down);
                                held.insert((down.0, true));
                                next.push(to(exit.to, held));
                            }
                            _ => {
                                walk.time_without_key.insert(exit.id.clone());
                            }
                        }
                    }
                    On::Command | On::Unknown(_) => next.push(to(exit.to, state.held.clone())),
                }
            }
            // A key goes up where no exit waits for it all the same.
            for down in &state.held {
                let waited_for = workflow.exits_from(state.circle).any(|exit| {
                    exit.on == On::Release
                        && exit
                            .keys
                            .as_deref()
                            .is_some_and(|keys| same_key(keys, &down.0))
                });
                if !waited_for {
                    let mut held = state.held.clone();
                    held.remove(down);
                    next.push(to(state.circle, held));
                }
            }
            for state in next {
                match add(state, &mut walk, &mut queue) {
                    Some(to) => walk.edges[at].push(to),
                    None => {
                        cut.insert(at);
                    }
                }
            }
        }
        // Backwards from rest.
        let mut into: Vec<Vec<usize>> = vec![Vec::new(); walk.states.len()];
        for (from, tos) in walk.edges.iter().enumerate() {
            for &to in tos {
                into[to].push(from);
            }
        }
        let mut reaching: HashSet<usize> = walk
            .states
            .iter()
            .enumerate()
            .filter(|(at, state)| state.circle == REST || cut.contains(at))
            .map(|(at, _)| at)
            .collect();
        let mut back: VecDeque<usize> = reaching.iter().copied().collect();
        while let Some(at) = back.pop_front() {
            for &from in &into[at] {
                if reaching.insert(from) {
                    back.push_back(from);
                }
            }
        }
        walk.reaching = reaching;
        walk
    }
}

//! Every way through a workflow from rest, with the keys each way holds
//! down, as the run goes it ([`super::run`]: the same comparisons of keys,
//! [`super::keys`]): which circles are reached with which keys down, which
//! releases and hold times can come, and which states reach rest again. The
//! checks and [`super::meaning`] read it.
//!
//! A key that is down and that nothing waits for any more is left out of a
//! state ([`Ways::forgotten`]). Kept, every key once pressed could be down
//! or up at rest, whichever others are, and the states doubled with every
//! key. Leaving it out loses nothing: such a key may go up at any moment,
//! and all it does while it is down is not to go down a second time.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use super::keys::{release_of_keys, Keys, Up};
use super::model::{Exit, On, Workflow, OTHER_KEY, REST};

/// At most this many combinations down at once while the walk follows
/// the ways, and at most this many states: a person has ten fingers, and
/// a workflow a page made is far smaller.
const MOST_HELD: usize = 6;
const MOST_STATES: usize = 50_000;

/// A circle with the keys down in it, each with whether its hold time
/// passed already (it passes once per press), or nothing asks for it any
/// more.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct WalkState {
    pub circle: u32,
    pub held: BTreeSet<(String, bool)>,
}

impl WalkState {
    fn rest() -> Self {
        Self {
            circle: REST,
            held: BTreeSet::new(),
        }
    }

    /// The keys down, by their names.
    pub fn keys(&self) -> Vec<&str> {
        self.held.iter().map(|(keys, _)| keys.as_str()).collect()
    }

    /// The keys down whose hold time still runs.
    pub fn timing(&self) -> Vec<&str> {
        self.held
            .iter()
            .filter(|(_, passed)| !passed)
            .map(|(keys, _)| keys.as_str())
            .collect()
    }

    /// The fewest events that can lead from here to `other`: one moves one
    /// key at most.
    fn at_least_to(&self, other: &WalkState) -> usize {
        let (here, there): (BTreeSet<&str>, BTreeSet<&str>) = (
            self.keys().into_iter().collect(),
            other.keys().into_iter().collect(),
        );
        let moved = here.symmetric_difference(&there).count();
        moved.max(usize::from(self.circle != other.circle))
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
        Self::with_keys(workflow, &[])
    }

    /// The walk through `workflow` whose states name `asked` too wherever
    /// they are down, also where nothing waits for them.
    pub fn with_keys(workflow: &Workflow, asked: &[String]) -> Self {
        Self::by(&Ways::of(workflow, asked))
    }

    /// The walk through `workflow` whose states name `keys` wherever they
    /// are down, with whether their hold time passed, also where nothing
    /// waits for either. A box of their press that does nothing puts them
    /// down only where something ahead waits for it: elsewhere the state
    /// ignores the key.
    pub fn of_key(workflow: &Workflow, keys: &str) -> Self {
        let mut ways = Ways::of(workflow, &[]);
        if let Some(asked) = Keys::of(keys) {
            ways.name_everywhere(asked);
        }
        Self::by(&ways)
    }

    fn by(ways: &Ways) -> Self {
        let mut walk = Walk {
            states: Vec::new(),
            edges: Vec::new(),
            reaching: HashSet::new(),
            released: HashSet::new(),
            time_without_key: BTreeSet::new(),
        };
        let mut index: HashMap<WalkState, usize> = HashMap::new();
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
        add(WalkState::rest(), &mut walk, &mut queue);
        while let Some(at) = queue.pop_front() {
            let state = walk.states[at].clone();
            for next in ways.next(&state, &mut walk) {
                match add(ways.forgotten(next), &mut walk, &mut queue) {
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

/// Which circle of `among`, states of [`Walk::with_keys`] with `asked`, is
/// come to first from rest, letting go of a key being an event too: by the
/// fewest events, then in the order of the exits. `None` for none.
///
/// Keys nothing waits for count here, since letting go of one takes an
/// event; so the states are followed one by one, but only those from which
/// one of `among` is still in reach within as many events as it takes.
pub(super) fn first_reached(
    workflow: &Workflow,
    asked: &[String],
    among: &[&WalkState],
) -> Option<u32> {
    let first = among.first()?.circle;
    if among.iter().all(|state| state.circle == first) {
        return Some(first);
    }
    let ways = Ways::of(workflow, asked);
    for most in 0.. {
        let mut known: HashSet<WalkState> = HashSet::from([WalkState::rest()]);
        let mut queue = VecDeque::from([(WalkState::rest(), 0)]);
        let mut further = false;
        while let Some((state, events)) = queue.pop_front() {
            let seen = ways.forgotten(state.clone());
            if seen.held.len() == state.held.len() && among.contains(&&seen) {
                return Some(state.circle);
            }
            for next in ways.next(&state, &mut Nothing) {
                let left = among.iter().map(|to| next.at_least_to(to)).min();
                if left.is_none_or(|left| events + 1 + left > most) {
                    further = true;
                } else if known.len() < MOST_STATES && known.insert(next.clone()) {
                    queue.push_back((next, events + 1));
                }
            }
        }
        if !further || known.len() >= MOST_STATES {
            break;
        }
    }
    Some(first)
}

/// What [`Ways::next`] tells of the exits beside the states they lead to.
trait Told {
    /// The release of this exit's key can come.
    fn released(&mut self, exit: &Exit);
    /// This exit's key isn't timing.
    fn not_timing(&mut self, exit: &Exit);
}

impl Told for Walk {
    fn released(&mut self, exit: &Exit) {
        if !self.released.contains(&exit.id) {
            self.released.insert(exit.id.clone());
        }
    }

    fn not_timing(&mut self, exit: &Exit) {
        if !self.time_without_key.contains(&exit.id) {
            self.time_without_key.insert(exit.id.clone());
        }
    }
}

struct Nothing;

impl Told for Nothing {
    fn released(&mut self, _: &Exit) {}
    fn not_timing(&mut self, _: &Exit) {}
}

/// An exit with its keys read.
struct Way<'w> {
    exit: &'w Exit,
    /// `None` for any other key, a command and what doesn't read.
    keys: Option<Keys>,
}

/// Which of the pressed keys something waits for, by circle; in a circle,
/// by [`Ways::pressed`].
type Awaited = HashMap<u32, Vec<bool>>;

/// A workflow made ready to be followed.
struct Ways<'w> {
    out: HashMap<u32, Vec<Way<'w>>>,
    /// Every key an exit presses.
    pressed: Vec<Keys>,
    /// Where a key a state names stands in `pressed`.
    index: HashMap<&'w str, usize>,
    /// The keys whose being down can still matter there.
    awaited: Awaited,
    /// The keys whose hold time can still matter there.
    timed: Awaited,
    /// The key asked for ([`Walk::of_key`]) and the circles nothing waits
    /// for it in or ahead of.
    ignored_in: Option<(Keys, HashSet<u32>)>,
}

impl<'w> Ways<'w> {
    fn of(workflow: &'w Workflow, asked: &[String]) -> Self {
        let mut out: HashMap<u32, Vec<Way>> = HashMap::new();
        let mut pressed: Vec<Keys> = Vec::new();
        let mut index: HashMap<&str, usize> = HashMap::new();
        for exit in &workflow.exits {
            let name = exit.keys.as_deref().unwrap_or_default();
            let any_other = exit.on == On::Press && name == OTHER_KEY;
            let keys = match exit.on {
                On::Press | On::Release | On::Time if !any_other => Keys::of(name),
                _ => None,
            };
            if let (On::Press, Some(keys)) = (&exit.on, &keys) {
                index.entry(name.trim()).or_insert_with(|| {
                    pressed.push(keys.clone());
                    pressed.len() - 1
                });
            }
            out.entry(exit.from).or_default().push(Way { exit, keys });
        }
        let mut ways = Self {
            out,
            pressed,
            index,
            awaited: Awaited::new(),
            timed: Awaited::new(),
            ignored_in: None,
        };
        let asked: Vec<Keys> = asked.iter().filter_map(|keys| Keys::of(keys)).collect();
        let surely = ways.surely_down();
        ways.awaited = ways.waited_for(|circle, way, key| match (&way.exit.on, &way.keys) {
            (On::Release | On::Time, Some(keys)) if keys.same_key(key) => true,
            // Modifiers that go up while they are part of a held key.
            (On::Release, Some(keys)) => {
                keys.shares_modifiers(key)
                    && !surely
                        .get(&circle)
                        .is_some_and(|down| down.iter().any(|down| down.same_key(keys)))
            }
            _ => false,
        });
        ways.timed = ways.waited_for(|_, way, key| {
            way.exit.on == On::Time && way.keys.as_ref().is_some_and(|keys| keys.same_key(key))
        });
        for awaited in ways.awaited.values_mut() {
            for (awaited, key) in awaited.iter_mut().zip(&ways.pressed) {
                *awaited |= asked.iter().any(|asked| asked.same_key(key));
            }
        }
        ways
    }

    /// Every state names `asked` where it is down.
    fn name_everywhere(&mut self, asked: Keys) {
        let mut ignored_in = HashSet::new();
        for (circle, awaited) in &mut self.awaited {
            let timed = self.timed.get_mut(circle).expect("the same circles");
            let mut waited_for = false;
            for (at, key) in self.pressed.iter().enumerate() {
                if asked.same_key(key) {
                    waited_for |= std::mem::replace(&mut awaited[at], true);
                    timed[at] = true;
                }
            }
            if !waited_for {
                ignored_in.insert(*circle);
            }
        }
        self.ignored_in = Some((asked, ignored_in));
    }

    /// Whether `exit`, a press of `keys`, says that its state ignores them.
    fn ignores(&self, exit: &Exit, keys: &Keys) -> bool {
        self.ignored_in.as_ref().is_some_and(|(asked, circles)| {
            exit.to == exit.from
                && exit.steps.is_empty()
                && asked.same_key(keys)
                && circles.contains(&exit.from)
        })
    }

    fn out_of(&self, circle: u32) -> &[Way<'w>] {
        self.out.get(&circle).map(Vec::as_slice).unwrap_or_default()
    }

    /// The circles an exit leaves or reaches.
    fn circles(&self) -> BTreeSet<u32> {
        self.out
            .values()
            .flatten()
            .flat_map(|way| [way.exit.from, way.exit.to])
            .chain([REST])
            .collect()
    }

    /// The keys that are down in a circle however it is reached, of those
    /// whose release it waits for: any other may have gone up.
    fn surely_down(&self) -> HashMap<u32, Vec<Keys>> {
        let waits = |circle: u32, key: &Keys| {
            self.out_of(circle).iter().any(|way| {
                way.exit.on == On::Release
                    && way.keys.as_ref().is_some_and(|keys| keys.same_key(key))
            })
        };
        let mut down: HashMap<u32, Vec<Keys>> = HashMap::from([(REST, Vec::new())]);
        let mut queue = VecDeque::from([REST]);
        // Every circle again whenever one of its keys turns out not to be
        // sure: each has only finitely many to lose.
        while let Some(circle) = queue.pop_front() {
            for way in self.out_of(circle) {
                let mut after = down[&circle].clone();
                if let Some(keys) = &way.keys {
                    after.retain(|key| !key.same_key(keys));
                    if matches!(way.exit.on, On::Press | On::Time) {
                        after.push(keys.clone());
                    }
                }
                let to = way.exit.to;
                after.retain(|key| waits(to, key));
                if let Some(known) = down.get_mut(&to) {
                    let before = known.len();
                    known.retain(|key| after.iter().any(|after| after.same_key(key)));
                    if known.len() == before {
                        continue;
                    }
                } else {
                    down.insert(to, after);
                }
                queue.push_back(to);
            }
        }
        down
    }

    /// For each circle, the pressed keys `waits` holds for there or in a
    /// circle that is reached from there before the key would be pressed
    /// anew.
    fn waited_for(&self, waits: impl Fn(u32, &Way, &Keys) -> bool) -> Awaited {
        let mut awaited: Awaited = self
            .circles()
            .into_iter()
            .map(|circle| {
                let here = |key: &Keys| {
                    let mut out = self.out_of(circle).iter();
                    out.any(|way| waits(circle, way, key))
                };
                (circle, self.pressed.iter().map(here).collect())
            })
            .collect();
        let mut into: HashMap<u32, Vec<&Way>> = HashMap::new();
        for way in self.out.values().flatten() {
            into.entry(way.exit.to).or_default().push(way);
        }
        let mut queue: VecDeque<u32> = awaited.keys().copied().collect();
        while let Some(circle) = queue.pop_front() {
            let there = awaited[&circle].clone();
            for way in into.get(&circle).into_iter().flatten() {
                let here = awaited.get_mut(&way.exit.from).expect("its circle");
                let mut more = false;
                for (at, key) in self.pressed.iter().enumerate() {
                    let anew = way.exit.on == On::Press
                        && way.keys.as_ref().is_some_and(|keys| keys.same_key(key));
                    if there[at] && !here[at] && !anew {
                        here[at] = true;
                        more = true;
                    }
                }
                if more {
                    queue.push_back(way.exit.from);
                }
            }
        }
        awaited
    }

    fn keys(&self, name: &str) -> &Keys {
        &self.pressed[self.index[name]]
    }

    /// `state` without the keys nothing waits for any more, and with every
    /// hold time nothing waits for as passed.
    fn forgotten(&self, state: WalkState) -> WalkState {
        let circle = state.circle;
        let (awaited, timed) = (&self.awaited[&circle], &self.timed[&circle]);
        let held = state.held.into_iter();
        WalkState {
            circle,
            held: held
                .filter(|(name, _)| awaited[self.index[name.as_str()]])
                .map(|(name, passed)| {
                    let passed = passed || !timed[self.index[name.as_str()]];
                    (name, passed)
                })
                .collect(),
        }
    }

    /// Every state one event leads to from `state`: its exits in their
    /// order, then each key that goes up where no exit waits for it.
    fn next(&self, state: &WalkState, told: &mut impl Told) -> Vec<WalkState> {
        let mut next: Vec<WalkState> = Vec::new();
        let to = |circle: u32, held: BTreeSet<(String, bool)>| WalkState { circle, held };
        let down = || state.held.iter().map(|(name, _)| self.keys(name));
        for way in self.out_of(state.circle) {
            let exit = way.exit;
            match (&exit.on, &way.keys) {
                (On::Press, None) => {
                    if exit.keys.as_deref() == Some(OTHER_KEY) {
                        next.push(to(exit.to, state.held.clone()));
                    }
                }
                (On::Press, Some(keys)) => {
                    if self.ignores(exit, keys) {
                        continue;
                    }
                    if state.held.len() < MOST_HELD && !down().any(|down| down.same_key(keys)) {
                        let name = exit.keys.as_deref().unwrap_or_default().trim();
                        let mut held = state.held.clone();
                        held.insert((name.to_string(), false));
                        next.push(to(exit.to, held));
                    }
                }
                (On::Release, None) => {}
                (On::Release, Some(keys)) => match release_of_keys(down().map(Some), keys) {
                    Up::Held(index) => {
                        told.released(exit);
                        let held = state.held.iter().enumerate();
                        let left = held.filter(|(at, _)| *at != index);
                        next.push(to(exit.to, left.map(|(_, key)| key.clone()).collect()));
                    }
                    Up::Modifiers => {
                        told.released(exit);
                        next.push(to(exit.to, state.held.clone()));
                    }
                    Up::Nothing => {}
                },
                (On::Time, keys) => {
                    let mut held = state.held.iter();
                    let timing = keys.as_ref().and_then(|keys| {
                        held.find(|(name, passed)| !passed && self.keys(name).same_key(keys))
                    });
                    match timing {
                        Some(down) if state.circle != REST => {
                            let mut held = state.held.clone();
                            held.remove(down);
                            held.insert((down.0.clone(), true));
                            next.push(to(exit.to, held));
                        }
                        _ => told.not_timing(exit),
                    }
                }
                (On::Command | On::Unknown(_), _) => next.push(to(exit.to, state.held.clone())),
            }
        }
        // A key goes up where no exit waits for it all the same.
        for down in &state.held {
            let keys = self.keys(&down.0);
            let waited_for = self.out_of(state.circle).iter().any(|way| {
                way.exit.on == On::Release
                    && way.keys.as_ref().is_some_and(|waits| waits.same_key(keys))
            });
            if !waited_for {
                let mut held = state.held.clone();
                held.remove(down);
                next.push(to(state.circle, held));
            }
        }
        next
    }
}

#[cfg(test)]
mod tests;

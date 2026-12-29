//! Every way through a workflow from rest, with the keys each way holds
//! down, as the run goes it ([`super::run`]: the same comparisons of keys,
//! [`super::keys`]): which circles are reached with which keys down, which
//! releases and hold times can come, and which states reach rest again. The
//! checks and [`super::meaning`] read it.
//!
//! Which event can happen to a key, and what it makes of it, the rules say
//! ([`super::rules`]); how a combination's modifiers go up, the keyboard.
//!
//! A key that is down and that nothing waits for any more is left out of a
//! state ([`Ways::forgotten`]). Kept, every key once pressed could be down
//! or up at rest, whichever others are, and the states doubled with every
//! key. Leaving it out loses nothing: such a key may go up at any moment,
//! and all it does while it is down is not to go down a second time.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use super::down::Down;
use super::keys::{release_of_keys, Keys, Up};
use super::model::{Action, Exit, On, Workflow, OTHER_KEY, REST};
use super::rules::{event_id, rules, KeyIs, Leads, Recording};
use super::run::Exits;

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

    /// What the key `keys` is here, by the keys it names.
    pub fn key(&self, keys: &str) -> KeyIs {
        let mut held = self.held.iter();
        match held.find(|(name, _)| super::keys::same_key(name, keys)) {
            None => KeyIs::Up,
            Some((_, false)) => KeyIs::Down,
            Some((_, true)) => KeyIs::Held,
        }
    }

    /// The keys down here once the one of that name is `now`.
    fn held_with(&self, name: &str, now: KeyIs) -> BTreeSet<(String, bool)> {
        let others = self.held.iter().filter(|(other, _)| other != name);
        let key = (name.to_string(), now == KeyIs::Held);
        others
            .cloned()
            .chain((now != KeyIs::Up).then_some(key))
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
    /// Beside each of `edges` the exit it takes, by its place in the
    /// workflow; none for a key that goes up where no exit waits for it.
    pub by: Vec<Vec<Option<usize>>>,
    /// The states a run goes on from by itself, their waits over: it never
    /// stands there.
    pub passed: HashSet<usize>,
    /// The states with a way the caps cut off.
    pub cut: HashSet<usize>,
    /// The states from which rest is reached; a state with a way the caps
    /// cut off counts as reaching it, since that isn't known.
    pub reaching: HashSet<usize>,
    /// The release exits whose release can come.
    pub released: HashSet<String>,
    /// The time exits taken somewhere without their key's time running.
    pub time_without_key: BTreeSet<String>,
    /// The exits that led to rest with a key rest can't have, with its name;
    /// every such key only in a walk that names it ([`Walk::of_key`]).
    pub rest_with_key: BTreeSet<(String, String)>,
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
    /// waits for either; by the rules alone, which know a key a state
    /// ignores and one handed on, as the run doesn't.
    pub fn of_key(workflow: &Workflow, keys: &str) -> Self {
        Self::of_keys(workflow, Keys::of(keys))
    }

    /// [`Self::of_key`] for several keys at once.
    pub fn of_keys(workflow: &Workflow, keys: impl IntoIterator<Item = Keys>) -> Self {
        let mut ways = Ways::of(workflow, &[]);
        for asked in keys {
            ways.name_everywhere(asked);
        }
        Self::by(&ways)
    }

    /// The walk through `workflow` on which a key goes down, too, where no
    /// exit takes it, but in the circles `but`. The run keeps such a key
    /// down, and its release counts wherever it is let go of; the checks
    /// don't follow it.
    pub fn with_every_press(workflow: &Workflow, but: &[u32]) -> Self {
        let mut ways = Ways::of(workflow, &[]);
        ways.follow_every_press(workflow, but);
        ways.goes_on = false;
        Self::by(&ways)
    }

    fn by(ways: &Ways) -> Self {
        let mut walk = Walk {
            states: Vec::new(),
            edges: Vec::new(),
            by: Vec::new(),
            passed: HashSet::new(),
            cut: HashSet::new(),
            reaching: HashSet::new(),
            released: HashSet::new(),
            time_without_key: BTreeSet::new(),
            rest_with_key: BTreeSet::new(),
        };
        let mut index: HashMap<WalkState, usize> = HashMap::new();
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
            walk.by.push(Vec::new());
            queue.push_back(at);
            Some(at)
        };
        add(WalkState::rest(), &mut walk, &mut queue);
        while let Some(at) = queue.pop_front() {
            let state = walk.states[at].clone();
            if !ways.over(&state).is_empty() {
                walk.passed.insert(at);
            }
            for (exit, next) in ways.next(&state, &mut walk) {
                match add(ways.forgotten(next), &mut walk, &mut queue) {
                    Some(to) => {
                        walk.edges[at].push(to);
                        walk.by[at].push(exit);
                    }
                    None => {
                        walk.cut.insert(at);
                    }
                }
            }
        }
        walk.reaching = walk.reaching_by(|_, _| true);
        walk
    }

    /// The states as they are come to: rest as it begins, and every one an
    /// exit leads to. One only a key brings that goes up where no exit waits
    /// for it is what became of a state while it lasted.
    pub fn come_to(&self) -> HashSet<usize> {
        let ways = self.edges.iter().zip(&self.by);
        let by_exits = ways.flat_map(|(tos, by)| tos.iter().zip(by));
        by_exits
            .filter(|(_, exit)| exit.is_some())
            .map(|(to, _)| *to)
            .chain([0])
            .collect()
    }

    /// The states from which rest is reached by the ways that count alone,
    /// each asked for by the place of its state and the exit it takes (`by`);
    /// [`Self::reaching`] where every one does.
    pub fn reaching_by(&self, counts: impl Fn(usize, Option<usize>) -> bool) -> HashSet<usize> {
        // Backwards from rest.
        let mut into: Vec<Vec<usize>> = vec![Vec::new(); self.states.len()];
        for (from, (tos, by)) in self.edges.iter().zip(&self.by).enumerate() {
            for (&to, &exit) in tos.iter().zip(by) {
                if counts(from, exit) {
                    into[to].push(from);
                }
            }
        }
        let mut reaching: HashSet<usize> = self
            .states
            .iter()
            .enumerate()
            .filter(|(at, state)| state.circle == REST || self.cut.contains(at))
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
        reaching
    }
}

/// The keys a circle, or one further on, waits for the release or the hold
/// time of: down in a circle, they still matter there.
pub(super) struct WaitedFor {
    keys: Vec<Keys>,
    circles: Awaited,
}

impl WaitedFor {
    /// Those waited for before rest is reached.
    pub fn until_rest(workflow: &Workflow) -> Self {
        Self::of(workflow, Some(REST))
    }

    /// Those waited for anywhere further on.
    pub fn anywhere(workflow: &Workflow) -> Self {
        Self::of(workflow, None)
    }

    fn of(workflow: &Workflow, end: Option<u32>) -> Self {
        let mut ways = Ways::of(workflow, &[]);
        // A key no exit presses can be down too: any other key's exit took it.
        for way in ways.out.values().flatten() {
            let mut known = ways.pressed.iter();
            if let Some(keys) = &way.keys {
                if !known.any(|known| known.same_key(keys)) {
                    ways.pressed.push(keys.clone());
                }
            }
        }
        let circles = ways.waited_for_until(end, |_, way, key| {
            matches!(way.exit.on, On::Release | On::Time)
                && way.keys.as_ref().is_some_and(|keys| keys.same_key(key))
        });
        Self {
            keys: ways.pressed,
            circles,
        }
    }

    /// Whether the key `down` is one of `circle`'s.
    pub fn is(&self, circle: u32, down: &str) -> bool {
        let Some((awaited, down)) = self.circles.get(&circle).zip(Keys::of(down)) else {
            return false;
        };
        let mut keys = self.keys.iter().zip(awaited);
        keys.any(|(keys, awaited)| *awaited && keys.same_key(&down))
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
            for (_, next) in ways.next(&state, &mut Nothing) {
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
    /// The release of this exit's key can come, or is over as its state is
    /// come to.
    fn released(&mut self, exit: &Exit);
    /// This exit's key isn't timing.
    fn not_timing(&mut self, exit: &Exit);
    /// This exit led to `state`.
    fn led_to(&mut self, exit: &Exit, state: &WalkState);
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

    fn led_to(&mut self, exit: &Exit, state: &WalkState) {
        if state.circle != REST {
            return;
        }
        for (name, held) in &state.held {
            if !rules().at_rest(if *held { KeyIs::Held } else { KeyIs::Down }) {
                self.rest_with_key.insert((exit.id.clone(), name.clone()));
            }
        }
    }
}

struct Nothing;

impl Told for Nothing {
    fn released(&mut self, _: &Exit) {}
    fn not_timing(&mut self, _: &Exit) {}
    fn led_to(&mut self, _: &Exit, _: &WalkState) {}
}

/// An exit with its keys read.
struct Way<'w> {
    exit: &'w Exit,
    /// Its place in the workflow.
    at: usize,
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
    /// The keys every state names ([`Walk::of_keys`]).
    asked: Vec<Asked>,
    /// The keys whose being down can matter and that no exit there takes,
    /// where the walk follows them ([`Walk::with_every_press`]).
    untaken: HashMap<u32, Vec<&'w str>>,
    /// Whether a wait that is over leads on by itself. Completing, which makes
    /// the states that wait, asks which releases come by a key alone.
    goes_on: bool,
}

/// A key asked for, and the circles its press or hold time began a secret
/// recording into.
struct Asked {
    keys: Keys,
    holds_a_secret_in: HashSet<u32>,
}

impl<'w> Ways<'w> {
    fn of(workflow: &'w Workflow, asked: &[String]) -> Self {
        let mut out: HashMap<u32, Vec<Way>> = HashMap::new();
        let mut pressed: Vec<Keys> = Vec::new();
        let mut index: HashMap<&str, usize> = HashMap::new();
        for (at, exit) in workflow.exits.iter().enumerate() {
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
            out.entry(exit.from)
                .or_default()
                .push(Way { exit, at, keys });
        }
        let mut ways = Self {
            out,
            pressed,
            index,
            awaited: Awaited::new(),
            timed: Awaited::new(),
            asked: Vec::new(),
            untaken: HashMap::new(),
            goes_on: true,
        };
        let asked: Vec<Keys> = asked.iter().filter_map(|keys| Keys::of(keys)).collect();
        let surely = Down::of(workflow);
        ways.awaited = ways.waited_for(|circle, way, key| match (&way.exit.on, &way.keys) {
            (On::Release | On::Time, Some(keys)) if keys.same_key(key) => true,
            // Modifiers that go up while they are part of a held key.
            (On::Release, Some(keys)) => {
                keys.shares_modifiers(key)
                    && !surely
                        .in_circle
                        .get(&circle)
                        .is_some_and(|down| down.keys().any(|at| surely.keys[*at].same_key(keys)))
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
        for awaited in self.awaited.values_mut().chain(self.timed.values_mut()) {
            for (awaited, key) in awaited.iter_mut().zip(&self.pressed) {
                *awaited |= asked.same_key(key);
            }
        }
        let begins = |way: &&Way| {
            let mut steps = way.exit.steps.iter();
            steps.any(|step| step.action == Action::StartSecret)
                && way.keys.as_ref().is_some_and(|keys| keys.same_key(&asked))
        };
        let holds_a_secret_in = self.out.values().flatten().filter(begins);
        let holds_a_secret_in = holds_a_secret_in.map(|way| way.exit.to).collect();
        self.asked.push(Asked {
            holds_a_secret_in,
            keys: asked,
        });
    }

    /// What a press by `exit` makes of the key: by the run's walk always
    /// down; the rules know a press that says its state ignores the key.
    fn pressed_by(&self, exit: &Exit) -> KeyIs {
        match self.asked.is_empty() {
            false => rules().pressed(exit),
            true => KeyIs::Down,
        }
    }

    fn follow_every_press(&mut self, workflow: &'w Workflow, but: &[u32]) {
        let mut exits = Exits::of(workflow);
        let mut names: Vec<(&'w str, usize)> = self.index.iter().map(|(k, v)| (*k, *v)).collect();
        names.sort_unstable();
        for (&circle, awaited) in &self.awaited {
            if but.contains(&circle) {
                continue;
            }
            let untaken = names
                .iter()
                .filter(|(name, key)| awaited[*key] && exits.pressed(circle, name).is_none());
            let untaken = untaken.map(|(name, _)| *name).collect();
            self.untaken.insert(circle, untaken);
        }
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

    /// For each circle, the pressed keys `waits` holds for there or in a
    /// circle that is reached from there before the key would be pressed
    /// anew.
    fn waited_for(&self, waits: impl Fn(u32, &Way, &Keys) -> bool) -> Awaited {
        self.waited_for_until(None, waits)
    }

    /// [`Self::waited_for`], but not beyond the circle `end`.
    fn waited_for_until(
        &self,
        end: Option<u32>,
        waits: impl Fn(u32, &Way, &Keys) -> bool,
    ) -> Awaited {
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
            if end == Some(circle) {
                continue;
            }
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

    /// The key of `state` that is the same as `keys`, by its name there.
    fn found<'s>(&self, state: &'s WalkState, keys: &Keys) -> Option<(&'s str, KeyIs)> {
        let mut held = state.held.iter();
        let (name, held) = held.find(|(name, _)| self.keys(name).same_key(keys))?;
        Some((name, if *held { KeyIs::Held } else { KeyIs::Down }))
    }

    /// Every state one event leads to from `state`: its exits in their
    /// order, each named by its place, then each key that goes up where no
    /// exit waits for it.
    fn next<T: Told>(&self, state: &WalkState, told: &mut T) -> Vec<(Option<usize>, WalkState)> {
        let mut next: Vec<(Option<usize>, WalkState)> = Vec::new();
        let mut take = |way: &Way, held: BTreeSet<(String, bool)>, told: &mut T| {
            let exit = way.exit;
            let circle = exit.to;
            let after = self.handed_on(exit, WalkState { circle, held });
            told.led_to(exit, &after);
            next.push((Some(way.at), after));
        };
        // Left at once, nothing else happens there.
        let over = self.over(state);
        if !over.is_empty() {
            for way in over {
                told.released(way.exit);
                take(way, state.held.clone(), told);
            }
            return next;
        }
        for way in self.out_of(state.circle) {
            let exit = way.exit;
            let Some(keys) = &way.keys else {
                match exit.on {
                    On::Press if exit.keys.as_deref() != Some(OTHER_KEY) => {}
                    On::Release => {}
                    On::Time => told.not_timing(exit),
                    // Any other key and a command move no key of a state.
                    _ => take(way, state.held.clone(), told),
                }
                continue;
            };
            let up = || (exit.keys.as_deref().unwrap_or_default().trim(), KeyIs::Up);
            let (name, is) = self.found(state, keys).unwrap_or_else(up);
            let can = match exit.on {
                On::Press => state.held.len() < MOST_HELD,
                // The checks take a time at rest for wrong whatever is down.
                On::Time => state.circle != REST || !self.asked.is_empty(),
                _ => true,
            };
            match rules().after(&exit.on, is).filter(|_| can) {
                Some(_) if exit.on == On::Press => {
                    take(way, state.held_with(name, self.pressed_by(exit)), told);
                }
                Some(after) => {
                    if exit.on == On::Release {
                        told.released(exit);
                    }
                    take(way, state.held_with(name, after), told);
                }
                None if exit.on == On::Time => told.not_timing(exit),
                None if exit.on == On::Release => {
                    let down = state.held.iter().map(|(name, _)| Some(self.keys(name)));
                    if release_of_keys(down, keys) == Up::Modifiers {
                        told.released(exit);
                        take(way, state.held.clone(), told);
                    }
                }
                None => {}
            }
        }
        for name in self.untaken.get(&state.circle).into_iter().flatten() {
            let keys = self.keys(name);
            if state.held.len() < MOST_HELD && self.found(state, keys).is_none() {
                let held = state.held_with(name, KeyIs::Down);
                let circle = state.circle;
                next.push((None, WalkState { circle, held }));
            }
        }
        // A key goes up where no exit waits for it all the same.
        for (name, held) in &state.held {
            let keys = self.keys(name);
            let waited_for = self.out_of(state.circle).iter().any(|way| {
                way.exit.on == On::Release
                    && way.keys.as_ref().is_some_and(|waits| waits.same_key(keys))
            });
            let is = if *held { KeyIs::Held } else { KeyIs::Down };
            if waited_for || self.drops_the_recording(state.circle, keys) {
                continue;
            }
            let row = rules().unanswered(event_id(&On::Release), Recording::None, false);
            if let Some(after) = row.map(|row| row.key().unwrap_or(is)) {
                let held = state.held_with(name, after);
                let circle = state.circle;
                next.push((None, WalkState { circle, held }));
            }
        }
        next
    }

    /// The waits that are over at `state` (`over` in the rules). Whether any
    /// other key is down the walk doesn't know.
    fn over(&self, state: &WalkState) -> Vec<&Way<'w>> {
        if !self.goes_on {
            return Vec::new();
        }
        let exits_of = |circle| self.out_of(circle).iter().map(|way| way.exit).collect();
        let is_down = |exit: &Exit| {
            exit.keys.as_deref().and_then(Keys::of).is_none_or(|keys| {
                let down = state.held.iter().map(|(name, _)| Some(self.keys(name)));
                release_of_keys(down, &keys) != Up::Nothing
            })
        };
        let over = rules().over(state.circle, exits_of, is_down).into_iter();
        over.filter_map(|exit| {
            let mut ways = self.out_of(exit.from).iter();
            ways.find(|way| std::ptr::eq(way.exit, exit))
        })
        .collect()
    }

    /// Whether `keys` going up, for which `circle` has no exit, drops the
    /// secret recording they began and so leads back to where it came from.
    fn drops_the_recording(&self, circle: u32, keys: &Keys) -> bool {
        let mut asked = self.asked.iter();
        let Some(asked) = asked.find(|asked| asked.keys.same_key(keys)) else {
            return false;
        };
        let release = event_id(&On::Release);
        let row = rules().unanswered(release, Recording::Secret, true);
        asked.holds_a_secret_in.contains(&circle) && row.is_some_and(|row| row.to != Leads::Same)
    }

    /// `state`, come to by `exit`, once its steps moved a key themselves: one
    /// handed on to the app in front is the workflow's no more, whichever keys
    /// are asked for. Where a press hands on a key that isn't down, another one
    /// holds the secret recording in the state both lead to: whoever holds that
    /// one back hands it on itself before the next goes down (`key_reports`), so
    /// it is up as well.
    fn handed_on(&self, exit: &Exit, mut state: WalkState) -> WalkState {
        if self.asked.is_empty() {
            return state;
        }
        for step in &exit.steps {
            let named = step.key.as_deref().and_then(Keys::of);
            let Some(named) = named else {
                continue;
            };
            let found = self.found(&state, &named);
            if found.is_none() && exit.on == On::Press && step.action == Action::PassKey {
                let own = exit.keys.as_deref().and_then(Keys::of);
                let is_own = |name: &str| {
                    own.as_ref()
                        .is_some_and(|own| self.keys(name).same_key(own))
                };
                state.held.retain(|(name, _)| is_own(name));
                continue;
            }
            let name = found.map(|(name, _)| name.to_string());
            if let (Some(name), Some(now)) = (name, rules().moves_its_key(&step.action)) {
                state.held = state.held_with(&name, now);
            }
        }
        state
    }
}

#[cfg(test)]
mod tests;

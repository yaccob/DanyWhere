//! Which boxes of a workflow run, and what the others lack: the one answer for
//! the run, for the keys registered and for the picture. A box that doesn't
//! run counts as not there; the others go on running.
//!
//! It is asked of every arrival: a state with the keys down in it and what is
//! recorded. An arrival is good where
//! - a way over good arrivals leads to rest, with nothing recorded there and
//!   no key surely down; and
//! - whichever key that is down goes up, the arrival after it is good: the one
//!   its box leads to, else the same state without that key. A press can be
//!   left undone, a release can't.
//! - the key that began the recording drops it as it goes up only where its hold
//!   time leads on to a good arrival before: a short press may drop what it
//!   recorded, and never whatever is recorded while the key is held, though
//!   another key could end it. Nobody sees a recording that is secret, so that
//!   one may; which press can begin secretly the caller says.
//!
//! A recording has to end kept, and one a key began by a key: a box that drops
//! it, and a command from outside, do what is drawn for them there too, but are
//! no way to rest.
//!
//! A box runs where the arrival it leads to is good, none of its steps lacks
//! what it needs there ([`super::checks`]) and nothing is wrong with the box
//! itself ([`Stopped`]). Found by taking every arrival for good and striking the
//! others until nothing changes.
//!
//! A key counts as surely down at rest where it came there down without a
//! state that has no box for its release: from such a one on it may be up, as
//! that of a start that isn't held ([`super::down`]). A press that stays at rest
//! and records nothing leaves no key down there either ([`stays_at_rest`]): it is
//! over with the press, and a state in between would have nothing to wait for. So
//! no box at rest for a key's release or hold time ever comes. A box that does
//! nothing and stays in its state is no way. Only boxes are ways: that Escape
//! drops any recording is no box, unless it is drawn.

use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use serde::Serialize;
use specta::Type;

use crate::append_text::CantSend;

use super::checks::{first_lacking, phase_by_steps, Need};
use super::down::{named, Down, Held};
use super::evaluator::Place;
use super::keys::Keys;
use super::keys_at::StatePhase;
use super::model::{Action, Exit, On, Workflow, OTHER_KEY, REST};
use super::rules::{rules, KeyIs, Recording};
use super::walk::WaitedFor;

mod waiting;

pub use waiting::OtherKey;

/// At most this many keys down at once, and this many arrivals: a person has
/// ten fingers, and a workflow a page made is far smaller. A way past them
/// counts as good.
const MOST_HELD: usize = 6;
const MOST_ARRIVALS: usize = 50_000;

/// A box that doesn't run in one place of the picture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct NotRunning {
    /// The box, by its exit's id.
    pub id: String,
    /// The circle it leaves, the keys down there, as the picture names
    /// them (`WorkflowState::held`), and what is recorded.
    pub state: u32,
    pub down: Vec<String>,
    pub phase: StatePhase,
    /// What is missing for it to run, the nearest to it.
    pub lacks: Vec<Lacks>,
}

/// What a box lacks, with the circle it is missing in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Lacks {
    /// The release of `keys` in `state`: one of them may go up there and
    /// nothing leads on.
    Release { keys: Vec<String>, state: u32 },
    /// `keys` would still be down at rest, where `exit` leads.
    DownAtRest { keys: Vec<String>, exit: String },
    /// A recording runs in `state` that no way from there ends. `keys` are down
    /// there, and `state` has no box for their release: one of them could end it.
    EndOfRecording { state: u32, keys: Vec<String> },
    /// No way leads to rest from `state`.
    WayToRest { state: u32 },
    /// `exit`, the release of the key that began the recording, drops it, and
    /// that key's hold time leads nowhere before.
    OnlyDrops { exit: String },
    /// `action` of `exit` needs something that neither what is recorded there
    /// nor the steps before it bring.
    Step {
        action: Action,
        need: Need,
        exit: String,
        recorded: Recorded,
    },
    /// The app can't do what `exit` says, whatever is recorded
    /// (`edit::not_carried_out`).
    NotCarriedOut { exit: String },
    /// `exit` presses `keys`, which DanyWhere can't send on this computer.
    KeyNotSent {
        exit: String,
        keys: String,
        why: CantSend,
    },
    /// Something is wrong with `exit` itself: the code of a problem of the
    /// checks, or of a reason they don't know (`checks::faults`,
    /// `view::END_NOT_ON_LINUX`).
    Fault { exit: String, code: String },
    /// Its event can't happen there.
    NeverHappens,
    /// No box that runs leads to its state.
    NobodyComes,
}

/// Whether a recording runs where a box stands, on the way it is asked of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Recorded {
    No,
    /// Not on this way, but on another one there.
    OnOtherWays,
    Secret,
    Shown,
}

/// What boxes lack that run nowhere, whatever they lead to, by the exit's id.
pub type Stopped = HashMap<String, Lacks>;

/// What a workflow's boxes come to, worked out once.
#[derive(Debug, Clone, Default)]
pub struct Runnable {
    keys: Vec<Keys>,
    /// The place of each exit, by its id.
    exits: HashMap<String, usize>,
    states: HashMap<u32, State>,
    not_running: Vec<NotRunning>,
    /// The boxes beside which one is on another key.
    pub other_keys: Vec<OtherKey>,
    stopped: Stopped,
}

#[derive(Debug, Clone, Default)]
struct State {
    /// The keys whose release or hold time is waited for there or further on,
    /// by their places in [`Runnable::keys`].
    awaited: BTreeSet<usize>,
    /// Those it has a box for the release of.
    released: BTreeSet<usize>,
    arrivals: Vec<Known>,
}

impl State {
    /// Whether the exit `at` runs in one of the arrivals that `are` asked for;
    /// `None` where its event can happen in none.
    fn answers(&self, at: usize, are: impl Fn(&&Known) -> bool) -> Option<bool> {
        let exits = self
            .arrivals
            .iter()
            .filter(are)
            .flat_map(|known| &known.exits);
        let runs = exits.filter(|(exit, _)| *exit == at).map(|(_, runs)| *runs);
        runs.reduce(|a, b| a || b)
    }

    /// Those of `down` the state has a box for the release of.
    fn drawn(&self, down: &BTreeSet<(usize, bool)>) -> BTreeSet<usize> {
        let keys = down.iter().map(|(key, _)| *key);
        keys.filter(|key| self.released.contains(key)).collect()
    }
}

/// An arrival as [`Runnable::runs`] looks it up.
#[derive(Debug, Clone)]
struct Known {
    /// The keys down, each with whether its hold time passed.
    down: BTreeSet<(usize, bool)>,
    /// The exits whose event can happen, each with whether it runs.
    exits: Vec<(usize, bool)>,
    recording: Recording,
    /// Whether a command began it; none where nothing is recorded.
    by_command: Option<bool>,
    /// [`Arrival::began`].
    began: Option<usize>,
}

/// A place of the picture: the state, what is recorded there and the keys
/// down, as it names them.
type Shown = (u32, StatePhase, Vec<String>);

/// A state with the keys down in it that still matter, and what is recorded.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Arrival {
    state: u32,
    recording: Recording,
    /// Whether a key began that recording, no command.
    by_key: bool,
    /// The one of `held` that did, as long as it is down.
    began: Option<usize>,
    held: Held,
    /// Those of `held` whose hold time passed.
    passed: BTreeSet<usize>,
    /// Those of `held` that came through a state without a box for their
    /// release.
    loose: BTreeSet<usize>,
}

impl Arrival {
    /// Whether a command began the recording; none where nothing is recorded.
    fn by_command(&self) -> Option<bool> {
        (self.recording != Recording::None).then_some(!self.by_key)
    }

    /// The keys down, each with whether its hold time passed.
    fn down(&self) -> BTreeSet<(usize, bool)> {
        let keys = self.held.keys();
        keys.map(|key| (*key, self.passed.contains(key))).collect()
    }
}

/// Where an exit leads from an arrival.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Leads {
    Rest,
    To(usize),
    /// Nowhere, for want of this.
    Lacks(Lacks),
    /// Further than is followed.
    Further,
}

/// A key that goes up.
#[derive(Debug, Clone)]
struct Up {
    key: usize,
    /// The exit for it there.
    by: Option<usize>,
    /// The same arrival without it.
    without: usize,
}

/// The ways out of an arrival.
#[derive(Debug, Clone, Default)]
struct Ways {
    exits: Vec<(usize, Leads)>,
    ups: Vec<Up>,
}

impl Runnable {
    /// The boxes of `workflow`, as it is drawn: what is to begin secretly does.
    #[cfg(test)]
    pub fn of(workflow: &Workflow) -> Self {
        Self::but(workflow, &Stopped::new(), &|_| true)
    }

    /// Every box runs but those of `stopped`.
    pub fn all_but(stopped: &Stopped) -> Self {
        Self {
            stopped: stopped.clone(),
            ..Self::default()
        }
    }

    /// The boxes of `workflow`, where the exits `stopped` don't run, and the
    /// press of a key can begin a recording secretly where `hides` says so.
    pub fn but(workflow: &Workflow, stopped: &Stopped, hides: &dyn Fn(&str) -> bool) -> Self {
        let boxes = Boxes::of(workflow, stopped, hides);
        let arrivals = Arrivals::of(&boxes);
        let good = arrivals.good(&boxes);
        let mut states: HashMap<u32, State> = HashMap::new();
        // Those the run comes to, and those the picture shows with other keys
        // down: what runs on a way that isn't taken says nothing of one that is.
        let come_to = arrivals.reached(|from, at| arrivals.runs(from, at, &good));
        let place = |at: &usize| {
            let at = &arrivals.all[*at];
            (at.state, at.recording, at.down())
        };
        let places: HashSet<_> = come_to.iter().map(place).collect();
        let mut asked = arrivals.reached(|_, _| true);
        asked.retain(|at| !places.contains(&place(at)));
        asked.extend(come_to);
        for &at in &asked {
            let (arrival, ways) = (&arrivals.all[at], &arrivals.ways[at]);
            let exits = ways.exits.iter();
            let known = Known {
                down: arrival.down(),
                exits: exits.map(|(at, to)| (*at, runs(to, &good))).collect(),
                recording: arrival.recording,
                by_command: arrival.by_command(),
                began: arrival.began,
            };
            let released = boxes.released.get(&arrival.state).cloned();
            let state = states.entry(arrival.state).or_insert_with(|| State {
                awaited: boxes.awaited[&arrival.state].clone(),
                released: released.unwrap_or_default(),
                arrivals: Vec::new(),
            });
            state.arrivals.push(known);
        }
        let exits = workflow.exits.iter().enumerate();
        Self {
            exits: exits.map(|(at, exit)| (exit.id.clone(), at)).collect(),
            not_running: arrivals.not_running(&boxes, &good, &asked),
            other_keys: boxes.other_keys(&arrivals),
            states,
            keys: boxes.down.keys,
            stopped: stopped.clone(),
        }
    }

    /// Whether `exit`, one out of the state of `place`, runs there. A place no
    /// way of the workflow leads to (a key more is down, the profile changed) is
    /// asked for by the keys the state has a box for the release of; where that
    /// is none either, the box runs where its steps lack nothing, so that no
    /// dictation loses one. At rest no key counts as down, as in the picture.
    pub fn runs(&self, place: &Place, exit: &Exit) -> bool {
        if self.stopped.contains_key(&exit.id) {
            return false;
        }
        let (Some(at), Some(state)) = (self.exits.get(&exit.id), self.states.get(&place.state))
        else {
            return true;
        };
        let at_rest = place.state == REST;
        if at_rest && matches!(exit.on, On::Release | On::Time) && named(exit).is_some() {
            return false;
        }
        let keys = place.down.iter().filter(|down| !at_rest && !down.other);
        let keys = keys.filter_map(|down| {
            let keys = Keys::of(&down.keys)?;
            let key = self.keys.iter().position(|known| known.same_key(&keys))?;
            state.awaited.contains(&key).then_some((key, down))
        });
        let began = keys.clone().find(|(_, down)| down.began);
        let began = began.map(|(key, _)| key);
        let down: BTreeSet<(usize, bool)> = keys.map(|(key, down)| (key, down.held)).collect();
        let drawn = state.drawn(&down);
        let recorded = |known: &&Known| known.recording == place.recording;
        let by_all = |known: &&Known| recorded(known) && known.down == down;
        let by_the_drawn = |known: &&Known| recorded(known) && state.drawn(&known.down) == drawn;
        let by_this_key = |known: &&Known| by_all(known) && known.began == began;
        let began = |known: &&Known| {
            let by_command = known.by_command;
            by_command.is_none_or(|by_command| by_command == place.origin.by_command)
        };
        let found = state.answers(*at, |known| by_this_key(known) && began(known));
        let found = found.or_else(|| state.answers(*at, |known| by_all(known) && began(known)));
        let found = found.or_else(|| state.answers(*at, by_all));
        let found =
            found.or_else(|| state.answers(*at, |known| by_the_drawn(known) && began(known)));
        let found = found.or_else(|| state.answers(*at, by_the_drawn));
        found.unwrap_or_else(|| first_lacking(exit, place.recording.into()).is_none())
    }

    /// Whether `exit` runs in some place of its state: not where it lacks
    /// something in every one. One whose event never happens lacks nothing.
    pub fn runs_somewhere(&self, exit: &Exit) -> bool {
        if self.stopped.contains_key(&exit.id) {
            return false;
        }
        let state = self.states.get(&exit.from).zip(self.exits.get(&exit.id));
        let found = state.and_then(|(state, at)| state.answers(*at, |_| true));
        found.unwrap_or(true)
    }

    /// Every box that doesn't run, once for each place of the picture it
    /// doesn't run in.
    pub fn not_running(&self) -> &[NotRunning] {
        &self.not_running
    }

    #[cfg(test)]
    fn arrivals(&self) -> usize {
        let states = self.states.values();
        states.map(|state| state.arrivals.len()).sum()
    }
}

/// Whether `exit` is a press that stays at rest and records nothing, not even
/// something it ends itself.
pub(super) fn stays_at_rest(exit: &Exit) -> bool {
    let mut steps = exit.steps.iter();
    (exit.on == On::Press && exit.from == REST && exit.to == REST)
        && !steps.any(|step| {
            use Action::{StartInstruction, StartRecording, StartSecret};
            matches!(step.action, StartRecording | StartSecret | StartInstruction)
        })
}

/// Whether an exit that leads there runs.
fn runs(leads: &Leads, good: &[bool]) -> bool {
    match leads {
        Leads::Rest | Leads::Further => true,
        Leads::To(to) => good[*to],
        Leads::Lacks(_) => false,
    }
}

/// A workflow made ready to be followed.
struct Boxes<'w> {
    exits: &'w [Exit],
    stopped: &'w Stopped,
    /// Whether the press of these keys can begin a recording secretly.
    hides: &'w dyn Fn(&str) -> bool,
    down: Down,
    /// The key each exit names, by its place in [`Down::keys`].
    key_of: Vec<Option<usize>>,
    /// The exits of each state, but those that say that it ignores the key.
    out: HashMap<u32, Vec<usize>>,
    /// The keys a state has a box for the release of.
    released: HashMap<u32, BTreeSet<usize>>,
    awaited: HashMap<u32, BTreeSet<usize>>,
}

impl<'w> Boxes<'w> {
    fn of(workflow: &'w Workflow, stopped: &'w Stopped, hides: &'w dyn Fn(&str) -> bool) -> Self {
        let down = Down::of(workflow);
        let waited_for = WaitedFor::until_rest(workflow);
        let exits = workflow.exits.iter();
        let key_of: Vec<Option<usize>> = exits.map(|exit| down.key(named(exit)?)).collect();
        let mut out: HashMap<u32, Vec<usize>> = HashMap::from([(REST, Vec::new())]);
        let mut released: HashMap<u32, BTreeSet<usize>> = HashMap::new();
        for (at, exit) in workflow.exits.iter().enumerate() {
            out.entry(exit.to).or_default();
            let here = out.entry(exit.from).or_default();
            if !(exit.on == On::Press && rules().ignores(exit)) {
                here.push(at);
            }
            if exit.on == On::Release {
                released.entry(exit.from).or_default().extend(key_of[at]);
            }
        }
        let awaited = |state: &u32| {
            let keys = down.keys.iter().enumerate();
            let awaited = keys.filter(|(_, key)| waited_for.is_key(*state, key));
            (*state, awaited.map(|(at, _)| at).collect())
        };
        let awaited = out.keys().map(awaited).collect();
        Self {
            exits: &workflow.exits,
            stopped,
            hides,
            down,
            key_of,
            out,
            released,
            awaited,
        }
    }

    /// Whether the exit `at` counts as a way from `from` to rest.
    fn is_way(&self, from: &Arrival, at: usize) -> bool {
        !self.drops(at) && (!from.by_key || self.exits[at].on != On::Command)
    }

    /// Whether the exit `at` drops the recording.
    fn drops(&self, at: usize) -> bool {
        let mut steps = self.exits[at].steps.iter();
        steps.any(|step| step.action == Action::DiscardRecording)
    }

    /// Whether the exit `by`, the release of `key` in `from`, drops what that
    /// key recorded, and the person saw it being recorded.
    fn drops_its_own(&self, from: &Arrival, key: usize, by: usize) -> bool {
        let shows = || {
            let pressed = from.held.get(&key);
            from.recording != Recording::Secret
                || pressed.is_some_and(|pressed| !(self.hides)(&pressed.name))
        };
        from.began == Some(key) && self.drops(by) && shows()
    }

    fn has_release(&self, state: u32, key: usize) -> bool {
        let released = self.released.get(&state);
        released.is_some_and(|released| released.contains(&key))
    }

    /// Where the exit `at` leads from `from`: to rest, to another arrival, or
    /// nowhere; `None` where its event can't happen.
    fn after(&self, from: &Arrival, at: usize) -> Option<Result<Option<Arrival>, Lacks>> {
        let (exit, key) = (&self.exits[at], self.key_of[at]);
        let stopped = self.stopped.get(&exit.id);
        // Its event may be one nobody can read.
        if let Some(lacks @ Lacks::Fault { .. }) = stopped {
            return Some(Err(lacks.clone()));
        }
        let is_down = key.is_some_and(|key| from.held.contains_key(&key));
        let mut all_up = false;
        let can = match &exit.on {
            On::Press if exit.keys.as_deref().map(str::trim) == Some(OTHER_KEY) => true,
            On::Press => key.is_some() && !is_down,
            On::Release => is_down,
            On::Time => is_down && key.is_some_and(|key| !from.passed.contains(&key)),
            On::Command => true,
            On::Unknown(name) => {
                let every_key = rules().happens(name, from.recording)?;
                all_up = every_key == Some(KeyIs::Up);
                true
            }
        };
        if !can {
            return None;
        }
        let mut held = self.down.moved(&from.held, exit)?;
        if all_up {
            held.clear();
        }
        let (mut passed, mut loose) = (from.passed.clone(), from.loose.clone());
        if let (On::Press | On::Time, Some(key)) = (&exit.on, key) {
            loose.remove(&key);
            passed.remove(&key);
            passed.extend((exit.on == On::Time).then_some(key));
        }
        let recording = match recorded_after(exit, from) {
            Ok(recording) => recording,
            Err(lacks) => return Some(Err(lacks)),
        };
        if let Some(lacks) = stopped {
            return Some(Err(lacks.clone()));
        }
        let (by_key, began) = match from.recording {
            Recording::None => (exit.on != On::Command, key),
            _ => (from.by_key, from.began),
        };
        let state = exit.to;
        if state != REST {
            held.retain(|key, _| self.awaited[&state].contains(key));
            let keys = held.keys().copied();
            loose.extend(keys.filter(|key| !self.has_release(state, *key)));
            loose.retain(|key| held.contains_key(key));
            passed.retain(|key| held.contains_key(key));
            let records = recording != Recording::None;
            return Some(Ok(Some(Arrival {
                state,
                recording,
                by_key: by_key && records,
                began: began.filter(|key| records && held.contains_key(key)),
                held,
                passed,
                loose,
            })));
        }
        if recording != Recording::None {
            let (state, keys) = (from.state, Vec::new());
            return Some(Err(Lacks::EndOfRecording { state, keys }));
        }
        held.retain(|key, _| !loose.contains(key) && !rules().at_rest(KeyIs::Down));
        if held.is_empty() || stays_at_rest(exit) {
            return Some(Ok(None));
        }
        let keys = held.into_values().map(|pressed| pressed.name).collect();
        let exit = exit.id.clone();
        Some(Err(Lacks::DownAtRest { keys, exit }))
    }

    /// `arrival` as the picture shows it.
    fn shown(&self, arrival: &Arrival) -> Shown {
        let held = arrival.held.iter();
        let drawn = held.filter(|(key, _)| self.has_release(arrival.state, **key));
        let mut names: Vec<String> = drawn.map(|(_, pressed)| pressed.name.clone()).collect();
        names.sort();
        (arrival.state, arrival.recording.into(), names)
    }
}

/// What is recorded once the steps of `exit` were taken in `from`, or what is
/// missing for the first of them that lacks something, as the checks say.
fn recorded_after(exit: &Exit, from: &Arrival) -> Result<Recording, Lacks> {
    let recorded = match from.recording {
        Recording::None => Recorded::No,
        Recording::Secret => Recorded::Secret,
        Recording::Text | Recording::Instruction => Recorded::Shown,
    };
    let Some((step, need)) = first_lacking(exit, from.recording.into()) else {
        return Ok(phase_by_steps(exit, from.recording.into()).into());
    };
    Err(Lacks::Step {
        action: exit.steps[step].action.clone(),
        need,
        exit: exit.id.clone(),
        recorded,
    })
}

/// Every arrival from rest, by each exit whose event can happen and each key
/// that can go up, whether an exit is there for it or not: that one may turn
/// out not to run.
struct Arrivals {
    all: Vec<Arrival>,
    ways: Vec<Ways>,
}

impl Arrivals {
    fn of(boxes: &Boxes) -> Self {
        let rest = Arrival {
            state: REST,
            recording: Recording::None,
            by_key: false,
            began: None,
            held: Held::new(),
            passed: BTreeSet::new(),
            loose: BTreeSet::new(),
        };
        let mut index = HashMap::from([(rest.clone(), 0)]);
        let mut all = vec![rest];
        let mut ways: Vec<Ways> = Vec::new();
        while let Some(from) = all.get(ways.len()).cloned() {
            let mut add = |arrival: Arrival| {
                let next = all.len();
                match index.entry(arrival) {
                    Entry::Occupied(known) => Some(*known.get()),
                    Entry::Vacant(_) if next >= MOST_ARRIVALS => None,
                    Entry::Vacant(new) => {
                        all.push(new.key().clone());
                        new.insert(next);
                        Some(next)
                    }
                }
            };
            let mut out = Ways::default();
            for &at in &boxes.out[&from.state] {
                let leads = match boxes.after(&from, at) {
                    None => continue,
                    Some(Err(lacks)) => Leads::Lacks(lacks),
                    Some(Ok(None)) => Leads::Rest,
                    Some(Ok(Some(to))) if to.held.len() > MOST_HELD => Leads::Further,
                    Some(Ok(Some(to))) => add(to).map_or(Leads::Further, Leads::To),
                };
                out.exits.push((at, leads));
            }
            for &key in from.held.keys() {
                let mut without = from.clone();
                without.held.remove(&key);
                without.passed.remove(&key);
                without.loose.remove(&key);
                without.began = without.began.filter(|began| *began != key);
                let by = |at: &&usize| {
                    boxes.exits[**at].on == On::Release && boxes.key_of[**at] == Some(key)
                };
                // Of several the one that runs.
                let by = boxes.out[&from.state].iter().filter(by).copied();
                let by = by.min_by_key(|at| boxes.stopped.contains_key(&boxes.exits[*at].id));
                if let Some(without) = add(without) {
                    out.ups.push(Up { key, by, without });
                }
            }
            ways.push(out);
        }
        // The states a recording runs in on some way there.
        let recorded = all.iter().filter(|at| at.recording != Recording::None);
        let recorded: HashSet<u32> = recorded.map(|at| at.state).collect();
        for (from, ways) in all.iter().zip(&mut ways) {
            for (_, leads) in &mut ways.exits {
                if let Leads::Lacks(Lacks::Step { recorded: here, .. }) = leads {
                    if *here == Recorded::No && recorded.contains(&from.state) {
                        *here = Recorded::OnOtherWays;
                    }
                }
            }
        }
        Self { all, ways }
    }

    /// Whether the exit `at` runs from `from`.
    fn runs(&self, from: usize, at: usize, good: &[bool]) -> bool {
        let mut exits = self.ways[from].exits.iter();
        exits.any(|(exit, leads)| *exit == at && runs(leads, good))
    }

    /// Whether the arrival after `up` is good, and no key drops there what is
    /// recorded as long as it is held.
    fn goes_on(&self, boxes: &Boxes, from: usize, up: &Up, good: &[bool]) -> bool {
        match up.by.filter(|by| self.runs(from, *by, good)) {
            Some(by) if boxes.drops_its_own(&self.all[from], up.key, by) => {
                let mut held = self.held_on(boxes, from, up.key);
                held.any(|(_, leads)| runs(leads, good))
            }
            Some(_) => true,
            None => good[up.without],
        }
    }

    /// The ways the hold time of `key` leads on from the arrival `from`.
    fn held_on<'a>(
        &'a self,
        boxes: &'a Boxes,
        from: usize,
        key: usize,
    ) -> impl Iterator<Item = &'a (usize, Leads)> {
        self.ways[from].exits.iter().filter(move |(at, _)| {
            let its_time = boxes.exits[*at].on == On::Time && boxes.key_of[*at] == Some(key);
            its_time && boxes.is_way(&self.all[from], *at)
        })
    }

    /// The ways drawn out of the arrival `from` that would have to lead on for
    /// the key of `up` to go up there ([`Self::goes_on`]): its release, or, where
    /// that one drops what the key recorded, its hold time.
    fn would_lead_on<'a>(
        &'a self,
        boxes: &'a Boxes,
        from: usize,
        up: &Up,
        good: &[bool],
    ) -> Vec<&'a (usize, Leads)> {
        match up.by {
            None => Vec::new(),
            Some(by) if self.runs(from, by, good) => self.held_on(boxes, from, up.key).collect(),
            Some(by) => {
                let exits = self.ways[from].exits.iter();
                exits.filter(|(at, _)| *at == by).collect()
            }
        }
    }

    /// Which arrivals are good.
    fn good(&self, boxes: &Boxes) -> Vec<bool> {
        let mut into: Vec<Vec<usize>> = vec![Vec::new(); self.all.len()];
        for (from, ways) in self.ways.iter().enumerate() {
            for (exit, leads) in &ways.exits {
                match leads {
                    Leads::To(to) if boxes.is_way(&self.all[from], *exit) => into[*to].push(from),
                    _ => {}
                }
            }
            for up in &ways.ups {
                into[up.without].push(from);
            }
        }
        let mut good = vec![true; self.all.len()];
        loop {
            // Backwards from rest.
            let mut leads_to_rest = vec![false; self.all.len()];
            leads_to_rest[0] = true;
            let mut open: Vec<usize> = vec![0];
            for (at, ways) in self.ways.iter().enumerate() {
                let mut exits = ways.exits.iter();
                let there = exits.any(|(exit, to)| {
                    matches!(to, Leads::Rest | Leads::Further) && boxes.is_way(&self.all[at], *exit)
                });
                if at != 0 && good[at] && there {
                    leads_to_rest[at] = true;
                    open.push(at);
                }
            }
            while let Some(at) = open.pop() {
                for &from in &into[at] {
                    if good[from] && !leads_to_rest[from] {
                        leads_to_rest[from] = true;
                        open.push(from);
                    }
                }
            }
            let stays = |at: usize| {
                let mut ups = self.ways[at].ups.iter();
                leads_to_rest[at] && ups.all(|up| self.goes_on(boxes, at, up, &good))
            };
            let next: Vec<bool> = (0..good.len()).map(stays).collect();
            if next == good {
                return good;
            }
            good = next;
        }
    }

    /// The arrivals come to from rest by the exits `takes` names, in their
    /// order; a key goes up without an exit where none of those is for it.
    fn reached(&self, takes: impl Fn(usize, usize) -> bool) -> Vec<usize> {
        let mut found = vec![0];
        let mut known = HashSet::from([0]);
        let mut next = 0;
        while let Some(&from) = found.get(next) {
            next += 1;
            let exits = self.ways[from].exits.iter();
            let by_exits = exits.filter_map(|(at, leads)| match leads {
                Leads::To(to) if takes(from, *at) => Some(*to),
                _ => None,
            });
            let ups = self.ways[from].ups.iter();
            let without = ups.filter(|up| !up.by.is_some_and(|by| takes(from, by)));
            let to = by_exits.chain(without.map(|up| up.without));
            found.extend(to.filter(|to| known.insert(*to)));
        }
        found
    }

    /// Every box that doesn't run, once for each place of the picture: that
    /// shows every way drawn, those that don't run too, and a state as one with
    /// a key down and up whose release it has no box for. A box that runs with
    /// one of them runs there; what the other lacks says the way into it.
    fn not_running(&self, boxes: &Boxes, good: &[bool], asked: &[usize]) -> Vec<NotRunning> {
        let drawn = self.reached(|_, _| true);
        let happens = drawn.iter().flat_map(|at| &self.ways[*at].exits);
        let happens: HashSet<usize> = happens.map(|(exit, _)| *exit).collect();
        // Those said already, and those that run there.
        let mut known: HashSet<(usize, Shown)> = HashSet::new();
        // What runs for a recording a command began says nothing of one a key
        // began.
        let mut by_a_key = HashSet::new();
        let by_command = |at: &&usize| self.all[**at].by_command() == Some(true);
        let (last, first): (Vec<&usize>, _) = asked.iter().partition(by_command);
        for &at in first.into_iter().chain(last) {
            let place = boxes.shown(&self.all[at]);
            let began = self.all[at].by_command();
            for (exit, leads) in &self.ways[at].exits {
                let here = (*exit, place.clone());
                if began == Some(false) {
                    by_a_key.insert(here.clone());
                }
                if runs(leads, good) && !(began == Some(true) && by_a_key.contains(&here)) {
                    known.insert(here);
                }
            }
        }
        let mut found = Vec::new();
        for &at in &drawn {
            let place = boxes.shown(&self.all[at]);
            let (state, phase, ref down) = place;
            let mut say = |exit: usize, lacks: Vec<Lacks>| {
                if known.insert((exit, place.clone())) {
                    found.push(NotRunning {
                        id: boxes.exits[exit].id.clone(),
                        state,
                        down: down.clone(),
                        phase,
                        lacks,
                    });
                }
            };
            for (exit, leads) in &self.ways[at].exits {
                match leads {
                    Leads::Lacks(lacks) => say(*exit, vec![lacks.clone()]),
                    Leads::To(to) if !good[*to] => {
                        say(*exit, self.lacking(boxes, (at, *exit), *to, good))
                    }
                    _ => {}
                }
            }
            for &exit in &boxes.out[&state] {
                if !happens.contains(&exit) {
                    say(exit, vec![Lacks::NeverHappens]);
                }
            }
        }
        // The picture shows a state nothing leads to with no key down.
        let come_to: HashSet<u32> = drawn.iter().map(|at| self.all[*at].state).collect();
        for (at, exit) in boxes.exits.iter().enumerate() {
            if !come_to.contains(&exit.from) && boxes.out[&exit.from].contains(&at) {
                found.push(NotRunning {
                    id: exit.id.clone(),
                    state: exit.from,
                    down: Vec::new(),
                    phase: StatePhase::Idle,
                    lacks: vec![Lacks::NobodyComes],
                });
            }
        }
        found
    }

    /// What the arrival `at`, which isn't good and which `by`, an exit out of
    /// another, leads to, lacks: what the nearest ones from there on do.
    fn lacking(&self, boxes: &Boxes, by: (usize, usize), at: usize, good: &[bool]) -> Vec<Lacks> {
        // An arrival leaves out a key nothing waits for; which one is down
        // where nothing leads on says the way there.
        let down_after = |from: usize, held: &Held, exit: usize| {
            let mut held = held.clone();
            held.retain(|key, _| boxes.has_release(self.all[from].state, *key));
            let moved = boxes.down.moved(&held, &boxes.exits[exit]);
            moved.unwrap_or_default()
        };
        let nothing_ends = |at: usize, down: &Held, goes_on: bool| {
            let Arrival {
                state, recording, ..
            } = self.all[at];
            let down = down
                .iter()
                .filter(|(key, _)| !boxes.has_release(state, **key));
            let keys: Vec<String> = down.map(|(_, pressed)| pressed.name.clone()).collect();
            // A recording's boxes there may wait for the release of other keys.
            let waits = recording == Recording::None || !boxes.out[&state].is_empty();
            match recording {
                _ if waits && !goes_on && !keys.is_empty() => Lacks::Release { keys, state },
                Recording::None => Lacks::WayToRest { state },
                _ => Lacks::EndOfRecording { state, keys },
            }
        };
        let mut known = HashSet::from([at]);
        let first = down_after(by.0, &self.all[by.0].held, by.1);
        let mut level = VecDeque::from([(at, first)]);
        while !level.is_empty() {
            let mut found: Vec<Lacks> = Vec::new();
            let mut next = VecDeque::new();
            for (from, held) in level {
                let ways = &self.ways[from];
                let leads_on = |(exit, leads): &&(usize, Leads)| {
                    *leads != Leads::To(from) && boxes.is_way(&self.all[from], *exit)
                };
                let exits: Vec<_> = ways.exits.iter().filter(leads_on).collect();
                if exits.is_empty() {
                    // One that leads back into its state goes on for ever.
                    found.push(nothing_ends(from, &held, !ways.exits.is_empty()));
                }
                // Where one leads on, it is a key going up that nothing does for.
                let one_runs = exits.iter().any(|(_, leads)| runs(leads, good));
                let ups = ways.ups.iter().filter(|_| one_runs);
                let ups: Vec<&Up> = ups
                    .filter(|up| !self.goes_on(boxes, from, up, good))
                    .collect();
                let mut keys: Vec<String> = Vec::new();
                let mut wanted = if ups.is_empty() { exits } else { Vec::new() };
                for up in &ups {
                    let would = self.would_lead_on(boxes, from, up, good);
                    match up.by {
                        None => keys.push(self.all[from].held[&up.key].name.clone()),
                        Some(by) if would.is_empty() => {
                            let exit = boxes.exits[by].id.clone();
                            found.push(Lacks::OnlyDrops { exit });
                        }
                        Some(_) => wanted.extend(would),
                    }
                }
                for (exit, leads) in wanted {
                    match leads {
                        Leads::Lacks(lacks) if !one_runs || !ups.is_empty() => {
                            found.push(lacks.clone())
                        }
                        Leads::To(to) if known.insert(*to) && !good[*to] => {
                            next.push_back((*to, down_after(from, &held, *exit)));
                        }
                        _ => {}
                    }
                }
                if !keys.is_empty() {
                    let state = self.all[from].state;
                    found.push(Lacks::Release { keys, state });
                }
            }
            let mut once: Vec<Lacks> = Vec::new();
            for lacks in found {
                if !once.contains(&lacks) {
                    once.push(lacks);
                }
            }
            if !once.is_empty() {
                return once;
            }
            level = next;
        }
        // Nothing further on says it: what one of its boxes lacks does.
        let mut exits = self.ways[at].exits.iter();
        let lacks = exits.find_map(|(_, leads)| match leads {
            Leads::Lacks(lacks) => Some(lacks.clone()),
            _ => None,
        });
        vec![lacks.unwrap_or_else(|| nothing_ends(at, &Held::new(), true))]
    }
}

#[cfg(test)]
mod tests;

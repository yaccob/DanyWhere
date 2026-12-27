//! A workflow unfolded by the keys down, as the page "Workflow" draws it
//! (the drawing approved on 2026-12-16, `issue-177-B.svg`): one state per
//! circle and keys down, each way out of it a transition with the event,
//! the key that moves and the steps, to another state or back to rest.
//!
//! It is derived from the run ([`super::run::step`]), never worked out a
//! second time: the keys are played from rest as a keyboard has them, a
//! combination's modifiers down while its main key is, a key pressed then
//! reported with them, a modifier going up alone as an event of its own,
//! and each hold time passing when the run says it is next. What the run
//! does is drawn, by these rules:
//! - a press that does nothing, or leaves its circle as it is and does
//!   nothing, isn't drawn;
//! - a key down for which its circle has no release goes up all the same,
//!   back to the same circle without it, and does nothing;
//! - a key handed on to the app in front (a step, or the exit for any other
//!   key) is that app's from then on, and the drawing follows it no further;
//!   where that makes too many runs, since every key handed on may be down or
//!   up in each, in any order, a run forgets those no circle ahead waits for
//!   ([`runs_drawn`]);
//! - a way back to rest ends there (the drawing's ball), whatever keys are
//!   still down;
//! - a modifier going up alone changes nothing the drawing shows (519 a),
//!   so the runs before and after it are one state, which has the ways out
//!   of both;
//! - runs that show the same circle and keys and go on alike are one state;
//!   runs that show the same but go on otherwise (a hold time that already
//!   passed, or that passes before another one) are states of their own;
//! - the commands from outside aren't drawn, as the drawing left them out
//!   (they start a recording at rest and end it where it shows).
//!
//! A state carries its keys down twice: as the workflow names them, and as
//! their main keys alone, since a combination ends with its main key. A
//! transition names the key that moves, and apart from it its main key and
//! the modifiers that count for it: those of the combination a press is
//! taken by; none for a release or a hold time, which go by the main key.
//!
//! The window lays it out and names the keys; nothing of it is worked out
//! there a second time.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use serde::Serialize;
use specta::Type;

use super::keys::{same_key, Keys};
use super::model::{Action, Exit, On, Step, Workflow, OTHER_KEY, REST};
use super::registration::{registered_beside, BesideHeld};
use super::run::{next_due_with, step_with, Event, Exits, Held, Position, Ran};
use crate::append_text::KeyPlatform;
use crate::key_combo::{Hotkey, Modifiers};
use crate::settings::KeyboardImplementation;

/// At most this many keys down at once, and this many runs played: a
/// person has ten fingers, and a workflow a page made is far smaller.
const MOST_HELD: usize = 6;
const MOST_RUNS: usize = 100_000;
/// At most this many runs that remember every key handed on to the app in
/// front ([`runs_drawn`]).
const MOST_REMEMBERING: usize = 1_000;
/// The run's moments: far from zero, so a hold time can lie behind one.
const NOW_MS: u64 = 1_000_000;
/// Keys for "any other key": the first one the workflow doesn't name.
const OTHER_KEYS: [&str; 4] = ["f19", "f18", "f17", "f16"];
/// The modifiers that may go up alone, by the names a release reports.
const MODIFIERS: [&str; 5] = ["ctrl", "shift", "option", "command", "fn"];

/// The unfolded workflow.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct WorkflowDiagram {
    /// The states, rest with no key down first.
    pub states: Vec<WorkflowState>,
    /// Every way out of a state, in the order the states were found and
    /// their circles' exits are listed.
    pub transitions: Vec<WorkflowTransition>,
}

/// A circle with the keys down in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct WorkflowState {
    pub circle: u32,
    /// The keys down, as the workflow names them, in their order.
    pub held: Vec<String>,
    /// The main keys of `held`, in the same order: what is down for the
    /// workflow, since a combination ends with its main key. A key of
    /// modifiers only (⌥ right, Fn) is its own main key.
    pub main_keys: Vec<String>,
}

/// What moves a transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowMoves {
    /// `keys` go down; [`OTHER_KEY`] is any key the circle names no exit for.
    Press,
    /// `keys` go up.
    Release,
    /// `keys` have been down for the hold time.
    Time,
}

/// One way out of a state.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct WorkflowTransition {
    /// The index of the state it leaves.
    pub from: u32,
    pub on: WorkflowMoves,
    /// The key that moves, as the workflow names it.
    pub keys: String,
    /// The main key of `keys`: the key that moves.
    pub main_key: String,
    /// The modifiers that count for it (`ctrl`, `shift`, `option`,
    /// `command`, `fn`): those of the combination a press is taken by;
    /// none for a release or a hold time.
    pub modifiers: Vec<String>,
    /// The index of the state it leads to; none for rest.
    pub to: Option<u32>,
    /// The exit it takes; none for a key that goes up where its circle
    /// waits for no release.
    pub exit: Option<String>,
    pub steps: Vec<WorkflowStep>,
}

/// A step as the drawing names it: its action and the parameters it sets.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Type)]
pub struct WorkflowStep {
    /// The action's name in the file (`post_process`, `insert`, …).
    pub action: String,
    pub prompt_id: Option<String>,
    pub earlier_dictations: Option<bool>,
    pub text: Option<String>,
    pub key: Option<String>,
    /// Its own values of the workflow's defaults (`Step::values`), by name
    /// in their order, each value as JSON text, so the picture says where
    /// a step differs (W11).
    pub values: Vec<WorkflowStepValue>,
}

/// One of a step's own values: the field's name and its value as JSON.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Type)]
pub struct WorkflowStepValue {
    pub name: String,
    pub json: String,
}

impl WorkflowStep {
    fn of(step: &Step) -> Self {
        Self {
            action: step.action.name().to_string(),
            prompt_id: step.prompt_id.clone(),
            earlier_dictations: step.earlier_dictations,
            text: step.text.clone(),
            key: step.key.clone(),
            values: step
                .values
                .iter()
                .map(|(name, value)| WorkflowStepValue {
                    name: name.clone(),
                    json: value.to_string(),
                })
                .collect(),
        }
    }
}

fn hotkey(combo: &str) -> Option<Hotkey> {
    combo.trim().parse::<Hotkey>().ok()
}

fn modifiers_of(combo: &str) -> Modifiers {
    hotkey(combo).map_or(Modifiers::empty(), |hotkey| hotkey.modifiers)
}

/// The main key of `combo`, spelled as the workflow spells keys; a
/// combination of modifiers only, and [`OTHER_KEY`], as they are.
pub(super) fn main_key(combo: &str) -> String {
    match hotkey(combo) {
        Some(Hotkey { key: Some(key), .. }) => Hotkey {
            modifiers: Modifiers::empty(),
            key: Some(key),
        }
        .to_handy_string_for(true),
        _ => combo.trim().to_string(),
    }
}

/// The modifiers of `combo` by kind, as [`MODIFIERS`] names them; none for
/// a combination of modifiers only, which is a key of its own.
fn modifier_names(combo: &str) -> Vec<String> {
    match hotkey(combo) {
        Some(hotkey) if hotkey.key.is_some() => MODIFIERS
            .iter()
            .filter(|name| hotkey.modifiers.intersects(modifiers_of(name)))
            .map(|name| name.to_string())
            .collect(),
        _ => Vec::new(),
    }
}

/// `combo` as the system reports its press while the modifiers `down` are.
fn reported_with(combo: &str, down: Modifiers) -> String {
    match hotkey(combo) {
        Some(pressed) => Hotkey {
            modifiers: pressed.modifiers | down,
            key: pressed.key,
        }
        .to_handy_string_for(true),
        None => combo.trim().to_string(),
    }
}

/// A run from rest, as the drawing plays it: its position, which of its
/// keys down went on to the app in front (the drawing follows them no
/// further), the modifiers that went up alone while their main key stays
/// down, and the moment of its last event.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Played {
    position: Position,
    gone: Vec<bool>,
    up: Modifiers,
    now: u64,
}

impl Played {
    fn rest() -> Self {
        Self {
            position: Position::rest(),
            gone: Vec::new(),
            up: Modifiers::empty(),
            now: NOW_MS,
        }
    }

    fn followed(&self) -> impl Iterator<Item = &Held> {
        self.position
            .held
            .iter()
            .zip(&self.gone)
            .filter(|(_, gone)| !**gone)
            .map(|(held, _)| held)
    }

    /// What the drawing shows of it: the circle and the keys down it
    /// follows, by the names the workflow gives them, sorted.
    fn seen(&self) -> (u32, Vec<String>) {
        let mut held: Vec<String> = self.followed().map(|held| held.named.clone()).collect();
        held.sort();
        (self.position.circle, held)
    }

    /// The modifiers down: those of the keys down it follows, but the ones
    /// that went up alone.
    fn modifiers_down(&self) -> Modifiers {
        self.followed()
            .fold(Modifiers::empty(), |down, held| {
                down | modifiers_of(&held.keys)
            })
            .difference(self.up)
    }

    /// The modifiers down that may go up alone: those of a combination with
    /// a main key, but not one that is a key down of its own (⌥ right, Fn).
    fn modifiers_to_lift(&self) -> Modifiers {
        let (mut with_main, mut alone) = (Modifiers::empty(), Modifiers::empty());
        for held in self.followed() {
            match hotkey(&held.keys) {
                Some(hotkey) if hotkey.key.is_some() => with_main |= hotkey.modifiers,
                Some(hotkey) => alone |= hotkey.modifiers,
                None => {}
            }
        }
        let lift = with_main.difference(self.up);
        MODIFIERS
            .iter()
            .map(|name| modifiers_of(name))
            .filter(|kind| lift.intersects(*kind) && !alone.intersects(*kind))
            .fold(Modifiers::empty(), |all, kind| all | (lift & kind))
    }

    /// In a circle without a recording a key still down is followed only
    /// where the circle waits for its release or its hold time, as at rest,
    /// where none is: else each such circle would be drawn once per key that
    /// may still be down from the box that led there.
    fn forget_unwaited_for(&mut self, workflow: &Workflow) {
        let circle = self.position.circle;
        let waits: Vec<bool> = self
            .position
            .held
            .iter()
            .map(|held| {
                workflow.exits_from(circle).any(|exit| {
                    matches!(exit.on, On::Release | On::Time)
                        && exit
                            .keys
                            .as_deref()
                            .is_some_and(|keys| same_key(keys, &held.keys))
                })
            })
            .collect();
        let mut at = waits.iter();
        self.position.held.retain(|_| at.next() == Some(&true));
        let mut at = waits.iter();
        self.gone.retain(|_| at.next() == Some(&true));
        if self.position.held.is_empty() {
            self.up = Modifiers::empty();
        }
    }

    /// Forgets the keys that went on to the app in front and that nothing
    /// ahead waits for. The ways out stay the same: the drawing neither shows
    /// such a key nor plays its release, and it may be pressed anew.
    fn forget_gone(&mut self, waits: &mut Waits) {
        let circle = self.position.circle;
        let held = std::mem::take(&mut self.position.held);
        let gone = std::mem::take(&mut self.gone);
        for (held, gone) in held.into_iter().zip(gone) {
            if !gone || waits.ahead(circle, &held.keys) {
                self.position.held.push(held);
                self.gone.push(gone);
            }
        }
    }

    /// `combo` as the system reports its press now: with the modifiers down.
    fn reported(&self, combo: &str) -> String {
        reported_with(combo, self.modifiers_down())
    }

    /// The same run with its moments moved so that two runs that differ
    /// only in when their keys went down are one: the running hold times
    /// keep their order, and one that passed by now (in a circle that
    /// doesn't wait for it) stays passed. A hold time is the workflow's.
    fn canonical(mut self, hold_ms: u64) -> Self {
        let mut running: Vec<usize> = (0..self.position.held.len())
            .filter(|at| !self.position.held[*at].passed)
            .collect();
        running.sort_by_key(|at| self.position.held[*at].since_ms);
        let count = running.len() as u64;
        for (rank, at) in running.into_iter().enumerate() {
            let held = &mut self.position.held[at];
            let overdue = held.since_ms + hold_ms <= self.now;
            // A hold time still running went down a moment ago, so that it
            // passes only once the run plays it, however short it is (the
            // settings offer 100 ms).
            held.since_ms = if overdue {
                NOW_MS - hold_ms - 100 + rank as u64
            } else {
                NOW_MS - count + rank as u64
            };
        }
        for held in self.position.held.iter_mut().filter(|held| held.passed) {
            held.since_ms = 0;
        }
        self.now = NOW_MS;
        self
    }
}

/// Which keys handed on a run still has to know to be down: those whose
/// release or hold time a circle waits for, the run's or one the exits lead
/// to from there before the key is pressed anew or the way ends at rest.
struct Waits<'w> {
    /// The exits that leave another circle than rest, with their keys read.
    exits: Vec<(&'w Exit, Option<Keys>)>,
    /// The circles where it does, by the key as it was reported.
    circles: HashMap<String, HashSet<u32>>,
    /// Every key counts as waited for, wherever the run is.
    every: bool,
}

impl<'w> Waits<'w> {
    fn of(workflow: &'w Workflow) -> Self {
        let exits = workflow.exits.iter().filter(|exit| exit.from != REST);
        Self {
            exits: exits
                .map(|exit| (exit, exit.keys.as_deref().and_then(Keys::of)))
                .collect(),
            circles: HashMap::new(),
            every: false,
        }
    }

    fn every() -> Self {
        Self {
            exits: Vec::new(),
            circles: HashMap::new(),
            every: true,
        }
    }

    fn ahead(&mut self, circle: u32, keys: &str) -> bool {
        if self.every {
            return true;
        }
        if !self.circles.contains_key(keys) {
            let circles = self.circles_for(keys);
            self.circles.insert(keys.to_string(), circles);
        }
        self.circles[keys].contains(&circle)
    }

    fn circles_for(&self, keys: &str) -> HashSet<u32> {
        let mut circles: HashSet<u32> = HashSet::new();
        // The ways on which the key stays as it is, by where they lead.
        let mut into: HashMap<u32, Vec<u32>> = HashMap::new();
        let keys = Keys::of(keys);
        for (exit, own) in &self.exits {
            let its = match (own, &keys) {
                (Some(own), Some(keys)) => own.same_key(keys),
                _ => false,
            };
            if its && matches!(exit.on, On::Release | On::Time) {
                circles.insert(exit.from);
            }
            if !(its && exit.on == On::Press) {
                into.entry(exit.to).or_default().push(exit.from);
            }
        }
        let mut todo: Vec<u32> = circles.iter().copied().collect();
        while let Some(circle) = todo.pop() {
            for from in into.get(&circle).into_iter().flatten() {
                if circles.insert(*from) {
                    todo.push(*from);
                }
            }
        }
        circles
    }
}

/// An event the drawing plays.
#[derive(Clone, Debug, PartialEq)]
enum Ev {
    /// A key goes down, reported with the modifiers down.
    Press(String),
    /// A key down goes up, as it was reported.
    Release(String),
    /// A modifier goes up alone while its main key stays down.
    ModifierUp(&'static str),
    /// The next hold time passes.
    Tick,
    /// A command comes from outside.
    Command(String),
}

/// One `event` in `played`, as the run takes it.
fn play_one<'w>(exits: &mut Exits<'w>, played: &Played, event: &Ev) -> (Ran<'w>, Played) {
    let mut now = played.now + 1;
    let ran = match event {
        Ev::Press(combo) => step_with(
            exits,
            &played.position,
            Event::Press(&played.reported(combo)),
            now,
        ),
        Ev::Release(combo) => step_with(exits, &played.position, Event::Release(combo), now),
        Ev::ModifierUp(name) => step_with(exits, &played.position, Event::Release(name), now),
        Ev::Command(name) => step_with(exits, &played.position, Event::Command(name), now),
        Ev::Tick => {
            now = next_due_with(exits, &played.position)
                .unwrap_or(played.now)
                .max(played.now);
            step_with(exits, &played.position, Event::Tick, now)
        }
    };
    let old = &played.position.held;
    let was = |held: &Held| {
        old.iter()
            .position(|before| before.keys == held.keys && before.since_ms == held.since_ms)
    };
    let mut gone: Vec<bool> = ran
        .position
        .held
        .iter()
        .map(|held| was(held).is_some_and(|at| played.gone[at]))
        .collect();
    for exit in &ran.taken {
        if exit.on == On::Press && exit.keys.as_deref() == Some(OTHER_KEY) {
            for (at, held) in ran.position.held.iter().enumerate() {
                if was(held).is_none() {
                    gone[at] = true;
                }
            }
        }
        for step in &exit.steps {
            let Some(key) = step
                .key
                .as_deref()
                .filter(|key| step.action == Action::PassKey && *key != OTHER_KEY)
            else {
                continue;
            };
            for (at, held) in ran.position.held.iter().enumerate() {
                if same_key(&held.named, key) {
                    gone[at] = true;
                }
            }
        }
    }
    let mut up = played.up;
    match event {
        Ev::ModifierUp(name) => up |= modifiers_of(name),
        Ev::Press(combo) => up = up.difference(modifiers_of(combo)),
        _ => {}
    }
    let mut after = Played {
        position: ran.position.clone(),
        gone,
        up,
        now,
    };
    // A modifier no key down has any more is simply up.
    let down = after.followed().fold(Modifiers::empty(), |down, held| {
        down | modifiers_of(&held.keys)
    });
    after.up = after.up.intersection(down);
    (ran, after)
}

/// `events` in `played` one after the other: the exits taken by all, and
/// the run after the last.
fn play<'w>(exits: &mut Exits<'w>, played: &Played, events: &[Ev]) -> (Ran<'w>, Played) {
    let mut played = played.clone();
    let mut ran = Ran {
        taken: Vec::new(),
        refused: None,
        position: played.position.clone(),
    };
    for event in events {
        let (one, after) = play_one(exits, &played, event);
        ran.taken.extend(one.taken.iter().copied());
        ran.refused = ran.refused.or(one.refused);
        ran.position = one.position;
        played = after;
    }
    (ran, played)
}

/// A press of `combo` in `played`: a key that went on to the app in front
/// and is the same key goes up unseen first.
fn press(played: &Played, combo: &str) -> Vec<Ev> {
    let mut events: Vec<Ev> = played
        .position
        .held
        .iter()
        .zip(&played.gone)
        .filter(|(held, gone)| **gone && same_key(&held.keys, combo))
        .map(|(held, _)| Ev::Release(held.keys.clone()))
        .collect();
    events.push(Ev::Press(combo.to_string()));
    events
}

/// The combinations a press may come as in `circle`: each its exits name,
/// each a system registers there with a held key's modifiers added, and a
/// key none of them names.
fn presses_in(workflow: &Workflow, held: &BesideHeld, circle: u32, other: &str) -> Vec<String> {
    let mut combos: Vec<String> = Vec::new();
    let mut add = |combo: String| {
        if !combos.contains(&combo) {
            combos.push(combo);
        }
    };
    for exit in workflow
        .exits_from(circle)
        .filter(|exit| exit.on == On::Press)
    {
        let keys = exit.keys.as_deref().unwrap_or_default().trim();
        add(if keys == OTHER_KEY { other } else { keys }.to_string());
    }
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        for library in [
            KeyboardImplementation::HandyKeys,
            KeyboardImplementation::Tauri,
        ] {
            for registered in registered_beside(workflow, held, circle, platform, library) {
                add(registered.combo);
            }
        }
    }
    add(other.to_string());
    combos
}

/// Whether a hold time is due in `played`, which the run plays before
/// anything else.
fn is_due(exits: &mut Exits, played: &Played) -> bool {
    next_due_with(exits, &played.position).is_some_and(|due| due <= played.now + 1)
}

/// Whether the drawing leaves a press out that takes `exit`: it takes none,
/// or one that stays in its circle and does nothing.
fn does_nothing(exit: Option<&Exit>) -> bool {
    exit.is_none_or(|exit| exit.to == exit.from && exit.steps.is_empty())
}

/// The events played in `played`: once a hold time is due, only it; else a
/// press of every combination [`presses_in`] names that does something, once
/// where several are reported alike with the modifiers down, the release of
/// every key down the drawing follows and of each modifier down alone, and
/// the next hold time.
fn events(exits: &mut Exits, played: &Played, presses: &[String]) -> Vec<Vec<Ev>> {
    if is_due(exits, played) {
        return vec![vec![Ev::Tick]];
    }
    let mut events: Vec<Vec<Ev>> = Vec::new();
    if played.followed().count() < MOST_HELD {
        let (circle, down) = (played.position.circle, played.modifiers_down());
        let mut reported = HashSet::new();
        for combo in presses {
            let pressed = reported_with(combo, down);
            if reported.contains(&pressed) {
                continue;
            }
            let press = press(played, combo);
            // The release of a key handed on may do something before it.
            if press.len() > 1 || !does_nothing(exits.pressed(circle, &pressed)) {
                events.push(press);
            }
            reported.insert(pressed);
        }
    }
    events.extend(
        played
            .followed()
            .map(|held| vec![Ev::Release(held.keys.clone())]),
    );
    let down = played.modifiers_to_lift();
    events.extend(
        MODIFIERS
            .iter()
            .filter(|name| down.intersects(modifiers_of(name)))
            .map(|name| vec![Ev::ModifierUp(name)]),
    );
    if next_due_with(exits, &played.position).is_some() {
        events.push(vec![Ev::Tick]);
    }
    events
}

/// A way out of a run as the drawing shows it, but its target.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Label {
    /// Where its exit stands in the workflow; after every exit for a key
    /// that goes up where no exit waits for it.
    order: usize,
    on: WorkflowMoves,
    keys: String,
    exit: Option<String>,
    steps: Vec<WorkflowStep>,
}

/// A way out of a run.
enum Way {
    /// Nothing the drawing shows changes: a modifier went up alone.
    Unseen(usize),
    /// A drawn way, to a run or to rest.
    Drawn(Label, Option<usize>),
}

/// The label of the one exit `ran` took, or of the key that went up
/// without an exit: none where the drawing leaves it out.
fn label_of(workflow: &Workflow, ran: &Ran, released: Option<&str>) -> Option<Label> {
    match ran.taken.as_slice() {
        [] => released.map(|keys| Label {
            order: workflow.exits.len(),
            on: WorkflowMoves::Release,
            keys: keys.to_string(),
            exit: None,
            steps: Vec::new(),
        }),
        [exit] => {
            if exit.on == On::Press && exit.to == exit.from && exit.steps.is_empty() {
                return None;
            }
            Some(Label {
                order: workflow
                    .exits
                    .iter()
                    .position(|listed| std::ptr::eq(listed, *exit))
                    .unwrap_or_default(),
                on: match exit.on {
                    On::Press => WorkflowMoves::Press,
                    On::Release => WorkflowMoves::Release,
                    _ => WorkflowMoves::Time,
                },
                keys: exit.keys.as_deref().unwrap_or_default().trim().to_string(),
                exit: Some(exit.id.clone()),
                steps: exit.steps.iter().map(WorkflowStep::of).collect(),
            })
        }
        // Only the hold times due before an event take more than one exit,
        // and the drawing plays them by themselves first.
        _ => None,
    }
}

/// A state's ways out: each label's number with the group or state it
/// leads to, none for rest.
type Signature = Vec<(usize, Option<usize>)>;

/// What is read out of a workflow once, for all its runs: the exit each press
/// takes, and the presses played in each circle.
struct Read<'w> {
    exits: Exits<'w>,
    presses: HashMap<u32, Vec<String>>,
}

impl<'w> Read<'w> {
    fn of(workflow: &'w Workflow) -> Self {
        Self {
            exits: Exits::of(workflow),
            presses: HashMap::new(),
        }
    }
}

/// The runs from rest, each with its ways out.
struct Runs {
    runs: Vec<Played>,
    ways: Vec<Vec<Way>>,
    /// There are more runs than were asked for: some ways are left out.
    cut: bool,
}

/// The runs of `workflow` from rest, by every key it names; with `heard`,
/// by the presses of those exits only, of any other key, and by the
/// commands from outside, as they come to DanyWhere on one system
/// (`registration::heard`). `waits` says which keys handed on a run
/// remembers; `most` runs at most.
fn runs_of<'w>(
    workflow: &'w Workflow,
    read: &mut Read<'w>,
    heard: Option<&HashSet<String>>,
    mut waits: Waits,
    most: usize,
) -> Runs {
    let named: Vec<&Exit> = workflow.exits.iter().collect();
    let other = OTHER_KEYS
        .iter()
        .find(|key| {
            !named
                .iter()
                .any(|exit| exit.keys.as_deref().is_some_and(|keys| same_key(keys, key)))
        })
        .copied()
        .unwrap_or(OTHER_KEYS[0]);
    let mut index: HashMap<Played, usize> = HashMap::new();
    let mut runs = vec![Played::rest()];
    let mut ways: Vec<Vec<Way>> = vec![Vec::new()];
    index.insert(Played::rest(), 0);
    let idle = super::without_recording(workflow);
    let mut cut = false;
    let mut todo = VecDeque::from([0usize]);
    while let Some(at) = todo.pop_front() {
        let played = runs[at].clone();
        let circle = played.position.circle;
        let presses = read
            .presses
            .entry(circle)
            .or_insert_with(|| presses_in(workflow, read.exits.beside_held(), circle, other));
        let mut out = Vec::new();
        let mut plays = events(&mut read.exits, &played, presses);
        if heard.is_some() && !is_due(&mut read.exits, &played) {
            plays.extend(commands_in(workflow, played.position.circle));
        }
        for events in plays {
            let (ran, mut after) = play(&mut read.exits, &played, &events);
            if ran.refused.is_some() {
                continue;
            }
            if after.position.circle != REST && idle.contains(&after.position.circle) {
                after.forget_unwaited_for(workflow);
            }
            // A key that isn't registered here never comes.
            let unheard = |exit: &&Exit| {
                exit.on == On::Press
                    && exit.keys.as_deref() != Some(OTHER_KEY)
                    && heard.is_some_and(|heard| !heard.contains(&exit.id))
            };
            if ran.taken.iter().any(unheard) {
                continue;
            }
            let is_press = matches!(events.last(), Some(Ev::Press(_)));
            let released = match events.last() {
                Some(Ev::Release(keys)) if ran.taken.is_empty() => played
                    .followed()
                    .find(|held| held.keys == *keys)
                    .map(|held| held.named.as_str()),
                _ => None,
            };
            let label = if ran.taken.is_empty() && after.seen() == played.seen() {
                if is_press {
                    continue;
                }
                None
            } else {
                match label_of(workflow, &ran, released) {
                    Some(label) => Some(label),
                    None => continue,
                }
            };
            let to = if after.position.circle == REST && label.is_some() {
                None
            } else {
                after.forget_gone(&mut waits);
                let after = after.canonical(workflow.hold_ms);
                Some(match index.get(&after) {
                    Some(to) => *to,
                    None if runs.len() >= most => {
                        cut = true;
                        continue;
                    }
                    None => {
                        let to = runs.len();
                        index.insert(after.clone(), to);
                        runs.push(after);
                        ways.push(Vec::new());
                        todo.push_back(to);
                        to
                    }
                })
            };
            out.push(match (label, to) {
                (None, Some(to)) => Way::Unseen(to),
                (Some(label), to) => Way::Drawn(label, to),
                (None, None) => continue,
            });
        }
        ways[at] = out;
        // Too many to remember: nobody reads them.
        if cut && waits.every {
            break;
        }
    }
    Runs { runs, ways, cut }
}

/// The commands from outside `circle` has an exit for, each as an event.
fn commands_in(workflow: &Workflow, circle: u32) -> Vec<Vec<Ev>> {
    workflow
        .exits_from(circle)
        .filter(|exit| exit.on == On::Command)
        .filter_map(|exit| exit.keys.clone())
        .map(|name| vec![Ev::Command(name)])
        .collect()
}

/// `workflow` unfolded by the keys down, from rest.
pub fn diagram(workflow: &Workflow) -> WorkflowDiagram {
    drawn_from(runs_drawn(workflow, None))
}

/// The runs a drawing is made of, or, with `heard`, those that say what of it
/// is come to: those that remember every key handed on to the app in front,
/// as long as they are few, else those that forget the ones nothing waits
/// for.
///
/// Both show the same ways. But a run in which a modifier went up alone is
/// joined with the one before it, and where a key was handed on meanwhile
/// the two may be apart as long as the key is remembered; so a circle can be
/// drawn once less with the key forgotten, and the circles after it get
/// other numbers. A drawing of few runs keeps its numbers this way.
fn runs_drawn(workflow: &Workflow, heard: Option<&HashSet<String>>) -> Runs {
    let mut read = Read::of(workflow);
    let every = Waits::every();
    let runs = runs_of(workflow, &mut read, heard, every, MOST_REMEMBERING);
    if !runs.cut {
        return runs;
    }
    runs_of(workflow, &mut read, heard, Waits::of(workflow), MOST_RUNS)
}

/// The drawing the runs of a workflow make.
fn drawn_from(Runs { runs, ways, .. }: Runs) -> WorkflowDiagram {
    // The runs a modifier going up alone joins are one: union and find.
    let mut parent: Vec<usize> = (0..runs.len()).collect();
    fn find(parent: &mut [usize], mut at: usize) -> usize {
        while parent[at] != at {
            parent[at] = parent[parent[at]];
            at = parent[at];
        }
        at
    }
    for (at, out) in ways.iter().enumerate() {
        for way in out {
            if let Way::Unseen(to) = way {
                let (a, b) = (find(&mut parent, at), find(&mut parent, *to));
                parent[a.max(b)] = a.min(b);
            }
        }
    }
    let group: Vec<usize> = (0..runs.len()).map(|at| find(&mut parent, at)).collect();

    // The states: groups that show the same and go on alike, found by
    // splitting those that show the same until each goes on alike.
    let mut labels: HashMap<Label, usize> = HashMap::new();
    let mut drawn: BTreeMap<usize, Signature> = BTreeMap::new();
    for (at, out) in ways.iter().enumerate() {
        let entry = drawn.entry(group[at]).or_default();
        for way in out {
            if let Way::Drawn(label, to) = way {
                let count = labels.len();
                let id = *labels.entry(label.clone()).or_insert(count);
                entry.push((id, to.map(|to| group[to])));
            }
        }
    }
    let groups: Vec<usize> = drawn.keys().copied().collect();
    let mut state: HashMap<usize, usize> = HashMap::new();
    {
        let mut shown: HashMap<(u32, Vec<String>), usize> = HashMap::new();
        for at in &groups {
            let count = shown.len();
            state.insert(*at, *shown.entry(runs[*at].seen()).or_insert(count));
        }
    }
    loop {
        let mut split: HashMap<(usize, Signature), usize> = HashMap::new();
        let mut next: HashMap<usize, usize> = HashMap::new();
        for at in &groups {
            let mut signature: Signature = drawn[at]
                .iter()
                .map(|(label, to)| (*label, to.map(|to| state[&to])))
                .collect();
            signature.sort();
            signature.dedup();
            let count = split.len();
            next.insert(*at, *split.entry((state[at], signature)).or_insert(count));
        }
        let before: HashSet<usize> = state.values().copied().collect();
        let stable = split.len() == before.len();
        state = next;
        if stable {
            break;
        }
    }

    // The states in the order they are found from rest, each drawn once.
    let label_list: Vec<&Label> = {
        let mut list: Vec<(&Label, usize)> = labels.iter().map(|(l, id)| (l, *id)).collect();
        list.sort_by_key(|(_, id)| *id);
        list.into_iter().map(|(label, _)| label).collect()
    };
    let mut number: HashMap<usize, u32> = HashMap::new();
    let mut shown_from: Vec<usize> = Vec::new();
    let mut transitions = Vec::new();
    let mut todo = VecDeque::from([group[0]]);
    number.insert(state[&group[0]], 0);
    shown_from.push(group[0]);
    while let Some(at) = todo.pop_front() {
        let from = number[&state[&at]];
        let mut out: Vec<(&Label, Option<usize>)> = drawn[&at]
            .iter()
            .map(|(label, to)| (label_list[*label], *to))
            .collect();
        out.sort_by(|a, b| a.0.cmp(b.0));
        let mut done: HashSet<(usize, Option<usize>)> = HashSet::new();
        for (label, to) in out {
            let target = to.map(|to| state[&to]);
            if !done.insert((labels[label], target)) {
                continue;
            }
            let to = to.map(|to| {
                let next = number.len() as u32;
                *number.entry(state[&to]).or_insert_with(|| {
                    shown_from.push(to);
                    todo.push_back(to);
                    next
                })
            });
            transitions.push(WorkflowTransition {
                from,
                on: label.on,
                keys: label.keys.clone(),
                main_key: main_key(&label.keys),
                modifiers: match label.on {
                    WorkflowMoves::Press => modifier_names(&label.keys),
                    _ => Vec::new(),
                },
                to,
                exit: label.exit.clone(),
                steps: label.steps.clone(),
            });
        }
    }
    WorkflowDiagram {
        states: shown_from
            .into_iter()
            .map(|at| {
                let (circle, held) = runs[at].seen();
                WorkflowState {
                    circle,
                    main_keys: held.iter().map(|keys| main_key(keys)).collect(),
                    held,
                }
            })
            .collect(),
        transitions,
    }
}

/// What of a drawing is never come to ([`unreached`]), by the indices of its
/// states and transitions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unreached {
    pub states: Vec<u32>,
    pub transitions: Vec<u32>,
}

/// What of `diagram`, the drawing of `workflow`, nothing comes to where
/// only the presses of the exits `heard` come to DanyWhere
/// (`registration::heard`): the states neither such a key nor a command
/// from outside leads to, by any way from rest, and the transitions that
/// never happen, those out of such a state and the presses not heard. A
/// state only a command leads to, which the drawing has for a key too, is
/// come to.
pub fn unreached(
    workflow: &Workflow,
    diagram: &WorkflowDiagram,
    heard: &HashSet<String>,
) -> Unreached {
    let unheard = |transition: &WorkflowTransition| {
        transition.on == WorkflowMoves::Press
            && transition.keys != OTHER_KEY
            && transition
                .exit
                .as_ref()
                .is_some_and(|exit| !heard.contains(exit))
    };
    // Every drawn key is heard: everything drawn is come to.
    if !diagram.transitions.iter().any(unheard) {
        return Unreached::default();
    }
    let Runs { runs, ways, cut } = runs_drawn(workflow, Some(heard));
    // Not followed to the end, nothing is said but that a key isn't heard.
    let whole = !cut;
    type Seen = (u32, Vec<String>);
    let mut seen: HashSet<Seen> = HashSet::new();
    let mut happens: HashSet<(Seen, WorkflowMoves, String, Option<String>)> = HashSet::new();
    for (run, ways) in runs.iter().zip(&ways) {
        let here = run.seen();
        for way in ways {
            if let Way::Drawn(label, _) = way {
                happens.insert((
                    here.clone(),
                    label.on,
                    label.keys.clone(),
                    label.exit.clone(),
                ));
            }
        }
        seen.insert(here);
    }
    let seen_as = |state: &WorkflowState| (state.circle, state.held.clone());
    let states = diagram
        .states
        .iter()
        .zip(0u32..)
        .filter(|(state, _)| whole && !seen.contains(&seen_as(state)))
        .map(|(_, index)| index)
        .collect();
    let transitions = diagram
        .transitions
        .iter()
        .zip(0u32..)
        .filter(|(transition, _)| {
            let way = (
                seen_as(&diagram.states[transition.from as usize]),
                transition.on,
                transition.keys.clone(),
                transition.exit.clone(),
            );
            unheard(transition) || (whole && !happens.contains(&way))
        })
        .map(|(_, index)| index)
        .collect();
    Unreached {
        states,
        transitions,
    }
}

#[cfg(test)]
mod tests;

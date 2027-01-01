//! A workflow unfolded by the keys down, as the page "Workflow" draws it
//! (the drawing approved on 2026-12-16, `issue-177-B.svg`): one state per
//! circle and keys down, each way out of it a transition with the event,
//! the key that moves and the steps, to another state or back to rest.
//!
//! It is read from the evaluator ([`super::evaluator`]), never worked out a
//! second time: every exit that can happen where a run is, is taken there,
//! from rest on. What comes of it is drawn, by these rules:
//! - a press that leaves its circle as it is and does nothing is drawn back to
//!   it, like any other: its state takes the key from the app in front;
//! - a box that comes on no way from rest is drawn too, once, where its circle
//!   is; a circle nothing leads to stands there without a line into it
//!   ([`draw_the_others`]);
//! - a box on several keys leads to one state, whichever of them is down there
//!   ([`WorkflowState::one_of`]);
//! - a key down for which its circle has no release goes up all the same and
//!   does nothing. Nothing is stored for it, so it is no way of the drawing: the
//!   circle is drawn once, with that key down and up, with its boxes for both
//!   (user, 2026-12-29). So is each circle one box of it leads to ([`as_one`]).
//!   What a box lacks for it says [`super::runnable`];
//! - a key still down in a circle without a recording is followed where that
//!   circle, or one further on, waits for it;
//! - a key handed on to the app in front (a step, or the exit for any other
//!   key) is that app's from then on, and the drawing follows it no further;
//! - a way back to rest ends there (the drawing's ball), whatever keys are
//!   still down;
//! - what is recorded belongs to the way: a circle two ways lead to with
//!   different recordings, or one with and one without, is a state for each.
//!   A box that lacks its recording on one of them doesn't run there, and is
//!   drawn leading where it does on the other;
//! - runs that show the same circle, recording and keys and go on alike are
//!   one state;
//!   runs that show the same but go on otherwise (a hold time that already
//!   passed, or that passes before another one) are states of their own;
//! - the commands from outside aren't drawn, as the drawing left them out
//!   (they start a recording at rest and end it where it shows), but the
//!   circles they leave and lead to are.
//!
//! A state carries its keys down twice: as the workflow names them, and as
//! their main keys alone, since a combination ends with its main key. A
//! transition names the key that moves, and apart from it its main key and
//! the modifiers that count for it: those of the combination a press is
//! taken by; none for a release or a hold time, which go by the main key.
//!
//! The window lays it out and names the keys; nothing of it is worked out
//! there a second time.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use serde::Serialize;
use specta::Type;

use super::evaluator::{Down, Evaluator, Happening, Origin, Place};
use super::keys::{kinds, same_key};
use super::keys_at::StatePhase;
use super::model::{Exit, On, Step, Trigger, Workflow, OTHER_KEY, REST};
use super::numbers::drawn;
use super::walk::WaitedFor;
use crate::key_combo::{Hotkey, Modifiers};

mod taps;
pub use taps::{taps, WorkflowTap};

/// At most this many keys down at once, and this many runs played: a
/// person has ten fingers, and a workflow a page made is far smaller.
const MOST_HELD: usize = 6;
const MOST_RUNS: usize = 100_000;
/// The run's moments: far from zero, so a hold time can lie behind one.
const NOW_MS: u64 = 1_000_000;
/// Keys for "any other key": the first one the workflow doesn't name.
const OTHER_KEYS: [&str; 4] = ["f19", "f18", "f17", "f16"];
/// The modifiers by kind, as a transition names them.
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
    /// What is recorded there, by the way that leads there: a circle two ways
    /// lead to with different recordings is a state for each.
    pub phase: StatePhase,
    /// The number it is called by, where that isn't its circle's
    /// (`numbers/drawn.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    /// The keys down, as the workflow names them, in their order; not those
    /// that may be up already, since their release isn't there.
    pub held: Vec<String>,
    /// The main keys of `held`, in the same order: what is down for the
    /// workflow, since a combination ends with its main key. A key of
    /// modifiers only (⌥ right, Fn) is its own main key.
    pub main_keys: Vec<String>,
    /// The keys of each transition with several that leads there: beside `held`
    /// the one of them that did is down. One whose release isn't there is left
    /// out, and so is the field where there is no such transition.
    // `default` last: only so specta makes the field optional.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub one_of: Vec<Vec<WorkflowCombo>>,
}

/// One combination of a transition with several, as its keys.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Type)]
pub struct WorkflowCombo {
    /// As the workflow names it.
    pub keys: String,
    pub main_key: String,
    /// As [`WorkflowTransition::modifiers`].
    pub modifiers: Vec<String>,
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
    /// The further keys, any one of which does the same as `keys`, in the
    /// file's order; left out where there is none.
    // `default` last: only so specta makes the field optional.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub more: Vec<WorkflowCombo>,
    /// The index of the state it leads to; none for rest.
    pub to: Option<u32>,
    /// The exit it takes.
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

/// What the drawing shows of `place`: the circle, what is recorded and the
/// keys down, by the names the workflow gives them, sorted.
fn seen(place: &Place) -> Seen {
    let mut held: Vec<String> = place.down.iter().map(name_of).collect();
    held.sort();
    (place.state, place.recording.into(), held)
}

type Seen = (u32, StatePhase, Vec<String>);

/// The key `down` as the workflow names it.
fn name_of(down: &Down) -> String {
    match down.other {
        true => OTHER_KEY.to_string(),
        false => down.keys.clone(),
    }
}

/// `place` at `now_ms` as the drawing goes on from it. In a circle without a
/// recording other than rest a key still down is followed only where the
/// circle, or one further on, waits for its release or its hold time: else
/// each such circle would be drawn once per key that may still be down from
/// the box that led there. Any other key is followed only where its own
/// circle waits for it. And its moments are moved so that two runs that differ
/// only in when their keys went down are one: the running hold times keep
/// their order, and one that passed by now, in a circle that doesn't wait for
/// it, stays passed.
fn drawn_on(mut place: Place, now_ms: u64, workflow: &Workflow, waited_for: &WaitedFor) -> Place {
    let circle = place.state;
    let other_waited_for = || {
        workflow
            .triggers_from(circle)
            .any(|exit| matches!(exit.on, On::Release | On::Time) && exit.is_other())
    };
    let without = circle != REST && !place.records();
    place.down.retain(|down| match down.other {
        true => other_waited_for(),
        false => !without || waited_for.is(circle, &down.keys),
    });
    // The modifiers no press can come without, and not where a cancel would
    // lead.
    place.modifiers = kinds(modifiers_alone(&place));
    place.origin = Origin::default();
    place.quiet = REST;
    for down in &mut place.down {
        down.began = false;
        down.reported = down.keys.clone();
    }
    let count = place.down.len() as u64;
    let mut order: Vec<&mut Down> = place.down.iter_mut().collect();
    order.sort_by_key(|down| down.since_ms);
    for (rank, down) in order.into_iter().enumerate() {
        let over = down.since_ms + workflow.hold_ms <= now_ms;
        // A hold time still running went down a moment ago, so that it passes
        // only once the drawing takes it, however short it is (the settings
        // offer 100 ms).
        down.since_ms = match (down.held, over) {
            (true, _) => 0,
            (false, true) => NOW_MS - workflow.hold_ms - 100 + rank as u64,
            (false, false) => NOW_MS - count + rank as u64,
        };
    }
    place
        .down
        .sort_by(|a, b| (a.since_ms, &a.keys).cmp(&(b.since_ms, &b.keys)));
    place
}

/// The modifiers down as keys of their own (⌥ right, Fn): every press is
/// reported with them.
pub(super) fn modifiers_alone(place: &Place) -> Modifiers {
    let down = place.down.iter().filter_map(|down| hotkey(&down.keys));
    let alone = down.filter(|hotkey| hotkey.key.is_none());
    alone.fold(Modifiers::empty(), |all, hotkey| all | hotkey.modifiers)
}

/// `combo` as the system reports its press while the modifiers `down` are.
pub(super) fn reported_with(combo: &str, down: Modifiers) -> String {
    match hotkey(combo) {
        Some(pressed) if !down.is_empty() => Hotkey {
            modifiers: pressed.modifiers | down,
            key: pressed.key,
        }
        .to_handy_string_for(true),
        _ => combo.to_string(),
    }
}

/// The events the drawing takes at `place`, each with its moment: once a hold
/// time is over, only it; else a press of every key its circle names, the
/// release of every key down and the next hold time; with `commands`, the
/// commands of the circle too.
fn events(
    evaluator: &Evaluator,
    place: &Place,
    other: &str,
    commands: bool,
) -> Vec<(Happening, u64)> {
    // At its very moment, so that of two that are over only the first passes.
    let hold = evaluator.next_hold(place);
    let hold = hold.map(|hold| (Happening::TimePassed, hold.at_ms));
    if hold.as_ref().is_some_and(|(_, at_ms)| *at_ms <= NOW_MS) {
        return hold.into_iter().collect();
    }
    let mut events = Vec::new();
    for exit in evaluator.possible(place) {
        let keys = exit.keys.unwrap_or_default().trim();
        let keys = if keys == OTHER_KEY { other } else { keys }.to_string();
        match exit.on {
            On::Press if place.down.len() < MOST_HELD => {
                let reported = reported_with(&keys, modifiers_alone(place));
                events.push(Happening::Press(reported));
            }
            On::Command if commands => events.push(Happening::Command(keys)),
            _ => {}
        }
    }
    let down = place.down.iter();
    events.extend(down.map(|down| Happening::Release(down.keys.clone())));
    let now = events.into_iter().map(|event| (event, NOW_MS));
    now.chain(hold).collect()
}

/// A way out of a run as the drawing shows it, but its target.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Label {
    /// Where its exit stands in the workflow; after every exit for a key
    /// that goes up where no exit waits for it.
    order: usize,
    on: WorkflowMoves,
    /// Every one of the exit's, whichever moved.
    keys: Vec<String>,
    exit: Option<String>,
    steps: Vec<WorkflowStep>,
}

impl Label {
    fn combos(&self) -> impl Iterator<Item = WorkflowCombo> + '_ {
        self.keys.iter().map(|keys| WorkflowCombo {
            keys: keys.clone(),
            main_key: main_key(keys),
            modifiers: match self.on {
                WorkflowMoves::Press => modifier_names(keys),
                _ => Vec::new(),
            },
        })
    }

    /// It as the drawing's way from the state `from` to the state `to`.
    fn leading(&self, from: u32, to: Option<u32>) -> WorkflowTransition {
        let mut combos = self.combos();
        let first = combos.next().unwrap_or_default();
        WorkflowTransition {
            from,
            on: self.on,
            keys: first.keys,
            main_key: first.main_key,
            modifiers: first.modifiers,
            more: combos.collect(),
            to,
            exit: self.exit.clone(),
            steps: self.steps.clone(),
        }
    }
}

/// A way out of a run: how it is drawn, and the run it leads to, none for
/// rest.
type Way = (Label, Option<usize>);

/// How the drawing shows the exit whose key `taken` names, or that the key `up`
/// went up without one; none where it is neither.
fn label_of(workflow: &Workflow, taken: Option<&str>, up: Option<String>) -> Option<Label> {
    let Some(name) = taken else {
        return up.map(|keys| Label {
            order: workflow.exits.len(),
            on: WorkflowMoves::Release,
            keys: vec![keys],
            exit: None,
            steps: Vec::new(),
        });
    };
    let id = &workflow.trigger(name)?.exit.id;
    let mut exits = workflow.exits.iter().enumerate();
    let (order, exit) = exits.find(|(_, exit)| exit.id == *id)?;
    let named = |key: Trigger| key.keys.unwrap_or_default().trim().to_string();
    Some(Label {
        order,
        on: match exit.on {
            On::Press => WorkflowMoves::Press,
            On::Release => WorkflowMoves::Release,
            _ => WorkflowMoves::Time,
        },
        keys: exit.triggers().map(named).collect(),
        exit: Some(exit.id.clone()),
        steps: exit.steps.iter().map(WorkflowStep::of).collect(),
    })
}

/// A state's ways out: each label's number with the group or state it
/// leads to, none for rest.
type Signature = Vec<(usize, Option<usize>)>;

/// The runs from rest, each with its ways out.
struct Runs {
    runs: Vec<Place>,
    ways: Vec<Vec<Way>>,
    /// There are more runs than [`MOST_RUNS`]: some ways are left out.
    cut: bool,
}

/// A key for "any other key": one `workflow` doesn't name.
pub(super) fn other_key(workflow: &Workflow) -> &'static str {
    let named = |key: &&str| {
        let mut keys = workflow.triggers().filter_map(|exit| exit.keys);
        keys.any(|keys| same_key(keys, key))
    };
    let other = OTHER_KEYS.iter().find(|key| !named(key));
    other.copied().unwrap_or(OTHER_KEYS[0])
}

/// The runs of `workflow` from rest, by every key it names; with `heard`,
/// by the presses of those exits only, of any other key, and by the
/// commands from outside, as they come to DanyWhere on one system
/// (`registration::heard`).
fn runs_of(workflow: &Workflow, heard: Option<&HashSet<String>>) -> Runs {
    let evaluator = Evaluator::of(workflow);
    let waited_for = WaitedFor::until_rest(workflow);
    let other = other_key(workflow);
    // A key that isn't registered here never comes.
    let unheard =
        |exit: Trigger| exit.on == On::Press && heard.is_some_and(|heard| !exit.is_heard(heard));
    let rest = drawn_on(Place::rest(), NOW_MS, workflow, &waited_for);
    let mut index: HashMap<Place, usize> = HashMap::from([(rest.clone(), 0)]);
    let mut runs = vec![rest];
    let mut ways: Vec<Vec<Way>> = Vec::new();
    let mut cut = false;
    while let Some(place) = runs.get(ways.len()).cloned() {
        let mut out = Vec::new();
        for (event, now_ms) in events(&evaluator, &place, other, heard.is_some()) {
            let answer = evaluator.step_without(&place, &event, now_ms, unheard);
            if answer.refused.is_some() {
                continue;
            }
            let up = match &event {
                Happening::Release(keys) => {
                    let mut down = place.down.iter();
                    down.find(|down| down.keys == *keys).map(name_of)
                }
                _ => None,
            };
            let taken = answer.taken.first().map(String::as_str);
            let Some(label) = label_of(workflow, taken, up) else {
                continue;
            };
            let after = drawn_on(answer.place, now_ms.max(NOW_MS), workflow, &waited_for);
            let to = match index.get(&after) {
                _ if after.state == REST => None,
                Some(to) => Some(*to),
                None if runs.len() >= MOST_RUNS => {
                    cut = true;
                    continue;
                }
                None => {
                    index.insert(after.clone(), runs.len());
                    runs.push(after);
                    Some(runs.len() - 1)
                }
            };
            out.push((label, to));
        }
        ways.push(out);
    }
    Runs { runs, ways, cut }
}

/// The runs the drawing shows as one: each run's first one. A key whose release
/// its circle doesn't have goes up without a way of the drawing, so the circle
/// is the same state with it down and up. And one box leads to one state,
/// whichever of its keys took it: where two such runs both have it, those it
/// leads to are one as well. `ways` with
/// each label's number; `none`: whether that one is of no exit.
fn as_one(ways: &[Signature], none: impl Fn(usize) -> bool) -> Vec<usize> {
    let mut first: Vec<usize> = (0..ways.len()).collect();
    let mut leads: Vec<BTreeMap<usize, BTreeSet<usize>>> = vec![BTreeMap::new(); ways.len()];
    let mut same: Vec<(usize, usize)> = Vec::new();
    for (at, out) in ways.iter().enumerate() {
        for (label, to) in out {
            match to {
                Some(to) if none(*label) => same.push((at, *to)),
                Some(to) => {
                    leads[at].entry(*label).or_default().insert(*to);
                }
                None => {}
            }
        }
    }
    // One of several keys leads where every other one of its box does.
    for of in leads.iter_mut().flat_map(BTreeMap::values_mut) {
        let kept = of.pop_first();
        same.extend(of.iter().filter_map(|to| Some((kept?, *to))));
        of.clear();
        of.extend(kept);
    }
    let find = |first: &[usize], mut at: usize| {
        while first[at] != at {
            at = first[at];
        }
        at
    };
    while let Some((a, b)) = same.pop() {
        let (a, b) = (find(&first, a), find(&first, b));
        if a == b {
            continue;
        }
        let (one, other) = (a.min(b), a.max(b));
        first[other] = one;
        for (label, to) in std::mem::take(&mut leads[other]) {
            let here = leads[one].entry(label).or_default();
            here.extend(to);
            // One stands for all of them from now on.
            let kept = here.pop_first();
            same.extend(here.iter().filter_map(|to| Some((kept?, *to))));
            here.clear();
            here.extend(kept);
        }
    }
    (0..ways.len()).map(|at| find(&first, at)).collect()
}

/// `workflow` unfolded by the keys down, from rest.
pub fn diagram(workflow: &Workflow) -> WorkflowDiagram {
    let (mut drawn, _) = drawn_from(&runs_of(workflow, None));
    draw_the_others(workflow, &mut drawn);
    drawn::give(workflow, &mut drawn.states);
    drawn
}

/// What of [`diagram`] a key can take from rest, or, with `commands`, a command
/// from outside too, for the tests.
#[cfg(test)]
pub(super) fn that_happens(workflow: &Workflow, commands: bool) -> WorkflowDiagram {
    let all = workflow.exits.iter().map(|exit| exit.id.clone()).collect();
    drawn_from(&runs_of(workflow, commands.then_some(&all))).0
}

/// Draws the boxes of `workflow` no run took, in the first state of `drawn`
/// that shows their circle, and the circles only commands lead to. Whether one
/// runs says [`super::runnable`].
fn draw_the_others(workflow: &Workflow, drawn: &mut WorkflowDiagram) {
    let ways = drawn.transitions.iter();
    let there: HashSet<String> = ways.filter_map(|way| way.exit.clone()).collect();
    let by_key = |exit: &&Exit| matches!(exit.on, On::Press | On::Release | On::Time);
    let commands = workflow.exits.iter().filter(|exit| exit.on == On::Command);
    for exit in workflow.exits.iter().filter(by_key).chain(commands) {
        let label = label_of(workflow, Some(&exit.id), None);
        let Some(label) = label.filter(|_| !there.contains(&exit.id)) else {
            continue;
        };
        let mut place = |circle: u32| {
            let found = drawn.states.iter().position(|state| state.circle == circle);
            found.unwrap_or_else(|| {
                drawn.states.push(WorkflowState {
                    circle,
                    phase: StatePhase::Idle,
                    number: None,
                    held: Vec::new(),
                    main_keys: Vec::new(),
                    one_of: Vec::new(),
                });
                drawn.states.len() - 1
            }) as u32
        };
        let from = place(exit.from);
        let to = (exit.to != REST).then(|| place(exit.to));
        if exit.on != On::Command {
            drawn.transitions.push(label.leading(from, to));
        }
    }
    drawn.transitions.sort_by_key(|way| way.from);
}

/// The keys of each press of `labels` with several of which one or another
/// `is_down` in a state.
fn one_of(labels: &[&Label], is_down: impl Fn(&String) -> bool) -> Vec<Vec<WorkflowCombo>> {
    let presses = labels
        .iter()
        .filter(|label| label.on == WorkflowMoves::Press);
    let mut found: Vec<Vec<WorkflowCombo>> = Vec::new();
    for label in presses {
        let down = label.combos().filter(|combo| is_down(&combo.keys));
        let down: Vec<WorkflowCombo> = down.collect();
        if label.keys.len() > 1 && !down.is_empty() && !found.contains(&down) {
            found.push(down);
        }
    }
    found
}

/// The drawing the runs of a workflow make, and each run's state in it.
fn drawn_from(all: &Runs) -> (WorkflowDiagram, Vec<Option<u32>>) {
    let Runs { runs, ways, .. } = all;
    let mut labels: HashMap<&Label, usize> = HashMap::new();
    let mut label_list: Vec<&Label> = Vec::new();
    let mut each: Vec<Signature> = Vec::new();
    for out in ways {
        let mut signature = Signature::new();
        for (label, to) in out {
            let number = *labels.entry(label).or_insert(label_list.len());
            if number == label_list.len() {
                label_list.push(label);
            }
            signature.push((number, *to));
        }
        each.push(signature);
    }
    // The runs that are one, each with all their ways and the keys down in all
    // of them.
    let one = as_one(&each, |label| label_list[label].exit.is_none());
    let mut drawn: Vec<Signature> = vec![Vec::new(); runs.len()];
    let mut shown: Vec<Option<Seen>> = vec![None; runs.len()];
    let mut downs: Vec<BTreeSet<String>> = vec![BTreeSet::new(); runs.len()];
    for (at, out) in each.into_iter().enumerate() {
        let of = one[at];
        let loose = out.iter().map(|(label, _)| label_list[*label]);
        let loose: Vec<&Label> = loose.filter(|label| label.exit.is_none()).collect();
        drawn[of].extend(out.into_iter().map(|(label, to)| {
            let to = to.filter(|_| label_list[label].exit.is_some());
            (label, to.map(|to| one[to]))
        }));
        let (circle, phase, held) = seen(&runs[at]);
        let waits = |keys: &&String| !loose.iter().any(|label| label.keys.contains(keys));
        downs[of].extend(held.iter().filter(waits).cloned());
        match &mut shown[of] {
            Some((_, _, all)) => all.retain(|keys| held.contains(keys)),
            none => *none = Some((circle, phase, held)),
        }
    }
    // The states: runs that show the same and go on alike, found by splitting
    // those that show the same until each goes on alike.
    let groups: Vec<usize> = (0..runs.len()).filter(|at| one[*at] == *at).collect();
    let mut state: HashMap<usize, usize> = HashMap::new();
    {
        let mut alike: HashMap<&Seen, usize> = HashMap::new();
        for at in &groups {
            let Some(shown) = &shown[*at] else { continue };
            let count = alike.len();
            state.insert(*at, *alike.entry(shown).or_insert(count));
        }
    }
    loop {
        let mut split: HashMap<(usize, Signature), usize> = HashMap::new();
        let mut next: HashMap<usize, usize> = HashMap::new();
        for at in &groups {
            let mut signature: Signature = drawn[*at]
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
    let mut number: HashMap<usize, u32> = HashMap::new();
    let mut shown_from: Vec<usize> = Vec::new();
    let mut transitions = Vec::new();
    let mut todo = VecDeque::from([0]);
    number.insert(state[&0], 0);
    shown_from.push(0);
    while let Some(at) = todo.pop_front() {
        let from = number[&state[&at]];
        let mut out: Vec<(&Label, Option<usize>)> = drawn[at]
            .iter()
            .map(|(label, to)| (label_list[*label], *to))
            .collect();
        out.sort_by(|a, b| a.0.cmp(b.0));
        let mut done: HashSet<(usize, Option<usize>)> = HashSet::new();
        for (label, to) in out {
            let target = to.map(|to| state[&to]);
            if label.exit.is_none() || !done.insert((labels[label], target)) {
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
            transitions.push(label.leading(from, to));
        }
    }
    let of_run = one
        .iter()
        .map(|at| number.get(&state[at]).copied())
        .collect();
    let diagram = WorkflowDiagram {
        states: shown_from
            .into_iter()
            .filter_map(|at| Some((shown[at].take()?, &downs[at])))
            .map(|((circle, phase, held), downs)| WorkflowState {
                circle,
                phase,
                number: None,
                main_keys: held.iter().map(|keys| main_key(keys)).collect(),
                one_of: one_of(&label_list, |keys| {
                    downs.contains(keys) && !held.contains(keys)
                }),
                held,
            })
            .collect(),
        transitions,
    };
    (diagram, of_run)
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
        let mut exits = workflow.exits.iter();
        let exit = exits.find(|exit| transition.exit.as_ref() == Some(&exit.id));
        transition.on == WorkflowMoves::Press
            && exit.is_some_and(|exit| !exit.triggers().any(|key| key.is_heard(heard)))
    };
    // Every drawn key is heard: everything drawn is come to.
    if !diagram.transitions.iter().any(unheard) {
        return Unreached::default();
    }
    let Runs {
        runs, ways, cut, ..
    } = runs_of(workflow, Some(heard));
    // Not followed to the end, nothing is said but that a key isn't heard.
    let whole = !cut;
    // The states of the drawing that show a run, by what is seen of it.
    let mut shown_by: HashMap<Seen, BTreeSet<u32>> = HashMap::new();
    let all = runs_of(workflow, None);
    for (run, state) in all.runs.iter().zip(drawn_from(&all).1) {
        shown_by.entry(seen(run)).or_default().extend(state);
    }
    let mut come_to: HashSet<u32> = HashSet::new();
    let mut happens: HashSet<(u32, &str)> = HashSet::new();
    // One only a command leads to is in the state drawn for its circle
    // ([`draw_the_others`]).
    let on_its_own = |run: &Place| {
        let mut states = (0u32..).zip(&diagram.states);
        states.find(|(_, state)| state.circle == run.state)
    };
    for (run, ways) in runs.iter().zip(&ways) {
        let shown = shown_by.get(&seen(run)).cloned();
        let shown =
            shown.unwrap_or_else(|| on_its_own(run).map(|(at, _)| at).into_iter().collect());
        for here in shown {
            let ways = ways.iter().filter_map(|(way, _)| way.exit.as_deref());
            happens.extend(ways.map(|exit| (here, exit)));
            come_to.insert(here);
        }
    }
    let states = (0u32..).take(diagram.states.len());
    let states = states
        .filter(|index| whole && !come_to.contains(index))
        .collect();
    let transitions = diagram
        .transitions
        .iter()
        .zip(0u32..)
        .filter(|(transition, _)| {
            let way = transition
                .exit
                .as_deref()
                .map(|exit| (transition.from, exit));
            unheard(transition) || (whole && !way.is_some_and(|way| happens.contains(&way)))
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

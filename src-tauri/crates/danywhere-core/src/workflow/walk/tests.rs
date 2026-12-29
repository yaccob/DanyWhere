//! The walk beside the one that follows every state with every key that is
//! down ([`every_state`]): whatever is read from the two is the same, for
//! the workflows there are, for ones made at random, and for exits put
//! together at random, which no page would make. And how far the walk goes
//! with many keys, counted, never timed.

use super::super::checks::{followed_by, Phase};
use super::super::keys::{can_press, release_of, same_key};
use super::super::meaning::{same_state, states_meaning};
use super::super::run::{Held, Position};
use super::super::tests::many_keys::{growing, listed, KINDS};
use super::super::tests::random_lists::{random_values, Numbers};
use super::super::tests::{ending, every_context, exit, on_macos, users_keys};
use super::super::{from_lists, meaning_of, Action, CheckContext, Step};
use super::*;
use crate::profiles::ProfileValues;
use crate::settings::KeyboardImplementation;

mod states;

/// Every state of `workflow` with every key that is down, whether anything
/// waits for it or not: what [`Walk`] has to say the same as.
fn every_state(workflow: &Workflow) -> Walk {
    let mut index: HashMap<WalkState, usize> = HashMap::new();
    let mut walk = Walk {
        states: vec![WalkState::rest()],
        edges: vec![Vec::new()],
        // Only `reaching_by` reads these, which this walk doesn't ask.
        by: Vec::new(),
        passed: HashSet::new(),
        cut: HashSet::new(),
        reaching: HashSet::new(),
        released: HashSet::new(),
        time_without_key: BTreeSet::new(),
        rest_with_key: BTreeSet::new(),
    };
    index.insert(WalkState::rest(), 0);
    let mut at = 0;
    while at < walk.states.len() {
        let state = walk.states[at].clone();
        let down: Vec<&str> = state.keys();
        let mut next: Vec<WalkState> = Vec::new();
        let to = |circle: u32, held: BTreeSet<(String, bool)>| WalkState { circle, held };
        for exit in workflow.exits_from(state.circle) {
            let keys = exit.keys.as_deref().unwrap_or_default();
            match exit.on {
                On::Press if keys == OTHER_KEY => next.push(to(exit.to, state.held.clone())),
                On::Press => {
                    if state.held.len() < MOST_HELD && can_press(down.iter().copied(), keys) {
                        let mut held = state.held.clone();
                        held.insert((keys.trim().to_string(), false));
                        next.push(to(exit.to, held));
                    }
                }
                On::Release => match release_of(down.iter().copied(), keys) {
                    Up::Held(index) => {
                        walk.released.insert(exit.id.clone());
                        let mut held = state.held.clone();
                        let gone = held.iter().nth(index).cloned().unwrap();
                        held.remove(&gone);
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
        let is_down = |exit: &Exit| {
            let keys = exit.keys.as_deref().unwrap_or_default();
            let up = release_of(down.iter().copied(), keys) == Up::Nothing;
            Keys::of(keys).is_none() || !up
        };
        let exits_of = |circle| workflow.exits_from(circle).collect();
        let over = rules().over(state.circle, exits_of, is_down);
        for exit in &over {
            walk.released.insert(exit.id.clone());
            next.push(to(exit.to, state.held.clone()));
        }
        // Left at once, no key goes up there.
        for down in state.held.iter().filter(|_| over.is_empty()) {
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
            let count = walk.states.len();
            let to = *index.entry(state.clone()).or_insert(count);
            if to == count {
                assert!(count < MOST_STATES, "too many states to compare");
                walk.states.push(state);
                walk.edges.push(Vec::new());
            }
            walk.edges[at].push(to);
        }
        at += 1;
    }
    let mut into: Vec<Vec<usize>> = vec![Vec::new(); walk.states.len()];
    for (from, tos) in walk.edges.iter().enumerate() {
        tos.iter().for_each(|&to| into[to].push(from));
    }
    let mut back: Vec<usize> = (0..walk.states.len())
        .filter(|at| walk.states[*at].circle == REST)
        .collect();
    walk.reaching = back.iter().copied().collect();
    while let Some(at) = back.pop() {
        for &from in &into[at] {
            if walk.reaching.insert(from) {
                back.push(from);
            }
        }
    }
    walk
}

/// A workflow with every state of it, worked out once.
struct Plain {
    workflow: Workflow,
    all: Walk,
}

impl Plain {
    fn of(workflow: Workflow) -> Self {
        let all = every_state(&workflow);
        Self { workflow, all }
    }
}

/// `usual`, or as many cases as `DANYWHERE_WALK_CASES` says, for a longer
/// run by hand.
fn cases(usual: usize) -> usize {
    match std::env::var("DANYWHERE_WALK_CASES") {
        Ok(cases) => cases.parse().expect("a number of cases"),
        Err(_) => usual,
    }
}

/// How much was compared.
#[derive(Debug, Default)]
struct Compared {
    workflows: usize,
    problems: usize,
    moves: usize,
    moved: usize,
    /// Moves for which more than one circle means the same.
    several: usize,
}

impl Compared {
    /// What is read from the walk through `workflow`, beside the same read
    /// from every state; and for a run in `from`, `most` of its states
    /// spread over all, where it goes on in `workflow`.
    fn compare(&mut self, name: &str, from: &Plain, to: &Plain, most: usize) {
        self.workflows += 1;
        let (workflow, plain) = (&to.workflow, &to.all);
        let walk = Walk::of(workflow);
        assert!(walk.states.len() <= plain.states.len(), "{name}");
        let released = |walk: &Walk| walk.released.iter().cloned().collect::<BTreeSet<_>>();
        assert_eq!(released(&walk), released(plain), "{name}");
        assert_eq!(walk.time_without_key, plain.time_without_key, "{name}");
        let problems = followed_by(workflow, plain);
        assert_eq!(followed_by(workflow, &walk), problems, "{name}");
        self.problems += problems.len();

        let (from, positions) = (&from.workflow, &from.all.states);
        for state in positions.iter().step_by(positions.len().div_ceil(most)) {
            let held = state.held.iter().map(|(keys, passed)| Held {
                passed: *passed,
                ..Held::new(keys, 0)
            });
            let position = Position {
                circle: state.circle,
                held: held.collect(),
            };
            self.moves_on(name, from, &position, to);
        }
    }

    /// Where a run at `position` in `from` goes on in `to`, beside the same
    /// read from every state.
    fn moves_on(&mut self, name: &str, from: &Workflow, position: &Position, to: &Plain) {
        let wanted = meaning_of(from, position);
        let expected = if wanted.phase == Phase::Idle {
            Some(REST)
        } else {
            let same = states_meaning(&wanted, &to.workflow, &to.all.states);
            let circles: HashSet<u32> = same.iter().map(|state| state.circle).collect();
            self.several += usize::from(circles.len() > 1);
            same.first().map(|state| state.circle)
        };
        let moved = same_state(from, position, &to.workflow);
        assert_eq!(
            moved.map(|moved| moved.circle),
            expected,
            "{name}: from {position:?}"
        );
        self.moves += 1;
        self.moved += usize::from(expected.is_some_and(|circle| circle != REST));
    }
}

fn factory() -> ProfileValues {
    ProfileValues::from_settings(&crate::settings::get_default_settings())
}

#[test]
fn the_workflows_there_are_read_as_from_every_state() {
    let mut compared = Compared::default();
    let mut all: Vec<(String, Plain)> = Vec::new();
    let with_keys = |context: &CheckContext| context.library != KeyboardImplementation::None;
    for context in every_context().into_iter().filter(with_keys) {
        let (platform, library) = (context.platform, context.library);
        let name = |what: &str| format!("{what} on {platform:?} with {library:?}");
        let mut add = |what: &str, values: &ProfileValues| {
            let made = from_lists(values, 300, platform, library);
            all.push((name(what), Plain::of(made.workflow)));
        };
        add("the user's keys", &users_keys::users_keys());
        for template in super::super::templates::Template::ALL {
            let lists = template.lists(platform);
            let mut values = factory();
            values.start_keys = lists.start_keys;
            values.hold_keys = lists.hold_keys;
            values.end_keys = lists.end_keys;
            values.instruction_keys = lists.instruction_keys;
            add(&format!("{template:?}"), &values);
        }
    }
    for kind in KINDS {
        let grown = growing(kind, 5, &on_macos()).pop().unwrap();
        all.push((format!("{kind:?}"), Plain::of(grown)));
    }
    let merged = all[0].1.workflow.merged();
    all.push(("equal circles as one".to_string(), Plain::of(merged)));
    for (at, (name, workflow)) in all.iter().enumerate() {
        let (_, other) = &all[(at + 3) % all.len()];
        compared.compare(name, workflow, workflow, 12);
        compared.compare(name, other, workflow, 12);
    }
    eprintln!("{compared:?}");
    assert!(compared.several > 0, "{compared:?}");
}

#[test]
fn random_lists_read_as_from_every_state() {
    let mut compared = Compared::default();
    let mut numbers = Numbers(0x5eed_2026_1224);
    let contexts = every_context();
    let mut before = Plain::of(Workflow::new(300));
    for case in 0..cases(60) {
        let context = &contexts[numbers.below(contexts.len())];
        let values = random_values(&mut numbers, &factory());
        let made = from_lists(&values, 300, context.platform, context.library);
        let workflow = Plain::of(made.workflow);
        compared.compare(&format!("lists {case}"), &before, &workflow, 10);
        compared.compare(&format!("lists {case}"), &workflow, &workflow, 10);
        before = workflow;
    }
    eprintln!("{compared:?}");
    assert!(compared.moved > 100 && compared.several > 0, "{compared:?}");
}

/// Exits put together at random: any event out of any circle to any other,
/// on keys that share a main key or modifiers, modifiers alone among them.
fn random_exits(numbers: &mut Numbers) -> Workflow {
    const KEYS: [&str; 7] = [
        "ctrl+a",
        "a",
        "b",
        "ctrl",
        "ctrl+shift+c",
        "shift",
        "shift+b",
    ];
    let mut workflow = Workflow::new(300);
    let circles = 2 + numbers.below(4);
    let keys = 2 + numbers.below(KEYS.len() - 1);
    let first = numbers.below(KEYS.len());
    for index in 0..4 + numbers.below(14) {
        // Rest is left first, so that most of the exits are come to.
        let from = if index < 2 { 0 } else { numbers.below(circles) };
        let to = numbers.below(circles);
        let mut key = KEYS[(first + numbers.below(keys)) % KEYS.len()];
        let on = match numbers.below(if from == 0 { 12 } else { 20 }) {
            0 => On::Command,
            1 => On::Release,
            2 => On::Time,
            3 => {
                key = OTHER_KEY;
                On::Press
            }
            4..=11 => On::Press,
            12..=16 => On::Release,
            _ => On::Time,
        };
        let steps = match (from, to) {
            (0, 0) => Vec::new(),
            (0, _) => vec![Step::of(Action::StartRecording)],
            (_, 0) => ending(),
            _ => Vec::new(),
        };
        let id = format!("e{index}");
        let added = exit(&id, from as u32, on, Some(key), to as u32, steps);
        workflow.exits.push(added);
    }
    workflow
}

#[test]
fn exits_put_together_at_random_read_as_from_every_state() {
    let mut compared = Compared::default();
    let mut numbers = Numbers(0x5eed_2026_1225);
    let mut before = Plain::of(random_exits(&mut numbers));
    for case in 0..cases(600) {
        let workflow = Plain::of(random_exits(&mut numbers));
        let name = format!("exits {case}: {:?}", workflow.workflow.exits);
        compared.compare(&name, &workflow, &workflow, 8);
        compared.compare(&name, &before, &workflow, 8);
        before = workflow;
    }
    eprintln!("{compared:?}");
    assert!(compared.problems > 500, "{compared:?}");
    assert!(
        compared.moved > 500 && compared.several > 50,
        "{compared:?}"
    );
}

/// The states and the ways between them the walk follows.
fn steps(workflow: &Workflow) -> usize {
    let walk = Walk::of(workflow);
    walk.states.len() + walk.edges.iter().map(Vec::len).sum::<usize>()
}

/// Twice the keys are at most about four times the steps, however the keys
/// came into the workflow. Following every key that is down, one key more
/// was up to twice the steps.
#[test]
fn the_steps_grow_with_the_keys_and_never_double_with_each() {
    const KEYS: [usize; 3] = [6, 12, 24];
    let counted = |name: &str, workflow_of: &dyn Fn(usize) -> Workflow| {
        let mut before: Option<usize> = None;
        for keys in KEYS {
            let steps = steps(&workflow_of(keys));
            eprintln!("{name}: {steps} steps with {keys} keys");
            assert!(
                before.is_none_or(|before| steps <= 5 * before),
                "{name}: {steps} steps with {keys} keys, {before:?} with half of them"
            );
            before = Some(steps);
        }
    };
    counted("the lists", &|keys| listed(keys, &on_macos()));
    for kind in KINDS {
        let grown = |keys| growing(kind, keys, &on_macos()).pop().unwrap();
        counted(&format!("{kind:?}"), &grown);
    }
}

//! The states of the drawing no key leads back to rest from
//! (`no_way_to_rest`), held against the drawing's own ways: over pictures by
//! chance, over the workflows lists make with boxes taken away, and over
//! exits put together by chance. And what the page's tests read of it
//! (`deadEnds.json`).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;

use serde_json::{json, Value};

use super::super::dead_ends::no_way_to_rest;
use super::super::diagram::{
    diagram, unreached, Unreached, WorkflowDiagram, WorkflowMoves, WorkflowState,
    WorkflowTransition,
};
use super::super::keys::same_key;
use super::super::model::{Exit, On, Step, Workflow, OTHER_KEY};
use super::super::registration;
use super::super::run::{step, Event, Position};
use super::random_lists::{random_values, Numbers};
use super::{ending, every_context, exit};
use crate::profiles::ProfileValues;
use crate::settings::KeyboardImplementation;
use crate::workflow::{Action, TOGGLE};

/// The states a walk over the drawing's own ways doesn't come to rest from,
/// forwards from each: a way that never happens here is none, but where
/// nothing leads to its state, or no key is heard at all (`heard` false).
fn by_the_ways(diagram: &WorkflowDiagram, never: &Unreached, heard: bool) -> Vec<u32> {
    let comes_to_rest = |from: u32| {
        let mut seen = BTreeSet::from([from]);
        let mut todo = vec![from];
        while let Some(at) = todo.pop() {
            if diagram.states[at as usize].circle == 0 {
                return true;
            }
            for (way, index) in diagram.transitions.iter().zip(0u32..) {
                let happens =
                    !heard || !never.transitions.contains(&index) || never.states.contains(&at);
                match way.to {
                    _ if way.from != at || !happens => {}
                    None => return true,
                    Some(to) if seen.insert(to) => todo.push(to),
                    Some(_) => {}
                }
            }
        }
        false
    };
    (0..diagram.states.len() as u32)
        .filter(|from| !comes_to_rest(*from))
        .collect()
}

/// A picture of circles without a key down, and a key of its own for each
/// way: `(from, to)`, none for rest. The workflow and its drawing.
fn picture(circles: u32, ways: &[(u32, Option<u32>)]) -> (Workflow, WorkflowDiagram) {
    let mut workflow = Workflow::new(300);
    let mut transitions = Vec::new();
    for (index, (from, to)) in ways.iter().enumerate() {
        let (id, key) = (format!("e{index}"), format!("f{}", index + 1));
        let to_circle = to.unwrap_or(0);
        let added = exit(&id, *from, On::Press, Some(&key), to_circle, Vec::new());
        workflow.exits.push(added);
        transitions.push(WorkflowTransition {
            from: *from,
            on: WorkflowMoves::Press,
            keys: key.clone(),
            main_key: key,
            modifiers: Vec::new(),
            to: *to,
            exit: Some(id),
            steps: Vec::new(),
        });
    }
    // Each circle is one of the workflow's, also where no way touches it: by
    // a key that changes nothing, which the drawing leaves out.
    for (circle, key) in (0..circles).zip('a'..) {
        let (id, key) = (format!("own{circle}"), key.to_string());
        let own = exit(&id, circle, On::Press, Some(&key), circle, Vec::new());
        workflow.exits.push(own);
    }
    let states = (0..circles)
        .map(|circle| WorkflowState {
            circle,
            held: Vec::new(),
            main_keys: Vec::new(),
        })
        .collect();
    let diagram = WorkflowDiagram {
        states,
        transitions,
    };
    (workflow, diagram)
}

/// What is found in `picture`, where the ways `never` aren't heard and
/// nothing leads to the states `unreached`; no key at all with `heard` false.
fn found(
    (workflow, diagram): &(Workflow, WorkflowDiagram),
    never: &[u32],
    unreached: &[u32],
    heard: bool,
) -> Vec<u32> {
    let comes: HashSet<String> = (0u32..)
        .zip(&workflow.exits)
        .filter(|(index, _)| !never.contains(index))
        .map(|(_, exit)| exit.id.clone())
        .collect();
    no_way_to_rest(workflow, diagram, heard.then_some(&comes), unreached)
}

#[test]
fn states_that_lead_only_to_each_other_are_all_dead_ends_until_one_leads_out() {
    let mut ways = vec![(0, Some(1)), (1, Some(2)), (2, Some(3)), (3, Some(1))];
    assert_eq!(found(&picture(4, &ways), &[], &[], true), [1, 2, 3]);
    ways.push((3, None));
    let out = picture(4, &ways);
    assert_eq!(found(&out, &[], &[], true), [0u32; 0]);
    // A key this system doesn't register is no way out,
    assert_eq!(found(&out, &[4], &[], true), [1, 2, 3]);
    // but where nothing leads there, or no key is heard at all.
    assert_eq!(found(&out, &[4], &[1, 2, 3], true), [0u32; 0]);
    assert_eq!(found(&out, &[4], &[], false), [0u32; 0]);
}

/// The numbers the page's test drew its pictures with (mulberry32).
struct Mulberry(u32);

impl Mulberry {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let seed = self.0;
        let mut t = (seed ^ (seed >> 15)).wrapping_mul(1 | seed);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }

    fn up_to(&mut self, n: u32) -> u32 {
        (self.next() * f64::from(n)) as u32
    }

    fn some(&mut self, share: f64, of: u32) -> Vec<u32> {
        (0..of).filter(|_| self.next() < share).collect()
    }
}

#[test]
fn in_3000_pictures_by_chance_they_are_those_no_walk_forwards_comes_to_rest_from() {
    let mut numbers = Mulberry(790);
    let (mut some, mut none) = (0, 0);
    for run in 0..3000 {
        let circles = 2 + numbers.up_to(7);
        let ways: Vec<(u32, Option<u32>)> = (0..numbers.up_to(2 * circles))
            .map(|_| {
                let from = numbers.up_to(circles);
                let to = (numbers.next() >= 0.15).then(|| numbers.up_to(circles));
                (from, to)
            })
            .collect();
        let transitions = numbers.some(0.2, ways.len() as u32);
        let mut states = numbers.some(0.1, circles);
        states.retain(|state| *state != 0);
        let heard = numbers.next() >= 0.1;
        let made = picture(circles, &ways);
        let never = Unreached {
            states,
            transitions,
        };
        let expected = by_the_ways(&made.1, &never, heard);
        let found = found(&made, &never.transitions, &never.states, heard);
        assert_eq!(found, expected, "{run}: {ways:?}, {never:?}, {heard}");
        if expected.is_empty() {
            none += 1;
        } else {
            some += 1;
        }
    }
    // As many as the page's own rule found in the same pictures.
    eprintln!("{some} with a dead end, {none} without");
    assert!(some > 500 && none > 100);
}

/// The circles with the keys down in them that `states` of `diagram` are:
/// what the picture marks.
fn shown(diagram: &WorkflowDiagram, states: &[u32]) -> BTreeSet<(u32, Vec<String>)> {
    let state = |index: &u32| &diagram.states[*index as usize];
    states
        .iter()
        .map(|index| (state(index).circle, state(index).held.clone()))
        .collect()
}

/// How often the walk by the rules and the drawing's ways said the same, and
/// each time they didn't.
#[derive(Default)]
struct Compared {
    same: usize,
    with_some: usize,
    /// Of `different`, those where the drawing finds a dead end more in a
    /// state something leads to here,
    met: usize,
    /// and those where the rules do.
    more: usize,
    different: Vec<(usize, String)>,
}

impl Compared {
    fn compare(&mut self, workflow: &Workflow, heard: Option<&HashSet<String>>) {
        let diagram = diagram(workflow);
        let nothing = HashSet::new();
        let never = unreached(workflow, &diagram, heard.unwrap_or(&nothing));
        let walked = no_way_to_rest(workflow, &diagram, heard, &never.states);
        let drawn = by_the_ways(&diagram, &never, heard.is_some());
        let (walked, drawn) = (shown(&diagram, &walked), shown(&diagram, &drawn));
        self.with_some += usize::from(!drawn.is_empty());
        if walked == drawn {
            self.same += 1;
            return;
        }
        let exits: Vec<String> = workflow
            .exits
            .iter()
            .map(|exit| {
                let steps: Vec<&str> = exit.steps.iter().map(|step| step.action.name()).collect();
                let keys = exit.keys.as_deref().unwrap_or_default();
                let unheard =
                    exit.on == On::Press && heard.is_some_and(|heard| !heard.contains(&exit.id));
                let unheard = if unheard { " (unheard)" } else { "" };
                format!(
                    "{} {:?} {keys} {}{unheard} {steps:?}",
                    exit.from, exit.on, exit.to
                )
            })
            .collect();
        let told = format!(
            "rules {walked:?}, drawing {drawn:?}\n  {}",
            exits.join("\n  ")
        );
        self.more += usize::from(!walked.is_subset(&drawn));
        let nowhere = shown(&diagram, &never.states);
        let mut others = drawn.difference(&walked);
        self.met += usize::from(others.any(|one| !nowhere.contains(one)));
        self.different.push((exits.len(), told));
    }

    fn told(&mut self, what: &str) {
        self.different.sort();
        eprintln!(
            "{what}: {} the same, {} with a dead end, {} different: {} the drawing's alone, {} the rules' alone",
            self.same,
            self.with_some,
            self.different.len(),
            self.met,
            self.more
        );
        for (_, told) in self.different.iter().take(3) {
            eprintln!("{told}");
        }
    }
}

#[test]
fn with_boxes_taken_from_the_workflows_of_lists_the_drawing_s_ways_say_the_same() {
    let base = ProfileValues::from_settings(&crate::settings::get_default_settings());
    let contexts = every_context();
    let mut numbers = Numbers(0x5eed_0790);
    let mut compared = Compared::default();
    for _ in 0..200 {
        let values = random_values(&mut numbers, &base);
        let context = &contexts[numbers.below(contexts.len())];
        let mut made = super::from_lists(&values, 300, context.platform, context.library);
        for _ in 0..numbers.below(12) {
            if !made.workflow.exits.is_empty() {
                let gone = numbers.below(made.workflow.exits.len());
                made.workflow.exits.remove(gone);
            }
        }
        let heard = (context.library != KeyboardImplementation::None)
            .then(|| registration::heard(&values, &made, context.platform, context.library));
        compared.compare(&made.workflow, heard.as_ref());
    }
    compared.told("lists");
    // Only in states nothing leads to here the drawing finds others.
    assert_eq!((compared.met, compared.more), (0, 0));
    assert!(compared.with_some > 20);
}

/// Exits put together by chance, which hardly a page would make: two or
/// three states without a recording, some with one, on two to four keys.
fn by_chance(numbers: &mut Numbers) -> Workflow {
    const KEYS: [&str; 6] = ["f1", "ctrl+f2", "t", "ctrl+t", "option_right", "f3"];
    let mut workflow = Workflow::new(300);
    let idle = 2 + numbers.below(2);
    let circles = idle + 1 + numbers.below(3);
    let (first, keys) = (numbers.below(KEYS.len()), 2 + numbers.below(3));
    for index in 0..circles + numbers.below(10) {
        let from = if index < circles {
            index
        } else {
            numbers.below(circles)
        };
        let to = numbers.below(circles);
        let mut key = KEYS[(first + numbers.below(keys)) % KEYS.len()];
        let on = match numbers.below(20) {
            0 => {
                key = TOGGLE;
                On::Command
            }
            1 => {
                key = OTHER_KEY;
                On::Press
            }
            2..=11 => On::Press,
            12..=16 => On::Release,
            _ => On::Time,
        };
        let steps = match (from < idle, to < idle) {
            (true, false) => vec![Step::of(Action::StartRecording)],
            (false, true) => ending(),
            _ => Vec::new(),
        };
        let id = format!("e{index}");
        let added = exit(&id, from as u32, on, Some(key), to as u32, steps);
        workflow.exits.push(added);
    }
    workflow
}

#[test]
fn over_exits_put_together_by_chance_the_drawing_s_ways_seldom_say_otherwise() {
    let mut numbers = Numbers(0x5eed_0791);
    let mut compared = Compared::default();
    for _ in 0..6000 {
        let workflow = by_chance(&mut numbers);
        // Which of two exits for one event in one state is taken, their
        // order says in the run; the walk by the rules takes either.
        let twice = |exit: &Exit| {
            let mut others = workflow.exits_from(exit.from);
            others.any(|other| {
                let keys = [exit, other].map(|exit| exit.keys.as_deref().unwrap_or_default());
                let alike = keys[0] == keys[1] || same_key(keys[0], keys[1]);
                other.id != exit.id && other.on == exit.on && alike
            })
        };
        if workflow.exits.iter().any(twice) {
            continue;
        }
        let presses = workflow.exits.iter().filter(|exit| exit.on == On::Press);
        let heard: HashSet<String> = presses
            .filter(|_| numbers.below(5) > 0)
            .map(|exit| exit.id.clone())
            .collect();
        compared.compare(&workflow, (numbers.below(10) > 0).then_some(&heard));
    }
    compared.told("by chance");
    // Those that differ are of the four kinds below.
    assert!(compared.different.len() * 20 < compared.same);
    assert!(compared.with_some > 500);
}

/// What the rules find, and what the drawing's ways say, every key heard.
fn both(workflow: &Workflow) -> [BTreeSet<(u32, Vec<String>)>; 2] {
    let drawn = diagram(workflow);
    let presses = workflow.exits.iter().filter(|exit| exit.on == On::Press);
    let heard: HashSet<String> = presses.map(|exit| exit.id.clone()).collect();
    let walked = no_way_to_rest(workflow, &drawn, Some(&heard), &[]);
    let by_ways = by_the_ways(&drawn, &unreached(workflow, &drawn, &heard), true);
    [shown(&drawn, &walked), shown(&drawn, &by_ways)]
}

/// The circle the app's run is in after `events`, 10 ms apart.
fn run_to(workflow: &Workflow, events: &[Event]) -> u32 {
    let mut position = Position::rest();
    let mut now = 1000;
    for event in events {
        now += if *event == Event::Tick { 400 } else { 10 };
        position = step(workflow, &position, *event, now).position;
    }
    position.circle
}

fn made_of(exits: &[(u32, On, &str, u32, Vec<Step>)]) -> Workflow {
    let mut workflow = Workflow::new(300);
    for (index, (from, on, keys, to, steps)) in exits.iter().enumerate() {
        let id = format!("e{index}");
        let added = exit(&id, *from, on.clone(), Some(keys), *to, steps.clone());
        workflow.exits.push(added);
    }
    workflow
}

fn starting() -> Vec<Step> {
    vec![Step::of(Action::StartRecording)]
}

/// F3 does nothing when it goes down, so the drawing leaves its press out;
/// but its release leads to rest, in the run too.
#[test]
fn a_press_that_does_nothing_may_lead_back_by_its_release() {
    let workflow = made_of(&[
        (0, On::Press, "f1", 1, vec![]),
        (1, On::Press, "f3", 1, vec![]),
        (1, On::Release, "f3", 0, vec![]),
    ]);
    let alone = BTreeSet::from([(1, Vec::new())]);
    assert_eq!(both(&workflow), [BTreeSet::new(), alone]);
    let taps = ["f1", "f3"].map(|key| [Event::Press(key), Event::Release(key)]);
    assert_eq!(run_to(&workflow, &taps[0]), 1);
    assert_eq!(run_to(&workflow, &taps.concat()), 0);
}

/// T stays down over state 2, where the drawing follows it no further, and
/// its hold time leads out of 3, in the run too.
#[test]
fn a_key_kept_down_over_a_state_without_a_recording_may_lead_back() {
    let workflow = made_of(&[
        (0, On::Press, "f1", 1, starting()),
        (1, On::Press, "t", 2, ending()),
        (2, On::Press, "f3", 3, starting()),
        (3, On::Time, "t", 0, ending()),
    ]);
    // With T down, 1 leads on to it; 3 without T is a dead end for both.
    let [walked, drawn] = both(&workflow);
    let only_drawn: Vec<u32> = drawn
        .difference(&walked)
        .map(|(circle, _)| *circle)
        .collect();
    assert_eq!(only_drawn, [1, 1]);
    let mut events = vec![
        Event::Press("f1"),
        Event::Release("f1"),
        Event::Press("t"),
        Event::Press("f3"),
    ];
    assert_eq!(run_to(&workflow, &events), 3);
    events.push(Event::Tick);
    assert_eq!(run_to(&workflow, &events), 0);
}

/// F4 stays down over state 2 again, and 1 is come to with its hold time
/// passed: from there it leads on no more, only to 1 without F4, which is
/// marked for both. The drawing shows F4 in 1 only as it was pressed.
#[test]
fn a_key_kept_down_past_its_hold_time_may_be_stuck_where_it_led_on_before() {
    let workflow = made_of(&[
        (0, On::Press, "f4", 1, vec![]),
        (1, On::Time, "f4", 3, starting()),
        (3, On::Press, "t", 2, ending()),
        (2, On::Press, "f5", 0, vec![]),
        (2, On::Release, "t", 1, vec![]),
    ]);
    let alone = (1, Vec::new());
    let held = (1, vec!["f4".to_string()]);
    assert_eq!(
        both(&workflow),
        [
            BTreeSet::from([alone.clone(), held]),
            BTreeSet::from([alone]),
        ]
    );
    let events = [
        Event::Press("f4"),
        Event::Tick,
        Event::Press("t"),
        Event::Release("t"),
        Event::Tick,
    ];
    assert_eq!(run_to(&workflow, &events[..2]), 3);
    assert_eq!(run_to(&workflow, &events), 1);
}

/// Here the drawing is right: with the right Option key down, F3 comes as
/// another combination, which no exit names, while the rules go by the main
/// key alone.
#[test]
fn a_press_beside_a_modifier_that_is_a_key_of_its_own_counts_for_the_rules_alone() {
    let workflow = made_of(&[
        (0, On::Press, "option_right", 1, starting()),
        (1, On::Release, "option_right", 2, vec![]),
        (1, On::Press, "f3", 0, ending()),
    ]);
    let without_ways = (2, Vec::new());
    let held = (1, vec!["option_right".to_string()]);
    assert_eq!(
        both(&workflow),
        [
            BTreeSet::from([without_ways.clone()]),
            BTreeSet::from([held, without_ways]),
        ]
    );
    let pressed = [
        Event::Press("option_right"),
        Event::Press("option_right+f3"),
    ];
    assert_eq!(run_to(&workflow, &pressed), 1);
}

fn testdata(file: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/components/settings/workflow/testdata")
        .join(file)
}

/// `deadEnds.json`: the workflows of `states.json` with one box gone, as
/// `without` of `stateWorkflows.ts` takes it away, and the states found.
#[test]
fn the_component_tests_read_the_states_this_finds() {
    let states: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(testdata("states.json")).unwrap()).unwrap();
    let mut written: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for (n, gone) in [(1, "w2"), (4, "w2"), (4, "w4")] {
        let mut read = Workflow::from_json(
            &json!({ "format": 1, "hold_ms": 300, "exits": states[n]["editing"]["exits"] }),
        )
        .unwrap();
        read.exits.retain(|exit| exit.id != gone);
        let drawn = diagram(&read);
        // The states stay as they are, so the page's test need only leave
        // the box's ways out.
        assert_eq!(
            serde_json::to_value(&drawn.states).unwrap(),
            states[n]["view"]["diagram"]["states"],
            "{n} without {gone}"
        );
        let presses = read.exits.iter().filter(|exit| exit.on == On::Press);
        let heard: HashSet<String> = presses.map(|exit| exit.id.clone()).collect();
        let found = no_way_to_rest(&read, &drawn, Some(&heard), &[]);
        written.insert(format!("{n} {gone}"), found);
    }
    let text = serde_json::to_string(&written).unwrap() + "\n";
    let path = testdata("deadEnds.json");
    if std::env::var_os("DANYWHERE_WRITE_WORKFLOW_VIEWS").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    assert!(
        std::fs::read_to_string(&path).unwrap_or_default() == text,
        "{} is not what the program says; write it anew with DANYWHERE_WRITE_WORKFLOW_VIEWS=1",
        path.display()
    );
}

/// A way back whose key this system doesn't register is none; nor is a
/// command from outside, which ends every recording of the factory's.
#[test]
fn a_press_not_registered_and_a_command_lead_nobody_back() {
    let states: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(testdata("states.json")).unwrap()).unwrap();
    let mut read = Workflow::from_json(
        &json!({ "format": 1, "hold_ms": 300, "exits": states[1]["editing"]["exits"] }),
    )
    .unwrap();
    let drawn = diagram(&read);
    let presses = read.exits.iter().filter(|exit| exit.on == On::Press);
    let mut heard: HashSet<String> = presses.map(|exit| exit.id.clone()).collect();
    let circles = |found: Vec<u32>, drawn: &WorkflowDiagram| -> BTreeSet<u32> {
        let circle = |index: u32| drawn.states[index as usize].circle;
        found.into_iter().map(circle).collect()
    };
    let none = BTreeSet::new();
    let all = no_way_to_rest(&read, &drawn, Some(&heard), &[]);
    assert_eq!(circles(all, &drawn), none);
    heard.remove("w2");
    let without = no_way_to_rest(&read, &drawn, Some(&heard), &[]);
    assert_eq!(circles(without, &drawn), BTreeSet::from([9]));
    let nothing_leads_there = no_way_to_rest(&read, &drawn, Some(&heard), &[3]);
    assert_eq!(circles(nothing_leads_there, &drawn), none);
    let unheard = no_way_to_rest(&read, &drawn, None, &[]);
    assert_eq!(circles(unheard, &drawn), none);

    // 1, the recording that runs on, ends by x8 or over the instruction;
    // 7, the instruction, by x30. Without both only commands end them.
    read.exits
        .retain(|exit| exit.id != "x8" && exit.id != "x30");
    let drawn = diagram(&read);
    let presses = read.exits.iter().filter(|exit| exit.on == On::Press);
    let heard: HashSet<String> = presses.map(|exit| exit.id.clone()).collect();
    let found = no_way_to_rest(&read, &drawn, Some(&heard), &[]);
    assert!(circles(found, &drawn).is_superset(&BTreeSet::from([7])));
}

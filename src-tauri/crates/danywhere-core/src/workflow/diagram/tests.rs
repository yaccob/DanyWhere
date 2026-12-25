//! The drawing of the runs that forget a key handed on to the app in front
//! beside the one of those that remember every such key: the two are the
//! same to the letter, the numbers of the circles too, for the workflows
//! there are and for lists made at random, and show the same for exits put
//! together at random, which no page would make. And how many runs a drawing
//! takes with many keys, counted, never timed.

use std::collections::BTreeSet;

use super::super::tests::many_keys::{growing, listed, KINDS};
use super::super::tests::random_lists::{random_values, Numbers};
use super::super::tests::{ending, every_context, exit, on_macos, users_keys};
use super::super::{from_lists, CheckContext, TOGGLE};
use super::*;
use crate::end_keys::EndKey;
use crate::profiles::ProfileValues;

/// The runs that remember every key handed on, however many there are.
fn every_run(workflow: &Workflow) -> Runs {
    runs_of(
        workflow,
        &mut Read::of(workflow),
        None,
        Waits::every(),
        MOST_RUNS,
    )
}

/// The runs that forget those nothing waits for, however few there are.
fn forgetting_runs(workflow: &Workflow) -> Runs {
    runs_of(
        workflow,
        &mut Read::of(workflow),
        None,
        Waits::of(workflow),
        MOST_RUNS,
    )
}

/// How much was compared.
#[derive(Debug, Default)]
struct Compared {
    workflows: usize,
    /// Those with more runs where every key handed on is remembered.
    fewer: usize,
    /// Those whose every run was too many to follow.
    left_out: usize,
}

impl Compared {
    fn compare(&mut self, name: &str, workflow: &Workflow) {
        let (all, runs) = (every_run(workflow), forgetting_runs(workflow));
        if all.cut {
            self.left_out += 1;
            return;
        }
        self.workflows += 1;
        assert!(runs.runs.len() <= all.runs.len(), "{name}");
        self.fewer += usize::from(runs.runs.len() < all.runs.len());
        let (all, drawn) = (drawn_from(all), drawn_from(runs));
        assert!(
            drawn == all,
            "{name}:\n{}\ninstead of\n{}\nfor {}",
            serde_json::to_string(&drawn).unwrap(),
            serde_json::to_string(&all).unwrap(),
            serde_json::to_string(&workflow.to_json()).unwrap(),
        );
    }
}

/// `usual`, or as many cases as `DANYWHERE_DIAGRAM_CASES` says, for a longer
/// run by hand.
fn cases(usual: usize) -> usize {
    match std::env::var("DANYWHERE_DIAGRAM_CASES") {
        Ok(cases) => cases.parse().expect("a number of cases"),
        Err(_) => usual,
    }
}

fn factory(context: &CheckContext) -> ProfileValues {
    let facts = crate::settings::SystemFacts {
        platform: Some(context.platform),
        ..Default::default()
    };
    ProfileValues::from_settings(&crate::settings::get_default_settings_for(&facts))
}

#[test]
fn the_workflows_there_are_drawn_as_from_every_run() {
    let mut compared = Compared::default();
    for context in every_context() {
        let (platform, library) = (context.platform, context.library);
        let mut add = |what: &str, values: &ProfileValues| {
            for hold_ms in [100, 300] {
                let workflow = from_lists(values, hold_ms, platform, library).workflow;
                let name = format!("{what} on {platform:?} with {library:?}, {hold_ms} ms");
                compared.compare(&name, &workflow);
                compared.compare(&format!("{name}, merged"), &workflow.merged());
            }
        };
        add("the user's keys", &users_keys::users_keys());
        add("the factory's keys", &factory(&context));
        for template in super::super::templates::Template::ALL {
            let lists = template.lists(platform);
            let mut values = factory(&context);
            values.start_keys = lists.start_keys;
            values.hold_keys = lists.hold_keys;
            values.end_keys = lists.end_keys;
            values.instruction_keys = lists.instruction_keys;
            add(&format!("{template:?}"), &values);
        }
    }
    for kind in KINDS {
        for (keys, workflow) in growing(kind, 7, &on_macos()).iter().enumerate() {
            compared.compare(&format!("{kind:?} with {keys} keys"), workflow);
        }
    }
    for keys in 2..9 {
        compared.compare(&format!("{keys} listed"), &listed(keys, &on_macos()));
    }
    eprintln!("{compared:?}");
    assert!(compared.fewer > 5 && compared.left_out == 0, "{compared:?}");
}

#[test]
fn random_lists_are_drawn_as_from_every_run() {
    let mut compared = Compared::default();
    let mut numbers = Numbers(0x5eed_2026_1226);
    let contexts = every_context();
    for case in 0..cases(150) {
        let context = &contexts[numbers.below(contexts.len())];
        let mut values = random_values(&mut numbers, &factory(context));
        // Hold keys enough that several are handed on one after the other.
        for keys in ["ctrl+f1", "shift+f2", "f3"].iter().take(numbers.below(4)) {
            values.hold_keys.push(EndKey {
                id: format!("more_{keys}"),
                shortcut: keys.to_string(),
                ..EndKey::default()
            });
        }
        let made = from_lists(&values, 300, context.platform, context.library);
        compared.compare(&format!("lists {case}"), &made.workflow);
    }
    eprintln!("{compared:?}");
    assert!(compared.fewer > 5 && compared.left_out == 0, "{compared:?}");
}

/// Exits put together at random: any event out of any circle to any other,
/// on keys that share a main key or modifiers, modifiers alone among them,
/// and now and then a key handed on.
fn random_exits(numbers: &mut Numbers) -> Workflow {
    const KEYS: [&str; 8] = [
        "ctrl+a",
        "a",
        "b",
        "ctrl",
        "ctrl+shift+c",
        "shift",
        "shift+b",
        "option_right",
    ];
    let mut workflow = Workflow::new(300);
    let circles = 2 + numbers.below(4);
    let keys = 2 + numbers.below(3);
    let first = numbers.below(KEYS.len());
    for index in 0..4 + numbers.below(12) {
        // Rest is left first, so that most of the exits are come to.
        let from = if index < 2 { 0 } else { numbers.below(circles) };
        let to = numbers.below(circles);
        let mut key = KEYS[(first + numbers.below(keys)) % KEYS.len()];
        let handed_on = KEYS[(first + numbers.below(keys)) % KEYS.len()];
        let on = match numbers.below(if from == 0 { 12 } else { 20 }) {
            0 => {
                key = TOGGLE;
                On::Command
            }
            // No hold time runs at rest, which the checks refuse.
            1 | 2 if from == 0 => On::Press,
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
        let mut steps = match (from, to) {
            (0, 0) => Vec::new(),
            (0, _) => vec![Step::of(Action::StartRecording)],
            (_, 0) => ending(),
            _ => Vec::new(),
        };
        if numbers.below(3) == 0 {
            steps.push(Step {
                key: Some(handed_on.to_string()),
                ..Step::of(Action::PassKey)
            });
        }
        let id = format!("e{index}");
        let mut added = exit(&id, from as u32, on, Some(key), to as u32, steps);
        if added.on == On::Time && numbers.below(3) == 0 {
            added.ms = Some(500);
        }
        // One exit for a key and an event, as the checks ask of a workflow.
        let twice = |other: &Exit| {
            (other.from, &other.on) == (added.from, &added.on)
                && (other.keys == added.keys
                    || same_key(
                        other.keys.as_deref().unwrap_or_default(),
                        added.keys.as_deref().unwrap_or_default(),
                    ))
        };
        if !workflow.exits.iter().any(twice) {
            workflow.exits.push(added);
        }
    }
    workflow
}

/// What a drawing shows, without its numbers: every state as its circle and
/// keys down, and each way out of it.
fn shown(diagram: &WorkflowDiagram) -> BTreeSet<String> {
    let state = |at: u32| {
        let state = &diagram.states[at as usize];
        format!("{}{:?}", state.circle, state.held)
    };
    let ways = diagram.transitions.iter().map(|way| {
        format!(
            "{} {:?} {} -> {:?}: {:?} {:?}",
            state(way.from),
            way.on,
            way.keys,
            way.to.map(state),
            way.exit,
            way.steps
        )
    });
    ways.chain((0..diagram.states.len() as u32).map(state))
        .collect()
}

/// Exits as no page makes them draw a circle once less now and then where a
/// key is forgotten; what is shown stays the same, and the drawing is the
/// one of every run as long as those are few. In less than one of ten
/// thousand the runs that remember have one way more, which no keyboard has:
/// a modifier alone, handed on once as ⌥ and once as ⌃⌥, is down twice.
#[test]
fn exits_put_together_at_random_are_drawn_as_from_every_run() {
    let mut numbers = Numbers(0x5eed_2026_1227);
    let (mut fewer, mut apart, mut many, mut otherwise) = (0, 0, 0, 0);
    let cases = cases(600);
    for case in 0..cases {
        let workflow = random_exits(&mut numbers);
        let name = || {
            let exits = serde_json::to_string(&workflow.to_json()).unwrap();
            format!("exits {case}: {exits}")
        };
        let (all, forgetting) = (every_run(&workflow), forgetting_runs(&workflow));
        assert!(!forgetting.cut, "{}", name());
        if all.cut {
            continue;
        }
        fewer += usize::from(forgetting.runs.len() < all.runs.len());
        let few = all.runs.len() <= MOST_REMEMBERING;
        many += usize::from(!few);
        let all = drawn_from(all);
        let forgetting = drawn_from(forgetting);
        let (here, there) = (shown(&forgetting), shown(&all));
        if here != there {
            let apart: Vec<_> = here.symmetric_difference(&there).collect();
            eprintln!("shown otherwise: {apart:?} in {}", name());
            otherwise += 1;
        }
        apart += usize::from(forgetting != all);
        assert!(!few || diagram(&workflow) == all, "{}", name());
    }
    eprintln!("{fewer} with fewer runs, {apart} drawn otherwise, {many} of many runs");
    assert!(fewer > 50);
    assert!(otherwise * 10_000 <= cases, "{otherwise} of {cases}");
}

/// At most about quadratic: ten runs and ways out of them for each pair of keys,
/// however the keys came into the workflow. Remembering every key handed on,
/// one hold key more was several times the runs.
#[test]
fn the_runs_grow_with_the_keys_and_never_double_with_each() {
    const KEYS: [usize; 3] = [12, 24, 36];
    let counted = |name: &str, workflow_of: &dyn Fn(usize) -> Workflow| {
        for keys in KEYS {
            let workflow = workflow_of(keys);
            let Runs { runs, ways, cut } = runs_drawn(&workflow, None);
            assert!(!cut);
            let steps = runs.len() + ways.iter().map(Vec::len).sum::<usize>();
            eprintln!(
                "{name}: {} runs, {steps} steps with {keys} keys",
                runs.len()
            );
            assert!(
                steps <= 10 * keys * keys,
                "{name}: {steps} steps with {keys} keys"
            );
        }
    };
    counted("the lists", &|keys| listed(keys, &on_macos()));
    for kind in KINDS {
        let grown = |keys| growing(kind, keys, &on_macos()).pop().unwrap();
        counted(&format!("{kind:?}"), &grown);
    }
}

/// The lists `hold` hold keys and `instruction` instruction keys make beside
/// a key that starts and ends: each instruction key comes with the modifiers
/// of every hold key too.
fn held_beside_instructions(hold: usize, instruction: usize) -> Workflow {
    const WITH: [&str; 6] = [
        "ctrl",
        "shift",
        "option",
        "command",
        "ctrl+shift",
        "ctrl+option",
    ];
    let context = on_macos();
    let entry = |id: String, shortcut: String| EndKey {
        id,
        shortcut,
        ..EndKey::default()
    };
    let mut values = factory(&context);
    values.start_keys.truncate(1);
    values.end_keys.truncate(1);
    values.hold_keys = (0..hold)
        .map(|at| entry(format!("hold{at}"), format!("{}+f{}", WITH[at % 6], at + 1)))
        .collect();
    values.instruction_keys = (0..instruction)
        .map(|at| {
            entry(
                format!("instruction{at}"),
                format!("{}", (b'a' + at as u8) as char),
            )
        })
        .collect();
    from_lists(&values, 300, context.platform, context.library).workflow
}

/// Which keys hold a recording is read out of the whole workflow: once for a
/// drawing, never again for each press of each run, which took many seconds
/// with ten hold and instruction keys.
#[test]
fn the_whole_workflow_is_not_read_again_for_each_press() {
    use super::super::registration::tests::HOLDING_READ;
    for (hold, instruction) in [(3, 3), (6, 4)] {
        let workflow = held_beside_instructions(hold, instruction);
        let circles: HashSet<u32> = workflow.exits.iter().map(|exit| exit.to).collect();
        let before = HOLDING_READ.get();
        let drawn = diagram(&workflow);
        let read = HOLDING_READ.get() - before;
        eprintln!(
            "{hold} and {instruction}: read {read} times, {} circles",
            circles.len()
        );
        assert!(drawn.states.len() > circles.len());
        assert!(read <= 1, "read {read} times for {} circles", circles.len());
    }
}

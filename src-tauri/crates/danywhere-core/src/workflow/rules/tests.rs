//! The file of the rules read, held against the checks for every row of
//! steps, and against the run for every small workflow in every order of
//! its keys; and the ways through two whole workflows it was written with
//! (`tests/rules_cases.json`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use serde_json::Value;

use super::super::checks::phases_of;
use super::super::evaluator::{Evaluator, Happening, Place};
use super::super::keys_at::{keys_at, KeyDownAt};
use super::super::model::{Exit, Workflow, REST};
use super::super::tests::{exit, on_macos};
use super::super::{check, Need, Phase, Problem};
use super::*;

const ACTIONS: [Action; 16] = [
    Action::StartRecording,
    Action::StartSecret,
    Action::RevealRecording,
    Action::DiscardRecording,
    Action::PassKey,
    Action::StopRecording,
    Action::Recognize,
    Action::StartInstruction,
    Action::PostProcess,
    Action::PostProcessWithInstruction,
    Action::History,
    Action::Insert,
    Action::Clipboard,
    Action::TypeText,
    Action::SendKey,
    Action::CheckNames,
];
const KEY_VALUES: [KeyIs; 3] = [KeyIs::Up, KeyIs::Down, KeyIs::Held];

fn file() -> Value {
    serde_json::from_str(include_str!("../workflow-rules.json")).unwrap()
}

fn ids(list: &Value) -> BTreeSet<String> {
    let ids = list.as_array().unwrap().iter();
    ids.map(|one| one["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_file_reads_and_names_every_event_and_every_action() {
    let file = file();
    assert_eq!(file["rest"]["state"], REST);
    let actions: BTreeSet<String> = ACTIONS.iter().map(|one| one.name().to_string()).collect();
    let mut effects = ids(&file["effects"]);
    effects.insert("post_process_with_instruction".to_string());
    assert_eq!(effects, actions);
    for action in &ACTIONS {
        assert!(rules().cases(action).next().is_some(), "{action:?}");
    }
    for on in [On::Press, On::Release, On::Time, On::Command] {
        let id = event_id(&on);
        assert!(rules().events.iter().any(|rule| rule.id == id), "{id}");
        assert!(
            rules().unanswered.iter().any(|rule| rule.event == id),
            "{id}"
        );
    }
}

#[test]
fn a_key_goes_down_once_is_held_once_and_goes_up() {
    let after = |on: On| KEY_VALUES.map(|key| rules().after(&on, key));
    use KeyIs::{Down, Held, Up};
    assert_eq!(after(On::Press), [Some(Down), None, None]);
    assert_eq!(after(On::Time), [None, Some(Held), None]);
    assert_eq!(after(On::Release), [None, Some(Up), Some(Up)]);
    assert_eq!(after(On::Command), KEY_VALUES.map(Some));
    assert_eq!(after(On::Unknown("later".into())), [None; 3]);
    let row = |recording, began_it| rules().unanswered("release", recording, began_it).unwrap();
    assert_eq!(row(Recording::Text, true).key(), Some(Up));
    assert_eq!(row(Recording::Text, true).to, Leads::Same);
    assert_eq!(row(Recording::Secret, false).to, Leads::Same);
    assert_eq!(row(Recording::Secret, true).to, Leads::Origin);
    assert_eq!(
        KEY_VALUES.map(|key| rules().at_rest(key)),
        [true, false, false]
    );
    assert_eq!(rules().moves_its_key(&Action::PassKey), Some(Up));
    assert_eq!(rules().moves_its_key(&Action::SendKey), None);
}

// ---- The steps -------------------------------------------------------------------

/// What an exit with `steps` leaves by the file, begun with `recording`;
/// `None` where one of its steps lacks what it needs or something spoken
/// would get lost.
fn by_the_file(steps: &[Action], recording: Recording) -> Option<Recording> {
    let mut now = Now::with(recording);
    let among = |some: &[String], action: &Action| some.iter().any(|one| one == action.name());
    for (at, action) in steps.iter().enumerate() {
        now = rules().step(action, &now)?;
        let of_it = |rule: &&EffectRule| {
            let mut cases = rule.cases.iter();
            rule.id == action.name()
                || cases.any(|case| case.stored_as.as_deref() == Some(action.name()))
        };
        let rule = rules().effects.iter().find(of_it)?;
        let beside = rule.beside.is_empty() || steps.iter().any(|one| among(&rule.beside, one));
        let right =
            rule.right_after.is_empty() || at > 0 && among(&rule.right_after, &steps[at - 1]);
        if !beside || !right || steps.iter().any(|one| among(&rule.never_with, one)) {
            return None;
        }
    }
    let mut ends = rules().exit_ends.iter().filter(|end| end.on.is_empty());
    let whole = ends.all(|end| end.any.iter().any(|one| one.met(&now)));
    whole.then_some(now.recording)
}

/// The same by the checks (`checks::simulate`).
fn by_the_checks(steps: &[Action], recording: Recording) -> Option<Recording> {
    let of = |action: &Action| match action {
        Action::PassKey | Action::SendKey => Step::with_key(action.clone(), "Enter"),
        Action::TypeText => Step::type_text("."),
        _ => Step::of(action.clone()),
    };
    let steps = steps.iter().map(of).collect();
    let mut workflow = Workflow::new(300);
    let from = u32::from(recording != Recording::None);
    let start = match recording {
        Recording::None => None,
        Recording::Secret => Some(Action::StartSecret),
        Recording::Text => Some(Action::StartRecording),
        Recording::Instruction => Some(Action::StartInstruction),
    };
    if let Some(start) = start {
        let steps = vec![Step::of(start)];
        workflow.exits = vec![exit("start", REST, On::Press, Some("a"), 1, steps)];
    }
    workflow
        .exits
        .push(exit("row", from, On::Press, Some("b"), 2, steps));
    let wrong = |problem: &Problem| match problem {
        Problem::StepNeeds { exit, need, .. } => exit == "row" && *need != Need::PassingKeys,
        Problem::CheckNamesPlace { .. } | Problem::CheckNamesBesidePostProcess { .. } => true,
        _ => false,
    };
    if check(&workflow, &on_macos()).iter().any(wrong) {
        return None;
    }
    Some(match phases_of(&workflow)[&2] {
        Phase::Idle => Recording::None,
        Phase::Secret => Recording::Secret,
        Phase::Text => Recording::Text,
        Phase::Instruction => Recording::Instruction,
    })
}

/// Every row of up to four steps, from each recording there is.
#[test]
fn the_checks_say_of_every_row_of_steps_what_the_file_says() {
    let mut rows = 0;
    let mut possible = 0;
    let mut differ: Vec<String> = Vec::new();
    for recording in [
        Recording::None,
        Recording::Secret,
        Recording::Text,
        Recording::Instruction,
    ] {
        let mut todo: Vec<Vec<Action>> = vec![Vec::new()];
        while let Some(steps) = todo.pop() {
            rows += 1;
            let file = by_the_file(&steps, recording);
            let checks = by_the_checks(&steps, recording);
            possible += usize::from(file.is_some());
            if file != checks {
                let names: Vec<&str> = steps.iter().map(Action::name).collect();
                differ.push(format!(
                    "{recording:?}, {}: file {file:?}, checks {checks:?}",
                    names.join(" · ")
                ));
            }
            if steps.len() < 4 {
                todo.extend(ACTIONS.iter().map(|action| {
                    let mut longer = steps.clone();
                    longer.push(action.clone());
                    longer
                }));
            }
        }
    }
    eprintln!("{rows} rows, {possible} possible");
    differ.sort_by_key(String::len);
    assert!(differ.is_empty(), "{differ:#?}");
}

/// The rows the file was written with, each with whether it is allowed.
#[test]
fn the_rows_the_rules_were_written_with_are_allowed_as_they_say() {
    #[derive(Deserialize)]
    struct Row {
        steps: Vec<Action>,
        recording: Recording,
        allowed: bool,
        then: Option<Recording>,
        #[serde(default)]
        left_out: Vec<String>,
    }
    let cases: Value = serde_json::from_str(include_str!("../tests/rules_cases.json")).unwrap();
    let rows: Vec<Row> = serde_json::from_value(cases["steps"].clone()).unwrap();
    assert_eq!(rows.len(), 24);
    for row in rows {
        let then = by_the_file(&row.steps, row.recording);
        let steps: Vec<Step> = row.steps.iter().cloned().map(Step::of).collect();
        let left_out = |at: usize| rules().left_out(&steps[at], &steps[at..]);
        let left_out: Vec<&str> = (0..steps.len())
            .filter(|at| row.allowed && left_out(*at))
            .map(|at| steps[at].action.name())
            .collect();
        assert_eq!(left_out, row.left_out);
        assert_eq!(then.is_some(), row.allowed, "{:?}", row.steps);
        assert!(
            !row.allowed || row.then.is_none() || then == row.then,
            "{:?}",
            row.steps
        );
    }
}

// ---- The ways through whole workflows ----------------------------------------------

#[derive(serde::Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Moved {
    on: String,
    keys: String,
    down: Vec<String>,
}

/// Every way of `workflow` from rest to rest, each exit once at most, by
/// what the rules say of the keys; without the commands from outside and
/// the keys a state ignores.
fn ways(workflow: &Workflow) -> BTreeSet<Vec<Moved>> {
    struct Way<'w> {
        circle: u32,
        keys: BTreeMap<String, KeyIs>,
        taken: Vec<&'w str>,
        moved: Vec<Moved>,
    }
    let mut found = BTreeSet::new();
    let mut todo = vec![Way {
        circle: REST,
        keys: BTreeMap::new(),
        taken: Vec::new(),
        moved: Vec::new(),
    }];
    while let Some(way) = todo.pop() {
        for exit in workflow.exits_from(way.circle) {
            let ignored = exit.to == exit.from && exit.steps.is_empty();
            if exit.on == On::Command || ignored || way.taken.contains(&exit.id.as_str()) {
                continue;
            }
            let named = exit.keys.clone().unwrap();
            let is = way.keys.get(&named).copied().unwrap_or(KeyIs::Up);
            let Some(after) = rules().after(&exit.on, is) else {
                panic!("{} can't happen after {:?}", exit.id, way.moved);
            };
            let mut keys = way.keys.clone();
            keys.insert(named.clone(), after);
            let mut moved = way.moved.clone();
            moved.push(Moved {
                on: exit.on.name().to_string(),
                keys: named,
                down: keys
                    .iter()
                    .filter(|(_, is)| **is != KeyIs::Up)
                    .map(|(keys, _)| keys.clone())
                    .collect(),
            });
            if exit.to == REST {
                assert!(keys.values().all(|is| rules().at_rest(*is)), "{moved:?}");
                found.insert(moved);
                continue;
            }
            let mut taken = way.taken.clone();
            taken.push(&exit.id);
            todo.push(Way {
                circle: exit.to,
                keys,
                taken,
                moved,
            });
        }
    }
    found
}

#[test]
fn the_ways_through_the_two_workflows_are_the_ones_the_rules_were_written_with() {
    let cases: Value = serde_json::from_str(include_str!("../tests/rules_cases.json")).unwrap();
    let factory: Value = serde_json::from_str(include_str!("../factory-macos.json")).unwrap();
    let mut counts = Vec::new();
    for case in cases["cases"].as_array().unwrap() {
        // The others have events no exit of theirs names, or a dictation at
        // work: the evaluator's tests go them.
        if case["step"] != 3 {
            continue;
        }
        let mut stored = factory.clone();
        if let Some(exits) = case.get("exits") {
            stored["exits"] = exits.clone();
        }
        let workflow = Workflow::from_json(&stored).unwrap();
        let expected: BTreeSet<Vec<Moved>> = serde_json::from_value(case["ways"].clone()).unwrap();
        assert_eq!(case["ways"].as_array().unwrap().len(), expected.len());
        let found = ways(&workflow);
        assert!(found == expected, "{}", case["workflow"]);
        counts.push(found.len());
    }
    assert_eq!(counts, [38, 40]);
}

// ---- Every small workflow, every order of its keys -----------------------------------

const KEYS: [&str; 2] = ["a", "ctrl+b"];
const HOLD_MS: u64 = 300;
/// The moment of every event: far from zero, so a hold time can lie behind.
const NOW_MS: u64 = 1_000_000;

fn is(place: &Place, key: usize) -> KeyIs {
    let mut down = place.down.iter();
    match down.find(|down| down.keys == KEYS[key]) {
        None => KeyIs::Up,
        Some(down) if down.held => KeyIs::Held,
        Some(_) => KeyIs::Down,
    }
}

/// `place` with its moments moved, so that two that differ only in when the
/// keys went down are one: the order they went down in stays, and whether a
/// hold time is over by now.
fn at_now(mut place: Place, now_ms: u64) -> Place {
    for (nr, down) in place.down.iter_mut().enumerate() {
        let over = down.held || down.since_ms + HOLD_MS <= now_ms;
        let ago = if over { 2 * HOLD_MS } else { 10 };
        down.since_ms = NOW_MS - ago + nr as u64;
    }
    place
}

/// Every order of the keys' events in `workflow` from rest, followed until
/// nothing new comes: the places it comes to, each with whether an exit leads
/// there, as rest is come to at the start; any other is what became of one
/// when a key went up unasked. An exit is taken only where its key is as the
/// rules need it, and only a repeat does nothing.
fn followed(workflow: &Workflow, taken: &mut HashSet<String>) -> HashMap<Place, bool> {
    let evaluator = Evaluator::of(workflow);
    let mut known = HashMap::from([(Place::rest(), true)]);
    let mut todo = VecDeque::from([Place::rest()]);
    while let Some(place) = todo.pop_front() {
        let mut events: Vec<(Happening, u64)> = Vec::new();
        for key in KEYS.map(str::to_string) {
            events.push((Happening::Press(key.clone()), NOW_MS));
            events.push((Happening::Release(key), NOW_MS));
        }
        // The next hold time, and long enough for every one, waited for or
        // not.
        events.push((Happening::TimePassed, NOW_MS + HOLD_MS - 10));
        events.push((Happening::TimePassed, NOW_MS + 2 * HOLD_MS));
        for (event, now_ms) in events {
            let name = || format!("{event:?} at {place:?}: {workflow:?}");
            let answer = evaluator.step(&place, &event, now_ms);
            let mut state = place.state;
            let mut keys = [is(&place, 0), is(&place, 1)];
            let mut arrived = false;
            for id in &answer.taken {
                let mut exits = workflow.exits_from(state);
                let exit = exits.find(|exit| exit.id == *id).expect("of its state");
                let key = KEYS
                    .iter()
                    .position(|key| Some(*key) == exit.keys.as_deref());
                let after = rules().after(&exit.on, keys[key.unwrap()]);
                keys[key.unwrap()] = after.unwrap_or_else(|| panic!("{id}, {}", name()));
                state = exit.to;
                // A hold time over before its key's release is told is taken
                // with it, and then the key goes up in the state it led to.
                arrived = match event {
                    Happening::Release(_) => exit.on == On::Release,
                    Happening::Press(_) => exit.on == On::Press,
                    _ => true,
                };
                taken.insert(id.clone());
            }
            // Behind them only waits for keys that are up.
            for id in &answer.over {
                let mut exits = workflow.exits_from(state);
                let exit = exits.find(|exit| exit.id == *id).expect("of its state");
                assert_ne!(state, REST, "{}", name());
                for exit in workflow.exits_from(state) {
                    let key = KEYS
                        .iter()
                        .position(|key| Some(*key) == exit.keys.as_deref());
                    let waits = exit.on == On::Release && exit.steps.is_empty();
                    assert!(waits && keys[key.unwrap()] == KeyIs::Up, "{}", name());
                }
                state = exit.to;
                taken.insert(id.clone());
            }
            assert_eq!(answer.place.state, state, "{}", name());
            let next = at_now(answer.place, now_ms);
            match known.get_mut(&next) {
                Some(known) => *known |= arrived,
                None => {
                    known.insert(next.clone(), arrived);
                    todo.push_back(next);
                }
            }
        }
    }
    known
}

/// Which keys are down in each state of `workflow`, read off the places it
/// comes to.
fn down_by(places: &HashMap<Place, bool>) -> HashMap<u32, Vec<KeyDownAt>> {
    let mut states: HashMap<u32, Vec<(&Place, bool)>> = HashMap::new();
    for (place, arrived) in places {
        let state = states.entry(place.state).or_default();
        state.push((place, *arrived));
    }
    let down_in = |places: Vec<(&Place, bool)>| {
        let down = (0..KEYS.len()).filter_map(|key| {
            let ways: Vec<KeyIs> = places.iter().map(|(place, _)| is(place, key)).collect();
            let mut arrivals = places.iter().filter(|(_, arrived)| *arrived);
            let down = ways.iter().any(|is| *is != KeyIs::Up);
            down.then(|| KeyDownAt {
                keys: KEYS[key].to_string(),
                main_key: KEYS[key].trim_start_matches("ctrl+").to_string(),
                always: arrivals.all(|(place, _)| is(place, key) != KeyIs::Up),
                held: !ways.contains(&KeyIs::Down),
                pressable: ways.contains(&KeyIs::Up),
            })
        });
        down.collect()
    };
    states
        .into_iter()
        .map(|(state, places)| (state, down_in(places)))
        .collect()
}

/// Every workflow of up to three states, two keys and `most` exits, each
/// once however its states are numbered.
fn small_workflows(most: usize, each: &mut impl FnMut(&Workflow)) {
    let mut all: Vec<Exit> = Vec::new();
    for from in 0..3 {
        for on in [On::Press, On::Release, On::Time] {
            for keys in KEYS {
                for to in 0..3 {
                    // What a state ignores has its own test.
                    if on == On::Press && from == to {
                        continue;
                    }
                    let id = format!("{from}-{}-{keys}-{to}", on.name());
                    all.push(exit(&id, from, on.clone(), Some(keys), to, Vec::new()));
                }
            }
        }
    }
    add(&all, most, &mut Vec::new(), each);
}

/// `exits` with up to `left` of `all` added, in the order of `all`.
fn add(all: &[Exit], left: usize, exits: &mut Vec<Exit>, each: &mut impl FnMut(&Workflow)) {
    let mut reached = vec![REST];
    for _ in 0..3 {
        for exit in exits.iter() {
            if reached.contains(&exit.from) && !reached.contains(&exit.to) {
                reached.push(exit.to);
            }
        }
    }
    let first_found = !reached.contains(&2) || reached.get(1) == Some(&1);
    let whole = exits.iter().all(|exit| reached.contains(&exit.from));
    if whole && first_found && !exits.is_empty() {
        let mut workflow = Workflow::new(HOLD_MS);
        workflow.exits = exits.clone();
        each(&workflow);
    }
    if left == 0 {
        return;
    }
    for (at, one) in all.iter().enumerate() {
        let same =
            |other: &Exit| (other.from, &other.on, &other.keys) == (one.from, &one.on, &one.keys);
        if exits.iter().any(same) {
            continue;
        }
        exits.push(one.clone());
        add(&all[at + 1..], left - 1, exits, each);
        exits.pop();
    }
}

/// What the page is told of the keys down is what every order of the keys
/// comes to, and what it is told can't be never happens, for every small
/// workflow, whether a person would draw it or not.
#[test]
fn every_small_workflow_goes_by_the_rules_in_every_order_of_its_keys() {
    let most = std::env::var("DANYWHERE_RULES_EXITS");
    let most = most.ok().and_then(|most| most.parse().ok()).unwrap_or(3);
    let began = std::time::Instant::now();
    let (mut workflows, mut places, mut impossible) = (0, 0, 0);
    small_workflows(most, &mut |workflow| {
        let mut taken = HashSet::new();
        let found = followed(workflow, &mut taken);
        workflows += 1;
        places += found.len();
        let down = down_by(&found);
        for at in keys_at(workflow) {
            // A state no order comes to has no key down.
            let expected = down.get(&at.circle).cloned().unwrap_or_default();
            let mut told = at.down;
            told.sort_by_key(|one| KEYS.iter().position(|key| *key == one.keys));
            assert_eq!(told, expected, "state {}: {workflow:?}", at.circle);
        }
        let said = super::super::impossible::impossible(workflow);
        impossible += said.len();
        for exit in &workflow.exits {
            let mut said = said.iter().filter(|one| one.exit == exit.id);
            let never = said.any(|one| one.code != "rest-with-key-down");
            assert!(
                !(never && taken.contains(&exit.id)),
                "{}: {workflow:?}",
                exit.id
            );
            // A press never taken in a state that is come to is said.
            let missing = exit.on == On::Press && !never && down.contains_key(&exit.from);
            assert!(
                !missing || taken.contains(&exit.id),
                "{}: {workflow:?}",
                exit.id
            );
        }
    });
    eprintln!(
        "{workflows} workflows, {places} places, {impossible} impossible, {:?}",
        began.elapsed()
    );
    assert!(workflows > 1_000, "{workflows}");
}

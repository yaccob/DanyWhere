//! A large workflow somebody built by hand, and every older one beside its
//! complete form as the rules carry them out: whichever keys are down as a
//! recording ends, and in whichever order they are let go of.

use std::collections::{BTreeMap, HashSet, VecDeque};

use super::*;
use crate::workflow::evaluator::{Evaluator, Happening, Place};

/// A workflow somebody built on the factory's: three layers, each with a
/// name, keys that start, hold and end in it, and one with an instruction.
pub(super) fn built() -> Workflow {
    let mut workflow = example();
    let factory = factory(Macos);
    let start = |action| vec![Step::of(action)];
    let end = |more: &[Action]| -> Vec<Step> {
        let first = [Action::StopRecording, Action::Recognize];
        let last = [Action::History, Action::Insert];
        let all = first.iter().chain(more).chain(&last);
        all.cloned().map(Step::of).collect()
    };
    let mut free = workflow.free_circles();
    let mut next = || free.next().unwrap();
    let mut add = Vec::new();
    // The factory's own keys work in each layer, too, and lead back to it.
    for (layer, key) in [
        ("Mail", "ctrl+f6"),
        ("Code", "ctrl+f7"),
        ("Chat", "ctrl+f8"),
    ] {
        let numbers: BTreeMap<u32, u32> = factory
            .circle_numbers()
            .into_iter()
            .map(|circle| (circle, next()))
            .collect();
        let home = numbers[&REST];
        add.push((REST, On::Press, key.to_string(), home, Vec::new()));
        add.push((home, On::Press, key.to_string(), REST, Vec::new()));
        for exit in factory.exits.iter().filter(|exit| exit.on != On::Command) {
            let keys = exit.keys.clone().unwrap();
            let to = match layer {
                // Its ends lead all the way back.
                "Chat" if exit.to == REST => REST,
                _ => numbers[&exit.to],
            };
            add.push((
                numbers[&exit.from],
                exit.on.clone(),
                keys,
                to,
                exit.steps.clone(),
            ));
        }
        let (records, speaks) = (next(), next());
        for (from, on, keys, to, steps) in [
            (home, On::Press, "d", records, start(Action::StartRecording)),
            (records, On::Press, "d", REST, end(&[])),
            (records, On::Press, "e", home, end(&[Action::PostProcess])),
            (
                records,
                On::Press,
                "i",
                speaks,
                start(Action::StartInstruction),
            ),
            (
                speaks,
                On::Press,
                "i",
                REST,
                end(&[Action::PostProcessWithInstruction]),
            ),
        ] {
            add.push((from, on, keys.to_string(), to, steps));
        }
        workflow.circle_names.insert(home, layer.to_string());
    }
    for (at, (from, on, keys, to, steps)) in add.into_iter().enumerate() {
        let id = format!("b{at}");
        let keys = Some(keys.as_str());
        let exit = crate::workflow::tests::exit(&id, from, on, keys, to, steps);
        workflow.exits.push(exit);
    }
    workflow
}

/// How often two workflows part, and by which events first.
#[derive(Default, Debug)]
struct Parted {
    steps: Vec<Vec<String>>,
    state: Vec<Vec<String>>,
    keys: Vec<Vec<String>>,
}

/// Follows every row of events through `old` and its complete form as the
/// rules have them, at most `most` places of the two, the shortest rows
/// first: what is done, the state after it and the keys that can do something
/// there, each for itself.
fn beside(old: &Workflow, most: usize, parted: &mut Parted) -> usize {
    let new = complete(old);
    let waits = made(&new);
    let (was, is) = (Evaluator::of(old), Evaluator::of(&new));
    let mut pressed: Vec<&str> = Vec::new();
    for exit in &old.exits {
        let keys = exit.keys.as_deref().filter(|keys| *keys != OTHER_KEY);
        if let Some(keys) = keys.filter(|keys| exit.on == On::Press && !pressed.contains(keys)) {
            pressed.push(keys);
        }
    }
    // The hold times count from one moment on: only whether they passed.
    let still = |place: &Place| {
        let mut place = place.clone();
        for down in &mut place.down {
            down.since_ms = 0;
        }
        place
    };
    // The keys something waits for: where a release is all that leads on,
    // those of the state it leads to.
    // Not a key a finger is on, `down`: nobody can press it.
    let heard = |evaluator: &Evaluator, place: &Place, waits: &[u32], down: &Place| {
        let is_down = |keys: &String| {
            let mut down = down.down.iter();
            down.any(|down| main_key(&down.reported) == main_key(keys))
        };
        let mut at = place.clone();
        if waits.contains(&at.state) {
            at.state = REST;
        }
        let exits = evaluator.possible(&at).into_iter();
        exits
            .filter(|exit| exit.on == On::Press)
            .filter_map(|exit| exit.keys.map(str::to_string))
            .filter(|keys| !is_down(keys))
            .collect::<BTreeSet<String>>()
    };
    let begin = (Place::rest(), Place::rest());
    let mut known = HashSet::from([begin.clone()]);
    let mut open = VecDeque::from([(begin, Vec::<String>::new())]);
    let mut places = 0;
    while let Some(((was_at, is_at), row)) = open.pop_front() {
        places += 1;
        if places > most {
            break;
        }
        let mut events: Vec<(Happening, u64)> = pressed
            .iter()
            .filter(|keys| {
                let mut down = was_at.down.iter();
                down.len() < 3 && !down.any(|down| main_key(&down.reported) == main_key(keys))
            })
            .map(|keys| (Happening::Press(keys.to_string()), 1))
            .collect();
        for down in &was_at.down {
            events.push((Happening::Release(down.reported.clone()), 1));
        }
        if let Some(next) = was.next_hold(&was_at) {
            events.push((Happening::TimePassed, next.at_ms));
        }
        for (event, now) in events {
            let (a, b) = (was.step(&was_at, &event, now), is.step(&is_at, &event, now));
            let mut row = row.clone();
            row.push(format!("{event:?}"));
            let does = |acts: &[crate::workflow::evaluator::Act]| -> Vec<Step> {
                acts.iter().map(|act| act.step.clone()).collect()
            };
            if does(&a.acts) != does(&b.acts) {
                parted.steps.push(row);
                continue;
            }
            let state = |state: u32| if waits.contains(&state) { REST } else { state };
            if a.place.state != state(b.place.state) {
                parted.state.push(row);
                continue;
            }
            if heard(&was, &a.place, &[], &a.place) != heard(&is, &b.place, &waits, &a.place) {
                parted.keys.push(row);
                continue;
            }
            let next = (still(&a.place), still(&b.place));
            if known.insert(next.clone()) {
                open.push_back((next, row));
            }
        }
    }
    places.min(most)
}

#[test]
fn whichever_keys_are_down_as_a_recording_ends_the_rules_do_the_same_once_complete() {
    let mut all = 0;
    let mut told = Vec::new();
    for (name, old) in older() {
        let mut parted = Parted::default();
        let most = if name == "built by hand" { 4_000 } else { 400 };
        all += beside(&old, most, &mut parted);
        for (what, rows) in [
            ("steps", &parted.steps),
            ("state", &parted.state),
            ("keys", &parted.keys),
        ] {
            if let Some(first) = rows.first() {
                told.push(format!("{name}: {} {what}, first {first:?}", rows.len()));
            }
        }
    }
    println!("{all} places");
    for line in told.iter().take(30) {
        println!("{line}");
    }
    assert!(told.is_empty(), "{}", told.len());
}

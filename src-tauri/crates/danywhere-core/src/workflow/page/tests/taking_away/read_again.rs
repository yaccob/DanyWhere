//! Boxes taken away once more, read by somebody who didn't write it: every
//! single one, all pairs and whole orders, of the factory's workflow on every
//! system, the user's keys, a branch behind ⌥Space and the workflows of
//! `rules_cases.json`. After each the settings are read from their own file
//! again, the picture is held against the stored exits, and the workflow
//! before and after are played side by side, event by event, as the evaluator
//! says it: what touches no removed box does the same in both, and what went
//! along could be reached by no row of events any more.

use std::collections::{HashMap, HashSet, VecDeque};

use super::*;
use crate::workflow::complete::testing::switched_on;
use crate::workflow::evaluator::{Evaluator, Happening, Place};
use crate::workflow::happening::happening;
use crate::workflow::keys::same_key;
use crate::workflow::model::{Exit, OTHER_KEY, REST};

/// The name of the workflow of the user's keys, too large for every run.
const USERS: &str = "the user's keys";

impl Page {
    /// The workflow as it is used once read.
    pub(super) fn workflow(&self) -> Workflow {
        let values = values_of(&self.settings, &self.scope).unwrap();
        let stored = Workflow::from_json(values.workflow.as_ref().unwrap()).unwrap();
        crate::workflow::complete::whole(&stored)
    }

    /// Whether something is wrong with a box itself.
    fn has_a_fault(&self) -> bool {
        let view = view(&self.settings, &self.scope, self.platform, false).unwrap();
        let mut lacks = view.not_running.iter().flat_map(|one| &one.lacks);
        lacks.any(|lacks| matches!(lacks, Lacks::Fault { .. }))
    }

    pub(in crate::workflow::page::tests) fn copy(&self) -> Page {
        Page {
            settings: self.settings.clone(),
            scope: self.scope.clone(),
            platform: self.platform,
        }
    }

    /// Puts `exits` there as the whole workflow, as an undo does.
    fn put(&mut self, exits: &Value) -> Result<(), String> {
        let mut workflow = self.workflow().to_json();
        workflow.as_object_mut().unwrap().remove("stands_for");
        // Ids no exit of the lists has, or it stood for their entry; and only
        // the events the page offers.
        let mut exits = exits.as_array().unwrap().clone();
        exits.retain(|exit| exit["on"] != "cancel" && exit["on"] != "away");
        for exit in &mut exits {
            exit["id"] = json!(format!("r{}", exit["id"].as_str().unwrap()));
        }
        workflow["exits"] = json!(exits);
        let edit = serde_json::from_value(json!({ "op": "replace", "workflow": workflow }));
        let id = layer_id(&self.scope).to_string();
        stored::edit_layer(&mut self.settings, &id, &edit.unwrap(), self.platform)
            .map_err(|refused| refused.code)?;
        stored::settle(&mut self.settings, self.platform, None);
        Ok(())
    }
}

/// The settings to take boxes from, by name.
fn workflows(platform: KeyPlatform, library: KeyboardImplementation) -> Vec<(String, Page)> {
    let page = || Page::new(platform, library);
    let mut found = vec![("factory".to_string(), page())];
    let mut branch = page();
    let exits = branch.reads().exits;
    let end = exits
        .iter()
        .find(|exit| {
            exit.phase == "text"
                && exit.on == "press"
                && rests(&exits, exit.to)
                && exit.end.is_some()
        })
        .unwrap()
        .clone();
    let adds = |from: Value, on: &str, keys: &str, to: Value, steps: Value, like: Value| {
        json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
                "steps": steps, "like": like })
    };
    let new = |nr: u32| json!({ "new": nr });
    let rest = json!({ "circle": 0 });
    let none = || json!([]);
    let any = || json!(null);
    // The user's words of 2026-12-27: behind ⌥Space down and up, Space
    // records, and Space or any other key ends it.
    branch.made(json!({ "op": "several", "edits": [
        adds(rest.clone(), "press", "option+f9", new(3), none(), any()),
        adds(new(3), "release", "option+f9", new(7), none(), any()),
        adds(new(7), "press", "option+f9", rest.clone(), none(), any()),
        adds(new(7), "press", "f8", new(8), json!([{ "do": "start_recording" }]), any()),
        adds(new(8), "release", "f8", new(9), none(), any()),
        adds(new(9), "press", "f8", rest.clone(), end.steps.clone(), json!(end.id)),
        adds(new(9), "press", OTHER_KEY, rest.clone(), end.steps.clone(), json!(end.id)),
        adds(new(7), "press", "f7", new(10), none(), any()),
        adds(new(10), "time", "f7", new(11), none(), any()),
        adds(new(10), "release", "f7", new(7), none(), any()),
        adds(new(11), "release", "f7", rest.clone(), none(), any()),
        adds(new(11), "press", "f8", new(8), json!([{ "do": "start_recording" }]), any()),
    ] }));
    found.push(("branch".to_string(), branch));
    let cases = include_str!("../../../tests/rules_cases.json");
    let cases: Value = serde_json::from_str(cases).unwrap();
    for case in cases["cases"].as_array().unwrap() {
        if let Some(exits) = case.get("exits") {
            let mut page = page();
            // Some have boxes that never run here: ends in the lists' form
            // without their entry, or an instruction where nothing
            // post-processes.
            if page.put(exits).is_ok() && !page.has_a_fault() {
                found.push((case["workflow"].as_str().unwrap().to_string(), page));
            }
        }
    }
    let mut users = page();
    users.settings.default_values = Some(crate::workflow::tests::users_keys::users_keys());
    crate::profile_layers::propagate(&mut users.settings);
    stored::settle(&mut users.settings, platform, None);
    if users.reads().runs {
        found.push((USERS.to_string(), users));
    }
    found
}

/// What can happen with the keys `fingers` down, by the combinations `named`:
/// every one of them down whose key isn't yet, alone and with the modifiers
/// still down, a key nobody names, every key down up, the next hold time, the
/// commands and a cancel.
fn events(
    named: &[String],
    commands: &[String],
    fingers: &[String],
    holds: bool,
) -> Vec<Happening> {
    let mut events: Vec<Happening> = Vec::new();
    let is_down = |keys: &str| fingers.iter().any(|down| same_key(down, keys));
    for keys in named.iter().filter(|keys| !is_down(keys)) {
        events.push(Happening::Press(keys.clone()));
        for down in fingers {
            if let Some((modifiers, _)) = down.rsplit_once('+') {
                if !keys.contains('+') {
                    events.push(Happening::Press(format!("{modifiers}+{keys}")));
                }
            }
        }
    }
    if !is_down("f19") {
        events.push(Happening::Press("f19".to_string()));
    }
    events.extend(fingers.iter().cloned().map(Happening::Release));
    if holds {
        events.push(Happening::TimePassed);
    }
    events.extend(commands.iter().cloned().map(Happening::Command));
    events.push(Happening::Cancel);
    events
}

/// The keys down in `place`, as they were reported.
fn down_in(place: &Place) -> Vec<String> {
    let down = place.down.iter();
    down.map(|down| down.reported.clone()).collect()
}

/// The combinations and the commands the exits of `workflow` name.
fn names(workflow: &Workflow) -> (Vec<String>, Vec<String>) {
    let of = |command: bool| {
        let exits = workflow.exits.iter();
        let named = exits.filter(|exit| (exit.on == On::Command) == command);
        let keys = named.filter_map(|exit| exit.keys.clone());
        let keys: BTreeSet<String> = keys.filter(|keys| keys != OTHER_KEY).collect();
        keys.into_iter().collect::<Vec<String>>()
    };
    (of(false), of(true))
}

/// `place` without the moments, which only count against each other.
fn seen(mut place: Place) -> Place {
    let mut since: Vec<u64> = place.down.iter().map(|down| down.since_ms).collect();
    since.sort_unstable();
    for down in &mut place.down {
        down.since_ms = since.iter().position(|at| *at == down.since_ms).unwrap() as u64;
    }
    place
}

/// The exits some row of events takes, each with the first such row, in as
/// many places as `most`.
fn reached(workflow: &Workflow, most: usize) -> HashMap<String, Vec<String>> {
    let evaluator = Evaluator::of(workflow);
    let (named, commands) = names(workflow);
    let mut known: HashSet<Place> = HashSet::from([Place::rest()]);
    let mut open = VecDeque::from([(Place::rest(), 1_000u64, Vec::<String>::new())]);
    let mut found = HashMap::new();
    while let Some((place, now, row)) = open.pop_front() {
        let hold = evaluator.next_hold(&place).map(|hold| hold.at_ms);
        for event in events(&named, &commands, &down_in(&place), hold.is_some()) {
            let at = match event {
                Happening::TimePassed => hold.unwrap_or(now).max(now),
                _ => now + 1,
            };
            let did = evaluator.step(&place, &event, at);
            let mut row = row.clone();
            row.push(format!("{event:?}"));
            for exit in &did.taken {
                found.entry(exit.clone()).or_insert_with(|| row.clone());
            }
            if did.place.down.len() < 4
                && known.len() < most
                && known.insert(seen(did.place.clone()))
            {
                open.push_back((did.place, at, row));
            }
        }
    }
    found
}

/// The first row of events that takes each of `exits`, if any does.
pub(super) fn rows_to(page: &Page, exits: &[String]) -> Vec<Option<Vec<String>>> {
    if exits.is_empty() {
        return Vec::new();
    }
    let mut found = reached(&page.workflow(), 60_000);
    exits.iter().map(|exit| found.remove(exit)).collect()
}

/// Every kind of finding once, with how many there are of it.
fn none(found: &[String]) {
    if found.is_empty() {
        return;
    }
    let mut kinds: HashMap<String, Vec<&String>> = HashMap::new();
    for one in found {
        let text = one.split("]: ").nth(1).unwrap_or(one);
        let kind: String = text
            .chars()
            .filter(|c| c.is_alphabetic() || *c == ' ')
            .collect();
        let kind = kind
            .split_whitespace()
            .take(3)
            .collect::<Vec<_>>()
            .join(" ");
        kinds.entry(kind).or_default().push(one);
    }
    let mut lines = Vec::new();
    for (kind, found) in kinds {
        lines.push(format!("{} × {kind}:", found.len()));
        let mut shortest = found.clone();
        shortest.sort_by_key(|one| one.len());
        lines.extend(shortest.iter().take(6).map(|one| format!("    {one}")));
    }
    panic!("{} findings\n{}", found.len(), lines.join("\n"));
}

/// Plays `check` with every workflow of [`workflows`] on every machine, or,
/// without `at_length`, with each on one of them by turns. The long ones are
/// played in parts by `DANYWHERE_PLAY=<part of a name>`, such as
/// `factory on Linux` or `secret on Macos HandyKeys`.
fn on_every_machine(at_length: bool, check: impl Fn(String, Page) -> Vec<String> + Sync) {
    on_every_machine_as(false, at_length, check);
}

fn on_every_machine_as(
    complete: bool,
    at_length: bool,
    check: impl Fn(String, Page) -> Vec<String> + Sync,
) {
    let only = std::env::var("DANYWHERE_PLAY").unwrap_or_default();
    let found: Vec<String> = std::thread::scope(|scope| {
        let machines = SYSTEMS
            .into_iter()
            .flat_map(|system| LIBRARIES.map(|library| (system, library)));
        let running: Vec<_> = machines
            .enumerate()
            .map(|(turn, (platform, library))| {
                let (check, only) = (&check, &only);
                let play = move || {
                    let mut found = Vec::new();
                    for (at, (name, page)) in workflows(platform, library).into_iter().enumerate() {
                        let what = format!("{name} on {platform:?} {library:?}");
                        if at_length && what.contains(only)
                            || !at_length && at % 6 == turn && name != USERS
                        {
                            let more = check(what.clone(), page);
                            eprintln!("{what}: played, {} findings", more.len());
                            found.extend(more);
                        }
                    }
                    found
                };
                scope.spawn(move || match complete {
                    true => switched_on(play),
                    false => play(),
                })
            })
            .collect();
        let each = running.into_iter().map(|one| one.join().unwrap());
        each.flatten().collect()
    });
    none(&found);
}

/// Any other key that is one the workflow names elsewhere is that key when it
/// is let go of: where "any other key" leads into a circle that waits for the
/// release of F7, F7 is the way out of it, though no exit names its press.
#[test]
fn any_other_key_let_go_of_is_the_key_it_is() {
    let mut page = Page::new(KeyPlatform::Linux, KeyboardImplementation::HandyKeys);
    let exit = |id: &str, from: u32, on: &str, keys: &str, to: u32| json!({ "id": id, "from": from, "on": on, "keys": keys, "to": to, "steps": [] });
    page.put(&json!([
        exit("1", 0, "press", "f9", 1),
        exit("3", 1, "release", "f9", 2),
        exit("4", 2, "press", "other", 3),
        exit("5", 3, "release", "f7", 0),
        exit("6", 3, "press", "f8", 4),
        exit("7", 4, "release", "f8", 0),
    ]))
    .unwrap();
    let workflow = page.workflow();
    let can = happening(&workflow).unwrap();
    let release = |exit: &&Exit| exit.keys.as_deref() == Some("f7") && exit.on == On::Release;
    let id = &workflow.exits.iter().find(release).unwrap().id;
    assert!(reached(&workflow, 20_000).contains_key(id));
    assert!(can.contains(id));
    assert!(page.reads().runs);
}

/// The exits that can happen are those some row of events takes, a cancel
/// among them, and no other: what a change takes along goes by that.
#[test]
fn what_can_happen_is_what_some_row_of_events_does() {
    on_every_machine(false, |what, page| {
        let workflow = page.workflow();
        let can = happening(&workflow).expect("few places");
        let does = reached(&workflow, 20_000);
        let mut found = Vec::new();
        for exit in workflow.exits {
            if can.contains(&exit.id) != does.contains_key(&exit.id) {
                let row = does.get(&exit.id);
                found.push(format!(
                    "{what}, [{}]: happens by {row:?}, {exit:?}",
                    exit.id
                ));
            }
        }
        found
    });
}

/// With the release of its key gone an end outside leads to rest at once, the
/// key still down (`first_difference`). The factory's case, key by key: let go
/// of and pressed anew the key begins a dictation, and so does another key
/// while it is down, as they do in the workflow with the release.
#[test]
fn a_key_still_down_at_rest_keeps_no_dictation_from_beginning() {
    switched_on(|| {
        for platform in SYSTEMS {
            let mut page = Page::new(platform, KeyboardImplementation::HandyKeys);
            // A start on a key of its own, beside those that share one.
            let free = page.workflow();
            let toggles = |exit: &&Exit| exit.from == REST && exit.on == On::Command;
            let free = free.exits.iter().find(toggles).unwrap().to;
            page.made(
                json!({ "op": "add_exit", "from": { "circle": 0 }, "on": "press",
                "keys": "ctrl+f9", "to": { "circle": free },
                "steps": [{ "do": "start_recording" }], "like": null }),
            );
            let before = page.workflow();
            // As it is where nothing is completed.
            let today = crate::workflow::complete::changing::older(&before);
            let begins =
                |exit: &&Exit| exit.from == REST && exit.on == On::Press && starts(exit, &before);
            let starts: Vec<Exit> = before.exits.iter().filter(begins).cloned().collect();
            let mut played = 0;
            for start in &starts {
                let release = before.exits.iter().find(|exit| {
                    exit.from == start.to && exit.on == On::Release && exit.keys == start.keys
                });
                let Some(release) = release else { continue };
                let mut without = page.copy();
                without.remove(&release.id).unwrap();
                let key = start.keys.clone().unwrap();
                for next in &starts {
                    let other = next.keys.clone().unwrap();
                    // One key can't go down a second time.
                    if other != key && same_key(&other, &key) {
                        continue;
                    }
                    let row = match other == key {
                        true => vec![Happening::Release(key.clone()), Happening::Press(other)],
                        false => vec![Happening::Press(other)],
                    };
                    let row: Vec<Happening> = [
                        Happening::Press(key.clone()),
                        Happening::Command("toggle".to_string()),
                    ]
                    .into_iter()
                    .chain(row)
                    .collect();
                    let acts = [&before, &without.workflow(), &today].map(|workflow| {
                        let evaluator = Evaluator::of(workflow);
                        let mut place = Place::rest();
                        let mut acts = Vec::new();
                        for (at, event) in row.iter().enumerate() {
                            let answer = evaluator.step(&place, event, 1_000 + at as u64);
                            let steps = answer.acts.into_iter().map(|act| act.step);
                            acts.push(steps.collect::<Vec<_>>());
                            place = answer.place;
                        }
                        acts
                    });
                    assert_eq!(acts[0], acts[1], "{platform:?} {row:?}");
                    assert_eq!(acts[0], acts[2], "{platform:?} {row:?}");
                    assert!(!acts[0].last().unwrap().is_empty(), "{platform:?} {row:?}");
                    played += 1;
                }
            }
            assert!(played > 1, "{platform:?}: {played}");
        }
    });
}

/// Whether `exit` begins a recording in `workflow`.
fn starts(exit: &Exit, workflow: &Workflow) -> bool {
    let idle = crate::workflow::without_recording(workflow);
    idle.contains(&exit.from) && !idle.contains(&exit.to)
}

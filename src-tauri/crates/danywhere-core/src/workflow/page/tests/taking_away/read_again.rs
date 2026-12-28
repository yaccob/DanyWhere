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
use crate::workflow::evaluator::{Evaluator, Happening, Place};
use crate::workflow::happening::happening;
use crate::workflow::model::{Exit, OTHER_KEY};

/// Every row of so many events is played, fewer in a large workflow, where
/// each event is one of more than thirty.
fn events_in(workflow: &Workflow) -> usize {
    match workflow.exits.len() {
        0..=100 => 4,
        _ => 3,
    }
}

/// The name of the workflow of the user's keys, too large for every run.
const USERS: &str = "the user's keys";

impl Page {
    fn workflow(&self) -> Workflow {
        let values = values_of(&self.settings, &self.scope).unwrap();
        Workflow::from_json(values.workflow.as_ref().unwrap()).unwrap()
    }

    fn copy(&self) -> Page {
        Page {
            settings: self.settings.clone(),
            scope: self.scope.clone(),
            platform: self.platform,
        }
    }

    /// The settings as the file holds them, every byte of them; the shortcuts
    /// of the whole app, which it holds in no fixed order, by their names.
    fn bytes(&self) -> String {
        serde_json::to_value(&self.settings).unwrap().to_string()
    }

    /// The settings once their file was read again.
    fn read_again(&self) -> Value {
        let facts = SystemFacts {
            platform: Some(self.platform),
            ..SystemFacts::default()
        };
        let file = serde_json::from_str(&self.bytes()).unwrap();
        let mut settings = crate::settings::loaded_for(&facts, file);
        stored::settle(&mut settings, self.platform, None);
        serde_json::to_value(&settings).unwrap()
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

/// `exits` of one change, by [`Edit::Several`] where they are more.
fn removal(exits: &[&str]) -> Value {
    let each = exits.iter();
    let edits: Vec<Value> = each
        .map(|exit| json!({ "op": "remove_exit", "exit": exit }))
        .collect();
    match edits.as_slice() {
        [one] => one.clone(),
        _ => json!({ "op": "several", "edits": edits }),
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
            exit.phase == "text" && exit.on == "press" && exit.to == 0 && exit.end.is_some()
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
            // Some do what no page can make: ends in the lists' form without
            // their entry, or an instruction where nothing post-processes.
            if page.put(exits).is_ok() {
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

/// What can happen at `place`, with the combinations `named`: every one of
/// them down, alone and with the modifiers still down, a key nobody names,
/// every key down up, the next hold time, the commands and a cancel.
fn events(named: &[String], commands: &[String], place: &Place, holds: bool) -> Vec<Happening> {
    let mut events: Vec<Happening> = Vec::new();
    for keys in named {
        events.push(Happening::Press(keys.clone()));
        for down in &place.down {
            if let Some((modifiers, _)) = down.reported.rsplit_once('+') {
                if !keys.contains('+') {
                    events.push(Happening::Press(format!("{modifiers}+{keys}")));
                }
            }
        }
    }
    events.push(Happening::Press("f19".to_string()));
    let down = place.down.iter();
    events.extend(down.map(|down| Happening::Release(down.reported.clone())));
    if holds {
        events.push(Happening::TimePassed);
    }
    events.extend(commands.iter().cloned().map(Happening::Command));
    events.push(Happening::Cancel);
    events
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

/// What `event` takes and does, for a comparison: all but the next hold time.
fn told(answer: &crate::workflow::evaluator::Answer) -> impl PartialEq + std::fmt::Debug {
    (
        answer.place.clone(),
        answer.taken.clone(),
        answer.acts.clone(),
        answer.to_app,
        answer.let_go.clone(),
        answer.drops_the_work,
    )
}

/// Plays every row of `length` events through `before` and `after` until it
/// takes one of `removed`; the first row that does something else in each.
/// Rows that come to one place go on as one.
fn first_difference(
    before: &Workflow,
    after: &Workflow,
    removed: &HashSet<String>,
    length: usize,
) -> Option<String> {
    let (one, other) = (Evaluator::of(before), Evaluator::of(after));
    let (named, commands) = names(before);
    let mut known: HashSet<Place> = HashSet::from([Place::rest()]);
    let mut open = VecDeque::from([(Place::rest(), 1_000u64, Vec::<String>::new())]);
    while let Some((place, now, row)) = open.pop_front() {
        let hold = one.next_hold(&place).map(|hold| hold.at_ms);
        for event in events(&named, &commands, &place, hold.is_some()) {
            let at = match event {
                Happening::TimePassed => hold.unwrap_or(now).max(now),
                _ => now + 1,
            };
            let did = one.step(&place, &event, at);
            if did.taken.iter().any(|exit| removed.contains(exit)) {
                continue;
            }
            let does = other.step(&place, &event, at);
            // A circle whose only exits left are releases lets go of its keys
            // for a press it has no exit for (`waits_for_releases_only`).
            let its_own = |exit: &Exit| removed.contains(&exit.id) && exit.from == place.state;
            if does.let_go != did.let_go && before.exits.iter().any(its_own) {
                continue;
            }
            // Where a cancel leads goes by the releases of the circle the
            // recording began in, and one of those is gone.
            let mut there = does.place.clone();
            there.origin = did.place.origin.clone();
            let mut began = before.exits.iter();
            let release = |exit: &Exit| exit.on == On::Release && removed.contains(&exit.id);
            if there == did.place && there != does.place && began.any(release) {
                continue;
            }
            let mut row = row.clone();
            row.push(format!("{event:?}"));
            if told(&did) != told(&does) {
                return Some(format!(
                    "{row:?}: {:?} instead of {:?}",
                    told(&does),
                    told(&did)
                ));
            }
            if row.len() < length && known.insert(seen(did.place.clone())) {
                open.push_back((did.place, at, row));
            }
        }
    }
    None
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
        for event in events(&named, &commands, &place, hold.is_some()) {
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

/// Those of `went`, the exits of `before` that went along and aren't in
/// `after`, that happened before and would happen still.
fn went_too_far(before: &Workflow, after: &Workflow, went: &[&Exit]) -> Vec<String> {
    if went.is_empty() {
        return Vec::new();
    }
    let mut whole = after.clone();
    whole.exits.extend(went.iter().map(|exit| (*exit).clone()));
    let most = 600 * (1 + before.exits.len() / 50);
    let (can, could) = (reached(&whole, most), reached(before, most));
    let still = |exit: &&&Exit| could.contains_key(&exit.id) && can.contains_key(&exit.id);
    let too_far = went.iter().filter(still);
    too_far
        .map(|exit| {
            format!(
                "{} went along, though it happens at {:?}",
                exit.id, can[&exit.id]
            )
        })
        .collect()
}

/// Takes `exits` away from a copy of `page` in one change, and looks at all
/// that has to hold; what doesn't goes to `found`. The page after it.
fn looked_at(page: &Page, exits: &[&str], what: &str, found: &mut Vec<String>) -> Option<Page> {
    let mut next = page.copy();
    let before = page.workflow();
    let what = format!("{what}, without {exits:?}");
    let mut say = |text: String| found.push(format!("{what}: {text}"));
    let done = match next.make(&removal(exits)) {
        Ok(done) => done,
        Err(code) => {
            say(format!("refused with {code}"));
            return None;
        }
    };
    let after = next.workflow();
    let removed: HashSet<String> = exits.iter().map(|exit| exit.to_string()).collect();
    if !next.reads().runs {
        say("doesn't run".to_string());
    }
    if next.read_again() != serde_json::to_value(&next.settings).unwrap() {
        say("read again, it is another".to_string());
    }
    let left = |id: &String| after.exits.iter().any(|exit| exit.id == *id);
    let went: Vec<&Exit> = before
        .exits
        .iter()
        .filter(|exit| !removed.contains(&exit.id) && !left(&exit.id))
        .collect();
    let ids: BTreeSet<String> = went.iter().map(|exit| exit.id.clone()).collect();
    let says: BTreeSet<String> = match &done.told {
        Told::RemovedWith { exits, .. } => exits.iter().cloned().collect(),
        _ => BTreeSet::new(),
    };
    if says != ids {
        say(format!("told {says:?}, went {ids:?}"));
    }
    let circles = match &done.told {
        Told::RemovedWith { circles, .. } => circles.clone(),
        _ => Vec::new(),
    };
    let mut lost = before.circle_numbers();
    lost.sort_unstable();
    lost.retain(|circle| !after.circle_numbers().contains(circle));
    if circles != lost {
        say(format!("told the circles {circles:?}, went {lost:?}"));
    }
    for exit in &after.exits {
        if !before.exits.contains(exit) {
            say(format!("changed {exit:?}"));
        }
    }
    // The picture and the file.
    let (drawn, had) = (next.drawn(), page.drawn());
    let unseen: Vec<String> = next.hidden_in(&drawn).intersection(&had).cloned().collect();
    if !unseen.is_empty() {
        say(format!("stored and shown no more: {unseen:?}"));
    }
    let new: Vec<&String> = drawn.difference(&had).collect();
    if !new.is_empty() {
        say(format!("shown and never before: {new:?}"));
    }
    if let Some(unknown) = drawn.iter().find(|id| !left(id)) {
        say(format!("shown and not stored: {unknown}"));
    }
    // What goes along could never happen any more.
    went_too_far(&before, &after, &went)
        .into_iter()
        .for_each(&mut say);
    if let Some(row) = first_difference(&before, &after, &removed, events_in(&before)) {
        say(format!("plays otherwise: {row}"));
    }
    // And back, every byte.
    let mut back = next.copy();
    match back.make(&done.undo.unwrap()) {
        Err(code) => say(format!("undo refused with {code}")),
        Ok(_) if back.holds() != page.holds() => say("undone, not as it was".to_string()),
        Ok(_) if back.bytes() != page.bytes() => say("undone, other bytes".to_string()),
        Ok(_) => {}
    }
    Some(next)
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
    let only = std::env::var("DANYWHERE_PLAY").unwrap_or_default();
    let found: Vec<String> = std::thread::scope(|scope| {
        let machines = SYSTEMS
            .into_iter()
            .flat_map(|system| LIBRARIES.map(|library| (system, library)));
        let running: Vec<_> = machines
            .enumerate()
            .map(|(turn, (platform, library))| {
                let (check, only) = (&check, &only);
                scope.spawn(move || {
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

/// Takes every box away by itself.
fn each_box(at_length: bool) {
    on_every_machine(at_length, |what, page| {
        let mut found = Vec::new();
        for exit in page.workflow().exits {
            looked_at(&page, &[&exit.id], &what, &mut found);
        }
        found
    });
}

#[test]
fn a_key_still_down_is_let_go_of_further_on() {
    each(|mut page| {
        let adds = |from: u32, on: &str, keys: &str, to: Value, steps: Value| {
            let from = if from == 0 {
                json!({ "circle": 0 })
            } else {
                json!({ "new": from })
            };
            json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
                    "steps": steps, "like": null })
        };
        let new = |nr: u32| json!({ "new": nr });
        let rest = || json!({ "circle": 0 });
        let none = || json!([]);
        page.made(json!({ "op": "several", "edits": [
            adds(0, "press", "f9", new(1), none()),
            adds(1, "release", "f9", rest(), none()),
            adds(1, "press", "f8", new(2), none()),
            adds(2, "release", "f8", new(3), none()),
            adds(2, "release", "f9", new(6), none()),
            adds(6, "release", "f8", new(4), none()),
            adds(3, "release", "f9", new(4), none()),
            adds(4, "press", "f7", new(5), none()),
            adds(5, "release", "f7", rest(), none()),
        ] }));
        let down = page.press(0, "f9").to;
        let exits = page.reads().exits;
        let first = exits
            .iter()
            .find(|exit| exit.from == down && exit.on == "release");
        let drawn = page.drawn();
        let before = page.bytes();
        let done = page.remove(&first.unwrap().id).unwrap();
        assert_eq!(done.told, Told::Changed);
        assert_eq!(page.reads().exits.len(), exits.len() - 1);
        assert_eq!(page.drawn().len(), drawn.len() - 1);
        page.made(done.undo.unwrap());
        assert_eq!(page.bytes(), before);
    });
}

/// A state without a way out goes with the last box that leads to it, and the
/// change says so: the person drew it, and may have named it.
#[test]
fn a_state_without_a_way_out_is_told_when_it_goes() {
    each(|mut page| {
        page.add_state(0, "ctrl+f6", "ctrl+f7");
        let into = page.press(0, "ctrl+f6");
        page.made(
            json!({ "op": "set_circle_name", "circle": { "circle": into.to },
                          "name": "Dictate" }),
        );
        let back = page.press(into.to, "ctrl+f7").id;
        assert_eq!(page.remove(&back).unwrap().told, Told::Changed);
        let before = page.bytes();
        let done = page.remove(&into.id).unwrap();
        let told = Told::RemovedWith {
            circles: vec![into.to],
            exits: vec![],
        };
        assert_eq!(done.told, told);
        assert!(page.reads().circle_names.is_empty());
        assert_eq!(page.made(done.undo.unwrap()).told, Told::Changed);
        assert_eq!(page.bytes(), before);
    });
}

/// A change of a box, at random: its key and event, or where it leads.
fn changed_at_random(page: &Page, numbers: &mut Numbers) -> Value {
    const KEYS: [&str; 5] = ["ctrl+f6", "option+f9", "f8", "ctrl+space", "f13"];
    let now = page.reads();
    let exit = &now.exits[numbers.below(now.exits.len())];
    let on = ["press", "release", "time"][numbers.below(3)];
    let key = KEYS[numbers.below(KEYS.len())];
    match numbers.below(3) {
        0 => json!({ "op": "set_target", "exit": exit.id,
                     "to": { "circle": now.circles[numbers.below(now.circles.len())] } }),
        1 => json!({ "op": "set_event", "exit": exit.id, "keys": exit.keys,
                     "on": on }),
        _ => json!({ "op": "set_event", "exit": exit.id, "on": exit.on,
                     "keys": key }),
    }
}

/// Boxes changed and added at random, `times` in each workflow: what went
/// along happens no more, and undo brings every byte back.
fn changes_take_along(times: usize) {
    on_every_machine(true, |what, mut page| {
        let mut numbers = Numbers(0x0823_2026_1228);
        let mut found = Vec::new();
        for _ in 0..times {
            if page.workflow().exits.is_empty() {
                break;
            }
            if numbers.below(4) == 0 {
                built_up(&mut page, &mut numbers);
            }
            let change = changed_at_random(&page, &mut numbers);
            let mut next = page.copy();
            let Ok(done) = next.make(&change) else {
                continue;
            };
            let (before, after) = (page.workflow(), next.workflow());
            let gone = |exit: &&Exit| !after.exits.iter().any(|one| one.id == exit.id);
            let went: Vec<&Exit> = before.exits.iter().filter(gone).collect();
            let what = format!("{what}, [{change}]: ");
            let more = went_too_far(&before, &after, &went).into_iter();
            found.extend(more.map(|text| format!("{what}{text}, of {:?}", before.exits)));
            let mut back = next.copy();
            match done.undo.map(|undo| back.make(&undo)) {
                Some(Err(code)) => found.push(format!("{what}undo refused with {code}")),
                Some(Ok(_)) if back.bytes() != page.bytes() => {
                    found.push(format!("{what}undone, other bytes"));
                }
                _ => {}
            }
            page = next;
        }
        found
    });
}

#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn what_a_change_takes_along_happens_no_more() {
    changes_take_along(60);
}

#[test]
fn every_single_box_goes_and_the_rest_does_what_it_did() {
    each_box(false);
}

#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn every_single_box_goes_everywhere() {
    each_box(true);
}

#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn every_pair_of_boxes_goes_and_the_rest_does_what_it_did() {
    on_every_machine(true, |what, page| {
        let mut found = Vec::new();
        let exits = page.workflow().exits;
        // Of a large one some of the pairs: the others are alike.
        let apart = (exits.len() / 24).max(1);
        for (at, one) in exits.iter().enumerate() {
            for (other, two) in exits.iter().enumerate().skip(at + 1) {
                if (at + 7 * other) % (apart * apart) == 0 {
                    looked_at(&page, &[&one.id, &two.id], &what, &mut found);
                }
            }
        }
        found
    });
}

#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn whole_orders_down_to_rest_do_what_they_did() {
    on_every_machine(true, |what, page| {
        let mut numbers = Numbers(0x0823_2026_1227);
        let mut found = Vec::new();
        for order in [
            Order::FromBehind,
            Order::FromTheFront,
            Order::Any,
            Order::Any,
        ] {
            let mut now = page.copy();
            loop {
                let exits = now.workflow().exits;
                if exits.is_empty() {
                    break;
                }
                let at = match order {
                    Order::FromBehind => exits.len() - 1,
                    Order::FromTheFront => 0,
                    Order::Any => numbers.below(exits.len()),
                };
                let what = format!("{what}, {order:?}, {} left", exits.len());
                match looked_at(&now, &[&exits[at].id], &what, &mut found) {
                    Some(next) => now = next,
                    None => break,
                }
            }
        }
        found
    });
}

mod boxes_changed;

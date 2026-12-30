//! What the picture shows is in the file: every state drawn is a circle of the
//! workflow and every box one entry of it. A key that goes up where the file has
//! no entry for it is a place, never a box or a state of its own (user,
//! 2026-12-29). Only a circle that is come to with different keys down, each
//! with a box of its own, is drawn once for each, and all but one of those have
//! a number no circle has (`numbers/drawn.rs`): [`Count::again`].

use std::collections::{BTreeMap, BTreeSet};

use super::taking_away::{Page, DEFAULTS, LIBRARIES, SYSTEMS};
use super::*;
use crate::workflow::complete::testing::switched_on;
use crate::workflow::diagram::{diagram, that_happens, WorkflowDiagram};
use crate::workflow::model::Workflow;
use crate::workflow::runnable::Lacks;
use crate::workflow::templates::Template;
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::view::{that_runs, view};

const TEMPLATES: [Option<Template>; 4] = [
    None,
    Some(Template::OneKeyAsSpoken),
    Some(Template::OneKeyTapPostProcesses),
    Some(Template::SeparateKeys),
];

/// How often a picture shows what the file doesn't have.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Count {
    states: usize,
    boxes: usize,
    places: usize,
    /// Boxes without an entry.
    without_entry: usize,
    /// States by a number no circle of the file has.
    number_not_there: usize,
    /// Those beyond the first of each circle.
    again: usize,
    /// Entries that are more than one box of the same state.
    twice_in_a_state: usize,
}

impl Count {
    fn of(picture: &WorkflowDiagram, page: &WorkflowEditing) -> Self {
        let entries = page.exits.iter().map(|exit| exit.id.as_str()).collect();
        Self::in_file(picture, &page.circles, entries)
    }

    /// `picture` against the circles and the entries its file has.
    fn in_file(picture: &WorkflowDiagram, circles: &[u32], entries: BTreeSet<&str>) -> Self {
        let drawn: BTreeSet<u32> = picture.states.iter().map(|state| state.circle).collect();
        let states = picture.states.iter();
        let mut of_state: BTreeMap<(u32, &str), usize> = BTreeMap::new();
        for way in &picture.transitions {
            if let Some(exit) = &way.exit {
                *of_state.entry((way.from, exit)).or_default() += 1;
            }
        }
        let is_entry = |exit: &Option<String>| {
            let exit = exit.as_deref();
            exit.is_some_and(|exit| entries.contains(exit))
        };
        Self {
            states: picture.states.len(),
            boxes: picture.transitions.len(),
            places: picture.missing_ends.len(),
            without_entry: picture
                .transitions
                .iter()
                .filter(|way| !is_entry(&way.exit))
                .count(),
            number_not_there: states
                .filter(|state| !circles.contains(&state.number.unwrap_or(state.circle)))
                .count(),
            again: picture.states.len() - drawn.len(),
            twice_in_a_state: of_state.values().filter(|boxes| **boxes > 1).count(),
        }
    }

    fn and(self, other: Self) -> Self {
        Self {
            states: self.states + other.states,
            boxes: self.boxes + other.boxes,
            places: self.places + other.places,
            without_entry: self.without_entry + other.without_entry,
            number_not_there: self.number_not_there + other.number_not_there,
            again: self.again + other.again,
            twice_in_a_state: self.twice_in_a_state + other.twice_in_a_state,
        }
    }
}

fn counted(page: &Page, platform: KeyPlatform) -> Count {
    let picture = view(&page.settings, &DEFAULTS, platform, false).unwrap();
    Count::of(&picture.diagram, &page.reads())
}

/// A change as somebody makes one on the page, at random; what the page
/// refuses isn't there.
fn changed(page: &mut Page, numbers: &mut Numbers) {
    const KEYS: [&str; 6] = [
        "ctrl+f6",
        "ctrl+f7",
        "f8",
        "option+f9",
        "ctrl+space",
        "ctrl+f10",
    ];
    let now = page.reads();
    let circle = |numbers: &mut Numbers| now.circles[numbers.below(now.circles.len())];
    let from = json!({ "circle": circle(numbers) });
    let to = match numbers.below(2) {
        0 => json!({ "new": 0 }),
        _ => json!({ "circle": circle(numbers) }),
    };
    let on = ["press", "press", "press", "release", "time"][numbers.below(5)];
    let keys = KEYS[numbers.below(KEYS.len())];
    let starts = json!([{ "do": "start_recording" }]);
    let exit = (!now.exits.is_empty()).then(|| now.exits[numbers.below(now.exits.len())].clone());
    let change = match (numbers.below(6), exit) {
        (0, Some(exit)) => json!({ "op": "remove_exit", "exit": exit.id }),
        (1, Some(exit)) => json!({ "op": "set_target", "exit": exit.id, "to": to }),
        (2, _) => json!({ "op": "add_exit", "from": from, "on": "press", "keys": keys, "to": to,
            "steps": starts, "like": null }),
        (3, Some(exit)) => json!({ "op": "add_exit", "from": from, "on": on, "keys": keys,
            "to": to, "steps": exit.steps, "like": exit.id }),
        _ => json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
            "steps": [], "like": null }),
    };
    let _ = page.make(&change);
}

fn each(mut check: impl FnMut(Page, KeyPlatform, String)) {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            for template in TEMPLATES {
                let mut page = Page::new(platform, library);
                if let Some(template) = template {
                    // One keeps a key that needs another here.
                    let settings = &mut page.settings;
                    if apply_template(settings, &DEFAULTS, template, platform).is_err() {
                        continue;
                    }
                    stored::settle(&mut page.settings, platform, None);
                }
                check(
                    page,
                    platform,
                    format!("{platform:?} {library:?} {template:?}"),
                );
            }
        }
    }
}

/// The factory's workflow and the templates' on every system, and what comes of
/// each by changes at random.
#[test]
fn every_box_is_one_entry_and_every_state_a_circle_of_the_file() {
    switched_on(|| {
        let mut all = Count::default();
        let mut numbers = Numbers(0x5eed_2026_1229);
        each(|mut page, platform, at| {
            for change in 0..8 {
                let count = counted(&page, platform);
                let at = format!("{at} after {change}: {count:?}");
                assert_eq!(
                    (count.without_entry, count.twice_in_a_state),
                    (0, 0),
                    "{at}"
                );
                assert!(count.number_not_there <= count.again, "{at}");
                all = all.and(count);
                changed(&mut page, &mut numbers);
            }
        });
        eprintln!("{all:?}");
        assert!(all.places > 0, "{all:?}");
    });
}

/// The boxes the picture leaves out, those it shows more than once though they
/// never happen, and those it doesn't say of that neither a key nor a command
/// takes them; not a press that does nothing.
fn astray(page: &Page, platform: KeyPlatform) -> Vec<String> {
    let shown = view(&page.settings, &DEFAULTS, platform, false).unwrap();
    let never = |id: &str| {
        let mut said = shown.not_running.iter();
        said.any(|one| one.id == id && one.lacks == [Lacks::NeverHappens])
    };
    let (_, made) = that_runs(&page.settings, &DEFAULTS, platform).unwrap();
    let taken = |id: &String, commands: bool| {
        let ways = that_happens(&made.workflow, commands).transitions;
        ways.iter().any(|way| way.exit.as_ref() == Some(id))
    };
    let is_astray = |exit: &EditableExit| {
        let ways = shown.diagram.transitions.iter();
        let times = ways.filter(|way| way.exit.as_ref() == Some(&exit.id));
        match times.count() {
            0 => !(exit.on == "press" && exit.from == exit.to && exit.steps == json!([])),
            _ if taken(&exit.id, false) => false,
            times => times > 1 || never(&exit.id) == taken(&exit.id, true),
        }
    };
    let exits = page.reads().exits.into_iter();
    let exits = exits.filter(|exit| exit.on != "command" && is_astray(exit));
    exits.map(|exit| exit.id).collect()
}

/// Each entry of the file is a box of the picture, also one that can't happen
/// any more: after another key for a press that ends a recording or begins one,
/// that end led into a new state, and the only box into a state deleted (user,
/// 2026-12-29).
#[test]
fn every_entry_is_a_box_whatever_was_changed() {
    let mut changed = 0;
    each(|mut page, platform, at| {
        assert_eq!(astray(&page, platform), Vec::<String>::new(), "{at}");
        let read = page.reads();
        let press = |exit: &&EditableExit| exit.on == "press" && exit.from != exit.to;
        let mut presses = read.exits.iter().filter(press);
        let end = presses
            .clone()
            .find(|exit| exit.phase == "text" && exit.to != 0);
        let start = presses.find(|exit| exit.from == 0).unwrap();
        let only = read.exits.iter().find(|exit| {
            let into = read.exits.iter().filter(|other| other.to == exit.to);
            exit.to != 0 && into.count() == 1
        });
        let key = |exit: &EditableExit| json!({ "op": "change_key", "exits": [exit.id], "keys": "ctrl+f10" });
        let changes = [
            Some(key(start)),
            end.map(key),
            end.map(|end| json!({ "op": "set_target", "exit": end.id, "to": { "new": 0 } })),
            only.map(|only| json!({ "op": "remove_exit", "exit": only.id })),
        ];
        let was = page.settings.clone();
        for change in changes.iter().flatten() {
            page.settings = was.clone();
            // Linux refuses an end on a key that starts nothing any more.
            if page.make(change).is_ok() {
                let left = astray(&page, platform);
                assert_eq!(left, Vec::<String>::new(), "{at}: {change}");
                changed += 1;
            }
        }
    });
    assert!(changed > 60, "{changed}");
}

/// The same count for a person's own settings file, where the environment names
/// one: never one of the repository. It says numbers alone.
#[test]
fn a_file_of_one_s_own_is_counted_too() {
    let Some(path) = std::env::var_os("DANYWHERE_OWN_SETTINGS") else {
        return;
    };
    let file: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let stored = &file["settings"]["default_values"]["workflow"];
    let workflow = Workflow::from_json(stored).expect("a workflow");
    let entries = workflow.exits.iter().map(|exit| exit.id.as_str()).collect();
    let count = Count::in_file(&diagram(&workflow), &workflow.circle_numbers(), entries);
    eprintln!("its own file: {count:?}");
    assert_eq!((count.without_entry, count.twice_in_a_state), (0, 0));
}

fn adds(from: Value, on: &str, keys: &str, to: Value, steps: &[&str]) -> Value {
    let steps: Vec<Value> = steps.iter().map(|step| json!({ "do": step })).collect();
    json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
        "steps": steps, "like": null })
}

fn exit_from(page: &Page, from: u32, on: &str, keys: &str) -> EditableExit {
    let mut exits = page.reads().exits.into_iter();
    let found =
        exits.find(|exit| exit.from == from && exit.on == on && exit.keys.as_deref() == Some(keys));
    found.unwrap_or_else(|| panic!("{on} {keys} in {from}"))
}

/// A key pressed in one state begins a recording and leads, past its release,
/// to another, where the same key ends it. Then its box leads there at once:
/// the state is there once, by its number, with its one box and a place for the
/// release, and the release added there is that state's.
#[test]
fn a_box_led_to_a_state_that_has_no_release_of_its_key_leads_to_that_state() {
    const ON: &str = "option+f9";
    const KEY: &str = "f8";
    const ENDS: [&str; 4] = ["stop_recording", "recognize", "history", "insert"];
    switched_on(|| {
        for platform in SYSTEMS {
            for library in LIBRARIES {
                let at = format!("{platform:?} {library:?}");
                let mut page = Page::new(platform, library);
                let (new, circle) = (
                    |nr: u32| json!({ "new": nr }),
                    |nr: u32| json!({ "circle": nr }),
                );
                page.made(json!({ "op": "several", "edits": [
                    adds(circle(0), "press", ON, new(0), &[]),
                    adds(new(0), "release", ON, new(1), &[]),
                ]}));
                let down = exit_from(&page, 0, "press", ON).to;
                let idle = exit_from(&page, down, "release", ON).to;
                page.made(json!({ "op": "several", "edits": [
                    adds(circle(idle), "press", KEY, new(0), &["start_recording"]),
                    adds(new(0), "release", KEY, new(1), &[]),
                    adds(new(1), "press", KEY, new(2), &ENDS),
                    adds(new(2), "release", KEY, circle(idle), &[]),
                ]}));
                let press = exit_from(&page, idle, "press", KEY);
                let records = exit_from(&page, press.to, "release", KEY).to;
                page.made(json!({ "op": "set_target", "exit": press.id, "to": circle(records) }));

                let picture = view(&page.settings, &DEFAULTS, platform, false)
                    .unwrap()
                    .diagram;
                let count = Count::of(&picture, &page.reads());
                assert_eq!(
                    (count.without_entry, count.number_not_there),
                    (0, 0),
                    "{at}: {count:?}"
                );
                let there = |index: u32| &picture.states[index as usize];
                let ways: Vec<&str> = picture
                    .transitions
                    .iter()
                    .filter(|way| there(way.from).circle == records)
                    .filter_map(|way| way.exit.as_deref())
                    .collect();
                assert_eq!(ways, [exit_from(&page, records, "press", KEY).id], "{at}");
                let places: Vec<&str> = picture
                    .missing_ends
                    .iter()
                    .filter(|place| there(place.from).circle == records)
                    .map(|place| place.keys.as_str())
                    .collect();
                assert_eq!(places, [KEY], "{at}");

                // Its release added: that state's own box, and no place any more.
                page.made(adds(circle(records), "release", KEY, circle(idle), &ENDS));
                let picture = view(&page.settings, &DEFAULTS, platform, false)
                    .unwrap()
                    .diagram;
                let count = Count::of(&picture, &page.reads());
                assert_eq!(
                    (count.without_entry, count.number_not_there),
                    (0, 0),
                    "{at}: {count:?}"
                );
            }
        }
    });
}

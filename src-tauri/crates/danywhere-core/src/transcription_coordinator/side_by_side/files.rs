//! What is played from files kept elsewhere: the ways of the rules
//! (`workflow/tests/rules_cases.json`), the sequences the proof of today's
//! workflow keeps (`workflow/tests/today_sequences.txt`), and the workflows
//! of the page's tests.

use std::sync::Arc;

use serde_json::Value;

use super::super::workflow_proof;
use super::setups::{as_new, f9_and_t, of_boxes, of_lists, option_space, secret, setup};
use super::{Event, Sequence, Setup, What};
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation::{self, HandyKeys};
use crate::workflow::{Exit, TOGGLE, TOGGLE_POST_PROCESS};

const RULES: &str = include_str!("../../workflow/tests/rules_cases.json");
const TODAY: &str = include_str!("../../workflow/tests/today_sequences.txt");

fn command(name: &str) -> &'static str {
    [TOGGLE, TOGGLE_POST_PROCESS]
        .into_iter()
        .find(|one| *one == name)
        .unwrap_or_else(|| panic!("{name} is no command"))
}

/// A way of the rules: what is played, the step of its case, and what the
/// rules say is recorded after each event, where they do.
pub(super) struct Way {
    pub sequence: Sequence,
    pub step: u64,
    pub records: Vec<Option<String>>,
}

/// The workflows of `rules_cases.json` with a recording that begins secretly
/// and that letting go of its key doesn't end: the page took none while
/// today's flow decided, which records the text at once and hands the key that
/// ends it to the app in front. What the new one does with them is held to the
/// rules alone ([`ways_without_a_way_back`]).
const WITHOUT_A_WAY_BACK: [&str; 2] = ["secret-without-release", "secret-and-another-key"];

/// The ways of [`WITHOUT_A_WAY_BACK`], on macOS.
pub(super) fn ways_without_a_way_back() -> Vec<Way> {
    let rules: Value = serde_json::from_str(RULES).unwrap();
    let mut ways = Vec::new();
    let mut left_out = Vec::new();
    for case in rules["cases"].as_array().unwrap() {
        let name = case["workflow"].as_str().unwrap();
        if WITHOUT_A_WAY_BACK.contains(&name) {
            let boxes: Vec<Exit> = serde_json::from_value(case["exits"].clone()).unwrap();
            let setup = of_boxes(name, KeyPlatform::Macos, HandyKeys, &boxes);
            ways.extend(ways_in(case, &setup.unwrap(), &mut left_out));
        }
    }
    assert!(left_out.is_empty(), "{left_out:?}");
    ways
}

/// Every way of `rules_cases.json`, on macOS, which its workflows are of;
/// and those nothing can be played of, each with the reason: today no message
/// tells the coordinator of a microphone that breaks off, or today's flow has
/// no such workflow ([`WITHOUT_A_WAY_BACK`]), or the page takes none.
pub(super) fn ways_of_the_rules() -> (Vec<Way>, Vec<String>) {
    let rules: Value = serde_json::from_str(RULES).unwrap();
    let platform = KeyPlatform::Macos;
    let mut ways = Vec::new();
    let mut left_out = Vec::new();
    for case in rules["cases"].as_array().unwrap() {
        let name = case["workflow"].as_str().unwrap();
        let setup = match name {
            "factory-macos" => as_new(platform, HandyKeys),
            "f9-and-t" => f9_and_t(platform, HandyKeys),
            "option-space-and-back" => option_space(platform, HandyKeys),
            "secret" => secret(platform, HandyKeys),
            _ if WITHOUT_A_WAY_BACK.contains(&name) => {
                left_out.push(format!("{name}: today's flow has none without a way back"));
                continue;
            }
            _ => {
                let boxes = serde_json::from_value(case["exits"].clone()).unwrap();
                let boxes: Vec<Exit> = boxes;
                match of_boxes(name, platform, HandyKeys, &boxes) {
                    Ok(setup) => setup,
                    Err(why) => {
                        left_out.push(format!("{name}: the page refuses it, {why}"));
                        continue;
                    }
                }
            }
        };
        ways.extend(ways_in(case, &setup, &mut left_out));
    }
    (ways, left_out)
}

/// The ways of `case`, one of `rules_cases.json`, with its workflow in
/// `setup`; those nothing can be played of go into `left_out`.
fn ways_in(case: &Value, setup: &Arc<Setup>, left_out: &mut Vec<String>) -> Vec<Way> {
    let name = case["workflow"].as_str().unwrap();
    let at_work = case["at_work"].as_bool().unwrap_or_default();
    let mut ways = Vec::new();
    for (nr, way) in case["ways"].as_array().unwrap().iter().enumerate() {
        let way = way.as_array().unwrap();
        if way.iter().any(|event| event["on"] == "fail") {
            left_out.push(format!("{name}, way {}: the microphone breaks off", nr + 1));
            continue;
        }
        let name = match case["names"][nr].as_str() {
            Some(own) => format!("{name}, {own}"),
            None => format!("{name}, way {}", nr + 1),
        };
        let (events, records) = way_played(way, at_work.then_some(name.as_str()));
        ways.push(Way {
            sequence: Sequence {
                name,
                setup: setup.clone(),
                events,
                at_once: !at_work,
            },
            step: case["step"].as_u64().unwrap(),
            records,
        });
    }
    ways
}

/// The ways of what whoever reports the keys is told (`reports`): a key
/// reported down that is down already is a repeat, or its release was lost.
pub(super) fn reports_of_the_rules() -> Vec<Way> {
    let rules: Value = serde_json::from_str(RULES).unwrap();
    let platform = KeyPlatform::Macos;
    let way = |(nr, one): (usize, &Value)| {
        let setup = match one["workflow"].as_str().unwrap() {
            "factory-macos" => as_new(platform, HandyKeys),
            "f9-and-t" => f9_and_t(platform, HandyKeys),
            "secret" => secret(platform, HandyKeys),
            name => panic!("no workflow {name}"),
        };
        let mut events = Vec::new();
        let mut records = Vec::new();
        for moment in one["way"].as_array().unwrap() {
            let keys = moment["keys"].as_str().unwrap_or_default().to_string();
            let what = match moment["report"].as_str() {
                None => What::Waits,
                Some("down") => What::Press(keys),
                Some("up") => What::Release(keys),
                Some("cancel") => What::Cancel,
                Some(report) => panic!("{report} is no report"),
            };
            let at = moment["at_ms"].as_u64().unwrap();
            events.push(Event { at, what });
            records.push(moment["recording"].as_str().map(str::to_string));
        }
        Way {
            sequence: Sequence {
                name: format!("report {}, {}", nr + 1, one["rule"].as_str().unwrap()),
                setup,
                events,
                at_once: true,
            },
            step: one["step"].as_u64().unwrap(),
            records,
        }
    };
    let reports = rules["reports"].as_array().unwrap();
    reports.iter().enumerate().map(way).collect()
}

/// The events of a way, 90 ms apart, a hold time where it passes. `at_work`:
/// a dictation is ended before it, by a tap of the name's workflow.
fn way_played(way: &[Value], at_work: Option<&str>) -> (Vec<Event>, Vec<Option<String>>) {
    let mut events = Vec::new();
    let mut records = Vec::new();
    let mut down: Vec<(String, u64)> = Vec::new();
    let mut at = 0;
    if at_work.is_some() {
        for (at, press) in [(0, true), (90, false), (500, true), (590, false)] {
            let keys = "ctrl+space".to_string();
            let what = match press {
                true => What::Press(keys),
                false => What::Release(keys),
            };
            events.push(Event { at, what });
            records.push(None);
        }
        at = 1_000;
    }
    let secret = at_work.is_some_and(|name| name.starts_with("secret"));
    for event in way {
        at += 90;
        // The cases begun at work name the key alone.
        let keys = match event["keys"].as_str().unwrap_or_default() {
            "space" if at_work.is_some() => "ctrl+space",
            "x" if secret => "ctrl+x",
            "other" => "v",
            keys => keys,
        };
        let same = |one: &String| {
            let main = |keys: &str| keys.rsplit('+').next().unwrap_or(keys).to_string();
            main(one) == main(keys)
        };
        let what = match event["on"].as_str().unwrap() {
            "press" => {
                down.push((keys.to_string(), at));
                What::Press(keys.to_string())
            }
            "release" => {
                let one = down.iter().position(|(one, _)| same(one)).expect("is down");
                What::Release(down.remove(one).0)
            }
            "time" => {
                let (_, since) = down.iter().find(|(one, _)| same(one)).expect("is down");
                at = at.max(since + 310);
                What::Waits
            }
            "command" => What::Command(command(keys)),
            "cancel" => What::Cancel,
            "reset" => What::ToRest,
            "edit" => What::Changed,
            "away" => What::Away,
            "worked" => What::Finished,
            on => panic!("{on} is no event"),
        };
        // What it cuts fails, and works again after it.
        let cut_fails = event["cut"] == "fails";
        let mut push = |at: u64, what: What, records_: Option<String>| {
            events.push(Event { at, what });
            records.push(records_);
        };
        if cut_fails {
            push(at - 1, What::Cut(false), None);
        }
        push(at, what, event["recording"].as_str().map(str::to_string));
        if cut_fails {
            push(at + 80, What::Cut(true), None);
        }
    }
    (events, records)
}

/// A line of `today_sequences.txt`: its events, and what they came to.
pub(super) struct Kept {
    pub sequence: Sequence,
    pub did: Vec<String>,
}

/// The lines the proof keeps of the factory's keys, on each system with each
/// library.
pub(super) fn kept_sequences() -> Vec<Kept> {
    let mut kept = Vec::new();
    let mut setup: Option<Arc<Setup>> = None;
    for line in TODAY.lines() {
        if let Some(case) = line.strip_prefix("## ") {
            setup = case.strip_prefix("factory on ").map(|on| {
                let (system, library) = on.split_once(" with ").unwrap();
                let named = |one: &&KeyPlatform| workflow_proof::system_name(**one) == system;
                let platform = *workflow_proof::SYSTEMS.iter().find(named).unwrap();
                let named =
                    |one: &&KeyboardImplementation| workflow_proof::library_name(**one) == library;
                let library = *workflow_proof::LIBRARIES.iter().find(named).unwrap();
                as_new(platform, library)
            });
        }
        let (Some(setup), Some((events, did))) = (&setup, line.split_once(" => ")) else {
            continue;
        };
        let events = events
            .split(", ")
            .map(|event| {
                let (at, words) = event.split_once(' ').unwrap();
                let (what, keys) = words.split_once(' ').unwrap_or((words, ""));
                let what = match what {
                    "down" => What::Press(keys.to_string()),
                    "up" => What::Release(keys.to_string()),
                    "command" => What::Command(command(keys)),
                    // There Escape cancels on Linux too, where the app
                    // doesn't register it.
                    "escape" if setup.platform == KeyPlatform::Linux => What::Cancel,
                    "escape" => What::Escape,
                    "other" => What::Press("v".to_string()),
                    _ => panic!("{words} is no event"),
                };
                Event {
                    at: at.parse().unwrap(),
                    what,
                }
            })
            .collect();
        let did = match did {
            "nothing" => Vec::new(),
            did => did.split(", ").map(str::to_string).collect(),
        };
        kept.push(Kept {
            sequence: Sequence {
                name: format!("kept, on {}", setup.name),
                setup: setup.clone(),
                events,
                at_once: true,
            },
            did,
        });
    }
    kept
}

/// The workflows of `byHand.json`, which were drawn on macOS, as they run on a
/// computer that opens their settings: those whose name `is_asked_for`.
pub(super) fn by_hand_on(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    is_asked_for: impl Fn(&str) -> bool,
) -> Vec<Arc<Setup>> {
    let all = crate::workflow::tests::by_hand::settings_after_each_change().into_iter();
    all.map(|(name, settings)| (format!("byHand.json {name}"), settings))
        .filter(|(name, _)| is_asked_for(name))
        .map(|(name, settings)| setup(name, platform, library, settings))
        .collect()
}

/// Every workflow of the tests' files: those of `byHand.json` and
/// `states.json`, and the lists of the proof's cases, among them each
/// settings file of an earlier version, which `views.json` shows.
pub(super) fn workflows_of_files() -> Vec<Arc<Setup>> {
    let mut all = by_hand_on(KeyPlatform::Macos, HandyKeys, |_| true);
    let states = super::super::workflow_page::settings_after_each_change;
    for (name, settings) in states(KeyPlatform::Linux, HandyKeys) {
        let name = format!("states.json {name}");
        all.push(setup(name, KeyPlatform::Linux, HandyKeys, settings));
    }
    for case in workflow_proof::cases() {
        all.push(of_lists(
            &case.name,
            case.platform,
            case.library,
            &case.values,
        ));
    }
    all
}

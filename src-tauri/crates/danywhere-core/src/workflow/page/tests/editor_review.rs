//! What the form of a new exit hands over (`stateExit.ts`, `addingOf`), given
//! to the program itself: what the form offers has to be taken, and the
//! picture shows every exit of the file.

use super::taking_away::{Page, DEFAULTS, LIBRARIES, SYSTEMS};
use super::*;
use crate::workflow::view::view;

fn at(circle: u64) -> Value {
    json!({ "circle": circle })
}

fn new(n: u64) -> Value {
    json!({ "new": n })
}

fn exit(from: Value, on: &str, keys: &str, to: Value, steps: &[&str]) -> Value {
    let steps: Vec<Value> = steps.iter().map(|step| json!({ "do": step })).collect();
    json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
            "steps": steps, "like": null })
}

/// A tap as the form stores it.
fn tap(from: Value, keys: &str, pressed: u64, to: Value, steps: &[&str]) -> Vec<Value> {
    vec![
        exit(from, "press", keys, new(pressed), steps),
        exit(new(pressed), "release", keys, to, &[]),
    ]
}

fn several(edits: Vec<Value>) -> Value {
    json!({ "op": "several", "edits": edits })
}

const TEXT_END: [&str; 4] = ["stop_recording", "recognize", "history", "insert"];
const INSTRUCTION_END: [&str; 5] = [
    "stop_recording",
    "recognize",
    "post_process_with_instruction",
    "history",
    "insert",
];

fn find(page: &Page, from: u64, on: &str, keys: &str) -> Option<Value> {
    let exits = serde_json::to_value(page.reads().exits).unwrap();
    exits
        .as_array()
        .unwrap()
        .iter()
        .cloned()
        .find(|exit| exit["from"] == from && exit["on"] == on && exit["keys"] == keys)
}

fn leads(page: &Page, from: u64, on: &str, keys: &str) -> u64 {
    find(page, from, on, keys).unwrap()["to"].as_u64().unwrap()
}

/// Rest, F13 tapped, a new state, F13 tapped, rest: the form's proposal.
fn with_state(page: &mut Page) -> u64 {
    let mut edits = tap(at(0), "f13", 1, new(0), &[]);
    edits.extend(tap(new(0), "f13", 2, at(0), &[]));
    page.made(several(edits));
    let pressed = leads(page, 0, "press", "f13");
    leads(page, pressed, "release", "f13")
}

/// `check` on every system with either key library; what it says of each.
fn everywhere(name: &str, check: impl Fn(&mut Page, KeyPlatform) -> Vec<String>) -> Vec<String> {
    let mut said = Vec::new();
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let mut page = Page::new(platform, library);
            for line in check(&mut page, platform) {
                let line = format!("{platform:?} {library:?}: {line}");
                println!("REVIEW {name} {line}");
                said.push(line);
            }
        }
    }
    said
}

/// A state one comes to by a tap of F13 and with F14 held: F14 is down there
/// on some ways only. The form proposes a tap to a new state and offers one
/// to rest.
fn sometimes_down(page: &mut Page) -> Result<u64, String> {
    let state = with_state(page);
    let back = find(page, state, "press", "f13").unwrap();
    page.remove(back["id"].as_str().unwrap())?;
    page.make(&exit(at(0), "press", "f14", at(state), &[]))?;
    let down = page.reads().keys_at;
    let down = down
        .iter()
        .find(|one| u64::from(one.circle) == state)
        .unwrap();
    println!("REVIEW down in {state}: {:?}", down.down);
    Ok(state)
}

#[test]
fn a_key_down_on_some_ways_is_no_offer_the_program_turns_down() {
    let refused = everywhere("sometimes", |page, platform| {
        let state = match sometimes_down(page) {
            Ok(state) => state,
            Err(code) => return vec![format!("not built: {code}")],
        };
        let mut said = Vec::new();
        let to_rest = several(tap(at(state), "f15", 1, at(0), &[]));
        let mut to_new = tap(at(state), "f15", 1, new(0), &[]);
        to_new.extend(tap(new(0), "f15", 2, at(0), &[]));
        for (what, change) in [("to rest", to_rest), ("to a new state", several(to_new))] {
            if let Some(code) = refusal(&page.settings, &DEFAULTS, &change, platform) {
                said.push(format!("{what}: {code}"));
            }
        }
        said
    });
    assert!(refused.is_empty(), "{refused:#?}");
}

#[test]
fn the_other_side_of_a_modifier_that_is_down_is_no_offer_the_program_turns_down() {
    let refused = everywhere("sides", |page, platform| {
        if let Err(code) = page.make(&exit(at(0), "press", "option_right", new(0), &[])) {
            return vec![format!("not built: {code}")];
        }
        let state = leads(page, 0, "press", "option_right");
        // Another key beside it is taken: the control.
        let other = several(tap(at(state), "f15", 1, new(0), &[]));
        let other = refusal(&page.settings, &DEFAULTS, &other, platform);
        println!("REVIEW control {platform:?}: {other:?}");
        let edits = tap(at(state), "option_left", 1, new(0), &[]);
        refusal(&page.settings, &DEFAULTS, &several(edits), platform)
            .into_iter()
            .collect()
    });
    assert!(refused.is_empty(), "{refused:#?}");
}

#[test]
fn every_event_takes_every_action_the_form_offers_where_none_records() {
    let refused = everywhere("offers", |page, platform| {
        page.made(exit(at(0), "press", "f16", new(0), &[]));
        let held = leads(page, 0, "press", "f16");
        let mut said = Vec::new();
        for (starts, ends) in [
            (vec![], vec![]),
            (vec!["start_recording"], TEXT_END.to_vec()),
            (vec!["start_instruction"], INSTRUCTION_END.to_vec()),
        ] {
            let ended = |edits: Vec<Value>| {
                let mut edits = edits;
                edits.extend(tap(new(0), "f16", 2, at(0), &ends));
                several(edits)
            };
            let offers = [
                ("tap at rest", ended(tap(at(0), "f17", 1, new(0), &starts))),
                (
                    "press at rest",
                    exit(at(0), "press", "f17", new(0), &starts),
                ),
                ("time", exit(at(held), "time", "f16", new(0), &starts)),
                (
                    "release",
                    ended(vec![exit(at(held), "release", "f16", new(0), &starts)]),
                ),
            ];
            for (what, change) in offers {
                if let Some(code) = refusal(&page.settings, &DEFAULTS, &change, platform) {
                    said.push(format!("{what} {starts:?}: {code}"));
                }
            }
        }
        said
    });
    assert!(refused.is_empty(), "{refused:#?}");
}

#[test]
fn the_picture_shows_every_exit_and_no_way_twice() {
    let wrong = everywhere("picture", |page, platform| {
        let mut said = Vec::new();
        if let Err(code) = sometimes_down(page) {
            said.push(format!("not built: {code}"));
        }
        let shown = view(&page.settings, &DEFAULTS, platform, false).unwrap();
        let shown = serde_json::to_value(shown).unwrap();
        let ways = shown["diagram"]["transitions"].as_array().unwrap().clone();
        let mut seen: Vec<String> = Vec::new();
        for way in &ways {
            let one = format!("{} {} {}", way["from"], way["on"], way["keys"]);
            if seen.contains(&one) {
                said.push(format!("twice: {one}"));
            }
            seen.push(one);
        }
        for exit in serde_json::to_value(page.reads().exits)
            .unwrap()
            .as_array()
            .unwrap()
        {
            let times = ways.iter().filter(|way| way["exit"] == exit["id"]).count();
            let at = format!("{} {} {}", exit["from"], exit["on"], exit["keys"]);
            if times == 0 {
                said.push(format!("missing: {at}"));
            } else if times > 1 {
                println!("REVIEW drawn {times} times: {at}");
            }
        }
        said
    });
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The window's own rule of one key (`mainKeyOf` in `src/lib/keyPress.ts`)
/// tells the sides of a modifier apart; this is what the program says.
#[test]
fn which_combinations_are_one_key() {
    use crate::workflow::keys::same_key;
    let one = |a: &str, b: &str| same_key(a, b);
    let said = [
        one("option_left", "option_right"),
        one("option", "option_right"),
        one("fn", "fn"),
        one("ctrl+f13", "shift+f13"),
        one("option_right", "option_right+space"),
    ];
    assert_eq!(said, [true, true, true, true, false]);
}

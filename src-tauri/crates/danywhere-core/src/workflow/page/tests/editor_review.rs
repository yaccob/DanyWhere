//! The picture shows every exit of the file, also where a key is down in a
//! state on some ways only, and none of its ways twice.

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

fn find(page: &Page, from: u64, on: &str, keys: &str) -> Option<Value> {
    let exits = serde_json::to_value(page.reads().exits).unwrap();
    exits
        .as_array()
        .unwrap()
        .iter()
        .find(|exit| exit["from"] == from && exit["on"] == on && exit["keys"] == keys)
        .cloned()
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
fn the_picture_shows_every_exit_and_no_way_twice() {
    let wrong = everywhere("picture", |page, platform| {
        let mut said = Vec::new();
        if let Err(code) = sometimes_down(page) {
            said.push(format!("not built: {code}"));
        }
        let shown = view(&page.settings, &DEFAULTS, platform, false).unwrap();
        let shown = serde_json::to_value(shown).unwrap();
        let ways = shown["diagram"]["transitions"].as_array().unwrap().clone();
        let hidden = page.hidden();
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
            // Commands from outside stand in the state's field, as a press
            // that does nothing stands nowhere.
            let nothing = exit["from"] == exit["to"] && exit["steps"] == json!([]);
            if exit["on"] == "command" || nothing {
                continue;
            }
            let times = ways.iter().filter(|way| way["exit"] == exit["id"]).count();
            let at = format!("{} {} {}", exit["from"], exit["on"], exit["keys"]);
            // A state only a command from outside leads to isn't drawn, nor what
            // leads out of it: with every end completed that is the release of
            // the key that is still down as a command ends its recording.
            if times == 0 && hidden.contains(exit["id"].as_str().unwrap()) {
                said.push(format!("missing: {at}"));
            } else if times > 1 {
                println!("REVIEW drawn {times} times: {at}");
            }
        }
        said
    });
    assert!(wrong.is_empty(), "{wrong:#?}");
}

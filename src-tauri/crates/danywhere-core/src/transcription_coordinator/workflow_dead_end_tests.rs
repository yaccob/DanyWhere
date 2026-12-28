//! A state no key leads out of any more, since the person took its last box
//! away on the page "Workflow" (user, 2026-12-27): nobody stays in it. "Back
//! to Rest" leads out of it, out of a recording Escape, and every key then
//! does what it does at rest.

use serde_json::json;

use super::workflow_states::{everywhere, factory, Desk};
use super::Command;
use crate::append_text::KeyPlatform;
use crate::profile_layers::Scope;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::page::{edit, editing, EditableExit};
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::{stored, REST};

fn exits(settings: &AppSettings, platform: KeyPlatform) -> Vec<EditableExit> {
    editing(settings, &Scope::Defaults, platform).unwrap().exits
}

fn changed(settings: &mut AppSettings, platform: KeyPlatform, change: serde_json::Value) {
    edit(settings, &Scope::Defaults, &change, platform)
        .unwrap_or_else(|code| panic!("{change}: refused with {code}"));
    stored::settle(settings, platform, None);
}

/// "Escape" where a recording shows, then the line of the tray's menu, as a
/// person gets out from anywhere; with no key down.
fn out_of_it(desk: &mut Desk, name: &str) {
    if desk.records() {
        desk.escape();
    }
    assert!(!desk.records(), "{name}: Escape ends every recording");
    desk.command(Command::ToRest);
    assert_eq!(desk.circle(), REST, "{name}: back to rest");
}

#[test]
fn out_of_a_state_without_a_box_the_tray_s_line_leads_to_rest() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let mut settings = factory(platform, library);
        let start = exits(&settings, platform)
            .into_iter()
            .find(|exit| exit.from == REST && exit.on == "press")
            .and_then(|exit| exit.keys)
            .expect("a key starts");
        let press = |from, keys: &str, to| {
            json!({ "op": "add_exit", "from": from, "on": "press", "keys": keys, "to": to,
                    "steps": [], "like": null })
        };
        let state = json!({ "new": 0 });
        let rest = json!({ "circle": REST });
        changed(
            &mut settings,
            platform,
            json!({ "op": "several", "edits": [
                press(rest.clone(), "ctrl+f9", state.clone()), press(state, "ctrl+f8", rest),
            ] }),
        );
        let back = exits(&settings, platform)
            .into_iter()
            .find(|exit| exit.keys.as_deref() == Some("ctrl+f8"))
            .unwrap();
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap("ctrl+f9");
        assert_eq!(desk.circle(), back.from, "{name}");
        // Taken away while the state applies: a changed workflow begins at
        // rest.
        changed(
            &mut settings,
            platform,
            json!({ "op": "remove_exit", "exit": back.id }),
        );
        desk.change(settings.clone());
        assert_eq!(desk.circle(), REST, "{name}");
        let at_rest = desk.keys();
        desk.tap("ctrl+f9");
        assert_eq!(desk.circle(), back.from, "{name}");
        assert_eq!(
            desk.keys(),
            Vec::<String>::new(),
            "{name}: no key of its own"
        );
        desk.did();
        desk.tap(&start);
        assert_eq!(desk.did(), Vec::<String>::new(), "{name}: nothing starts");
        desk.escape();
        assert_eq!(
            desk.circle(),
            back.from,
            "{name}: Escape is the app's in front"
        );
        out_of_it(&mut desk, name);
        assert_eq!(desk.keys(), at_rest, "{name}");
        desk.did();
        desk.tap(&start);
        let did = desk.did();
        let started = did.first().is_some_and(|did| did.starts_with("start"));
        assert!(started, "{name}: {start} does what it did at rest: {did:?}");
    });
}

/// Every box of the factory's workflow and of a branch goes, one after the
/// other in any order, and after each a row of keys at random: whatever they
/// lead to, once they are let go of a person gets out of it, and the next
/// press at rest does what it does right after a start of the app.
#[test]
fn whatever_boxes_are_left_nobody_stays_where_no_key_leads_on() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let mut numbers = Numbers(0x5eed_0786_1227);
        let mut settings = factory(platform, library);
        let press = |from, keys: &str, to| {
            json!({ "op": "add_exit", "from": from, "on": "press", "keys": keys, "to": to,
                    "steps": [], "like": null })
        };
        let (rest, one, two) = (
            json!({ "circle": REST }),
            json!({ "new": 0 }),
            json!({ "new": 1 }),
        );
        changed(
            &mut settings,
            platform,
            json!({ "op": "several", "edits": [
                press(rest.clone(), "ctrl+f9", one.clone()), press(one, "ctrl+f8", two.clone()),
                press(two, "ctrl+f9", rest),
            ] }),
        );
        let mut keys: Vec<String> = Vec::new();
        for exit in exits(&settings, platform) {
            let key = exit.keys.filter(|key| exit.on == "press" && key != "other");
            keys.extend(key.filter(|key| !keys.contains(key)));
        }
        let mut dead = 0;
        loop {
            let left = exits(&settings, platform);
            if left.is_empty() {
                break;
            }
            let gone = &left[numbers.below(left.len())];
            let name = format!("{name}, without {gone:?}");
            changed(
                &mut settings,
                platform,
                json!({ "op": "remove_exit", "exit": gone.id }),
            );
            let mut desk = Desk::new(&settings, platform, library);
            for _ in 0..12 {
                let key = keys[numbers.below(keys.len())].clone();
                if numbers.below(3) == 0 {
                    let another = &keys[numbers.below(keys.len())];
                    desk.press(&key);
                    if key.rsplit('+').next() != another.rsplit('+').next() {
                        desk.tap(another);
                    }
                    desk.release(&key);
                } else {
                    desk.tap(&key);
                }
            }
            dead += usize::from(desk.circle() != REST);
            out_of_it(&mut desk, &name);
            let mut fresh = Desk::new(&settings, platform, library);
            assert_eq!(desk.keys(), fresh.keys(), "{name}");
            for key in &keys {
                desk.did();
                fresh.did();
                desk.tap(key);
                fresh.tap(key);
                assert_eq!(desk.did(), fresh.did(), "{name}: {key}");
                out_of_it(&mut desk, &name);
                out_of_it(&mut fresh, &name);
            }
        }
        assert!(dead > 0, "{name}: some ended in a state");
    });
}

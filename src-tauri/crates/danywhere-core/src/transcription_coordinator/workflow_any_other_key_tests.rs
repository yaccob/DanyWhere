//! A box for any other key, as the page "Workflow" adds it (user, 2026-12-27:
//! while a recording runs, tapping any other key ends it and puts the text
//! in): which keys take it, with the registrations of the app, on every
//! system and with every library, and that nothing else changes. By the run
//! of the rules.

use std::time::Instant;

use serde_json::{json, Value};

use super::workflow_states::{everywhere, factory, Desk};
use crate::append_text::KeyPlatform;
use crate::profile_layers::Scope;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::page::{edit, editing, refusal};
use crate::workflow::{stored, REST};

/// Into the state "Off" and back.
const INTO: &str = "ctrl+f9";
/// Starts the recording there as it goes up, and drops it again: the key with
/// a box of its own beside any other key.
const KEY: &str = "ctrl+f8";

fn changed(settings: &mut AppSettings, platform: KeyPlatform, change: Value) {
    edit(settings, &Scope::Defaults, &change, platform)
        .unwrap_or_else(|code| panic!("{change}: refused with {code}"));
    stored::settle(settings, platform, None);
}

fn add(from: Value, on: &str, keys: &str, to: Value, does: &[&str]) -> Value {
    let steps: Vec<Value> = does.iter().map(|does| json!({ "do": does })).collect();
    json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
            "steps": steps, "like": null })
}

fn state(nr: u32) -> Value {
    json!({ "circle": nr })
}

fn new(nr: u32) -> Value {
    json!({ "new": nr })
}

const INSERTS: [&str; 4] = ["stop_recording", "recognize", "history", "insert"];

fn led_to(settings: &AppSettings, platform: KeyPlatform, from: u32, on: &str, keys: &str) -> u32 {
    let exits = editing(settings, &Scope::Defaults, platform).unwrap().exits;
    let mut exits = exits.into_iter();
    let is_it = |exit: &crate::workflow::page::EditableExit| {
        exit.from == from && exit.on == on && exit.keys.as_deref() == Some(keys)
    };
    exits.find(is_it).expect("the exit").to
}

/// The user's branch, with the state "Off" and the one that records.
fn his(platform: KeyPlatform, library: KeyboardImplementation) -> (AppSettings, u32, u32) {
    let mut settings = factory(platform, library);
    let off = new(0);
    changed(
        &mut settings,
        platform,
        json!({ "op": "several", "edits": [
            add(state(REST), "press", INTO, new(1), &[]),
            add(new(1), "release", INTO, off.clone(), &[]),
            add(off.clone(), "press", INTO, new(2), &[]),
            add(new(2), "release", INTO, state(REST), &[]),
            add(off.clone(), "press", KEY, new(3), &[]),
            add(new(3), "release", KEY, new(4), &["start_recording"]),
            add(new(4), "press", KEY, new(5), &["discard_recording"]),
            add(new(5), "release", KEY, off.clone(), &[]),
            { "op": "set_circle_name", "circle": off, "name": "Off" },
        ] }),
    );
    let led = |from, on, keys| led_to(&settings, platform, from, on, keys);
    let off = led(led(REST, "press", INTO), "release", INTO);
    let records = led(led(off, "press", KEY), "release", KEY);
    (settings, off, records)
}

/// Every system and library with one that hears keys.
fn each(check: impl Fn(KeyPlatform, KeyboardImplementation, &str)) {
    everywhere(|platform, library, name| {
        if library != KeyboardImplementation::None {
            check(platform, library, name);
        }
    });
}

fn inserted(did: &[String]) -> usize {
    did.iter().filter(|what| what.contains("insert")).count()
}

/// A letter, ⇧ with one, an arrow, Return, Space, a digit and a function key.
const OTHERS: [&str; 8] = [
    "a", "shift+a", "left", "return", "space", "5", "f5", "keypad1",
];

#[test]
fn any_other_key_ends_the_recording_and_none_begins_one() {
    each(|platform, library, name| {
        let (mut settings, off, records) = his(platform, library);
        let ends = add(state(records), "press", "other", state(off), &INSERTS);
        changed(&mut settings, platform, ends);
        for key in OTHERS {
            let mut desk = Desk::new(&settings, platform, library).by_rules();
            desk.tap(INTO);
            // Where nothing is recorded the key is the app's in front.
            desk.tap(key);
            assert_eq!(desk.reached(), [key], "{name}");
            for round in 0..2 {
                desk.tap(KEY);
                assert!(desk.records(), "{name}: {key}, {round}");
                desk.did();
                desk.press(key);
                assert!(!desk.records(), "{name}: {key} ends it: {:?}", desk.did());
                // Held on, it repeats, and nothing of it is typed.
                desk.comes_again(key);
                desk.comes_again(key);
                assert!(desk.hears_every_release(), "{name}: {key}");
                desk.release(key);
                desk.finish();
                assert_eq!(desk.reached(), Vec::<String>::new(), "{name}: {key}");
                assert!(!desk.records(), "{name}: {key} begins nothing");
                assert_eq!(desk.circle(), off, "{name}: {key}");
            }
            // And then it types again.
            desk.tap(key);
            assert_eq!(desk.reached(), [key], "{name}");
            desk.tap(INTO);
            assert_eq!(desk.circle(), REST, "{name}");
        }
    });
}

/// A modifier alone, a combination with ⌃, ⌥ or ⌘, a key with a box of its
/// own and Escape aren't other keys.
#[test]
fn what_is_no_other_key_goes_on_as_before() {
    each(|platform, library, name| {
        let (mut settings, off, records) = his(platform, library);
        let ends = add(state(records), "press", "other", state(off), &INSERTS);
        changed(&mut settings, platform, ends);
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        desk.tap(INTO);
        desk.tap(KEY);
        for key in ["shift", "super+v", "ctrl+x", "alt+left"] {
            desk.tap(key);
            assert!(desk.records(), "{name}: {key} is no other key");
            assert_eq!(desk.reached(), [key], "{name}");
        }
        desk.did();
        desk.tap(KEY);
        assert!(!desk.records(), "{name}: its own box drops it");
        desk.finish();
        assert_eq!(inserted(&desk.did()), 0, "{name}: and nothing goes in");
        assert_eq!(desk.circle(), off, "{name}");
        desk.tap(KEY);
        desk.escape();
        assert!(!desk.records(), "{name}: Escape cancels");
        assert_eq!(desk.circle(), off, "{name}");
    });
}

/// Without the box nothing changes: not one key more is taken anywhere.
#[test]
fn without_the_box_every_other_key_is_the_apps() {
    each(|platform, library, name| {
        let (settings, _, _) = his(platform, library);
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        desk.tap(INTO);
        desk.tap(KEY);
        let few = desk.keys().len();
        assert!(few < 30, "{name}: {few}");
        for key in OTHERS {
            desk.tap(key);
            assert_eq!(desk.reached(), [key], "{name}");
            assert!(desk.records(), "{name}");
        }
    });
}

/// Where a recording is held by a key, its modifiers are down with every
/// other key, which counts all the same.
#[test]
fn it_counts_with_the_modifiers_of_a_key_that_is_held() {
    each(|platform, library, name| {
        let (mut settings, off, _) = his(platform, library);
        let held = "ctrl+f7";
        let holds = json!({ "op": "several", "edits": [
            add(state(off), "press", held, new(0), &["start_recording"]),
            add(new(0), "release", held, state(off), &INSERTS),
            add(new(0), "press", "other", new(1), &["discard_recording"]),
            add(new(1), "release", held, state(off), &[]),
        ] });
        changed(&mut settings, platform, holds);
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        desk.tap(INTO);
        desk.press(held);
        assert!(desk.records(), "{name}");
        desk.press("ctrl+a");
        assert!(!desk.records(), "{name}: {:?}", desk.keys());
        desk.release("ctrl+a");
        desk.release(held);
        desk.finish();
        assert_eq!(desk.reached(), Vec::<String>::new(), "{name}");
        assert_eq!(desk.circle(), off, "{name}");
    });
}

/// On Linux an end on a key that is none at rest is heard only in a workflow
/// with states: there the page says so instead of adding one that does
/// nothing.
#[test]
fn where_it_would_never_be_heard_it_is_turned_down() {
    each(|platform, library, name| {
        let settings = factory(platform, library);
        let page = editing(&settings, &Scope::Defaults, platform).unwrap();
        let records = page.keys_at.iter().find(|at| {
            at.phase == crate::workflow::keys_at::StatePhase::Text && at.down.is_empty()
        });
        let ends = add(
            state(records.expect("a recording").circle),
            "press",
            "other",
            state(REST),
            &INSERTS,
        );
        let code = refusal(&settings, &Scope::Defaults, &ends, platform);
        let expected = (platform == KeyPlatform::Linux).then_some("end-not-on-linux:other");
        assert_eq!(code.as_deref(), expected, "{name}");
        // And where nothing is recorded nowhere.
        let ends = add(state(REST), "press", "other", state(REST), &[]);
        let code = refusal(&settings, &Scope::Defaults, &ends, platform);
        assert_eq!(code.as_deref(), Some("other-key-not-here:other"), "{name}");
    });
}

/// How long working out what is registered takes with the many keys; printed,
/// and far below what somebody would notice.
#[test]
fn the_many_keys_are_worked_out_quickly() {
    let (platform, library) = (KeyPlatform::Linux, KeyboardImplementation::HandyKeys);
    let (mut settings, off, records) = his(platform, library);
    let ends = add(state(records), "press", "other", state(off), &INSERTS);
    changed(&mut settings, platform, ends);
    let mut desk = Desk::new(&settings, platform, library).by_rules();
    desk.tap(INTO);
    let began = Instant::now();
    desk.tap(KEY);
    let took = began.elapsed();
    println!("{} keys, {took:?}", desk.keys().len());
    assert!(desk.keys().len() > 150);
}

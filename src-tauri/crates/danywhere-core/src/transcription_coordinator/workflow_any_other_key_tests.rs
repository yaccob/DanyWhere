//! A box for any other key, as the page "Workflow" adds it (user, 2026-12-27:
//! while a recording runs, tapping any other key ends it and puts the text
//! in): which keys take it, with the registrations of the app, on every
//! system and with every library, and that nothing else changes. By the run
//! of the rules.

use std::collections::BTreeSet;
use std::time::Instant;

use serde_json::{json, Value};

use super::workflow_states::{everywhere, factory, Desk};
use crate::append_text::KeyPlatform;
use crate::profile_layers::Scope;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::decide;
use crate::workflow::evaluator::{Evaluator, Place};
use crate::workflow::page::{edit, editing, refusal};
use crate::workflow::registration::by_state::KeysNow;
use crate::workflow::view::view_by;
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

/// Longer than a key held on from before is taken for one (`QUIET_MS`).
pub(super) const SPOKEN_MS: u64 = 400;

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

/// A letter, ⇧ with one, Return, Space, a digit, the keypad, an arrow, the
/// keys around it and function keys.
const OTHERS: [&str; 12] = [
    "a",
    "shift+a",
    "return",
    "space",
    "5",
    "keypad1",
    "left",
    "shift+up",
    "home",
    "forwarddelete",
    "f5",
    "f12",
];

/// `key` as the library reports its press: macOS sets fn on the last six of
/// [`OTHERS`] though nobody holds it (read off a Mac), and handy-keys hands it
/// on; Carbon's shortcuts know no fn.
pub(super) fn heard_as(
    key: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> String {
    let has_fn = OTHERS[6..].contains(&key);
    match (platform, library) {
        (KeyPlatform::Macos, KeyboardImplementation::HandyKeys) if has_fn => format!("fn+{key}"),
        _ => key.to_string(),
    }
}

#[test]
fn any_other_key_ends_the_recording_and_none_begins_one() {
    each(|platform, library, name| {
        let (mut settings, off, records) = his(platform, library);
        let ends = add(state(records), "press", "other", state(off), &INSERTS);
        changed(&mut settings, platform, ends);
        for key in OTHERS {
            let key = &*heard_as(key, platform, library);
            let mut desk = Desk::new(&settings, platform, library).by_rules();
            desk.tap(INTO);
            // Where nothing is recorded the key is the app's in front.
            desk.tap(key);
            assert_eq!(desk.reached(), [key], "{name}");
            for round in 0..2 {
                desk.tap(KEY);
                desk.until(desk.now + SPOKEN_MS);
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

/// A key held on from before the recording is repeated by the system: no press.
/// Let go of and pressed again it is one.
#[test]
fn a_key_held_on_from_before_ends_nothing() {
    each(|platform, library, name| {
        let (mut settings, off, records) = his(platform, library);
        let ends = add(state(records), "press", "other", state(off), &INSERTS);
        changed(&mut settings, platform, ends);
        for key in ["a", "return"] {
            let mut desk = Desk::new(&settings, platform, library).by_rules();
            desk.tap(INTO);
            desk.press(key);
            desk.tap(KEY);
            for _ in 0..30 {
                desk.until(desk.now + 90);
                desk.comes_again(key);
                assert!(desk.records(), "{name}: {key} is only held on");
            }
            desk.release(key);
            assert!(desk.records(), "{name}: {key}");
            desk.tap(key);
            assert!(!desk.records(), "{name}: {key} is pressed now");
            desk.finish();
            assert_eq!(desk.circle(), off, "{name}");
            // And nothing stays taken.
            desk.reached();
            desk.tap(key);
            assert_eq!(desk.reached(), [key], "{name}");
        }
    });
}

/// Another app takes the keyboard for itself (macOS Secure Input) or gives it
/// back at any moment around the press: no other key is taken from it, and
/// once the recording is over none stays taken anywhere.
#[test]
fn no_other_key_stays_taken_after_the_keyboard_was_held_by_another_app() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let (mut settings, off, records) = his(platform, library);
    let ends = add(state(records), "press", "other", state(off), &INSERTS);
    changed(&mut settings, platform, ends);
    let others = |desk: &Desk| {
        let app = desk.shared.app();
        let ids = app.registered.values().map(|one| &one.id);
        ids.filter(|id| decide::is_binding_of_other(id)).count()
    };
    let mut stay = Vec::new();
    // When it is taken and when it is given back: before the press, while the
    // key is down, after its release, once the text is in, never.
    for (taken, back) in [
        (0, 1),
        (0, 2),
        (0, 3),
        (1, 2),
        (1, 3),
        (2, 3),
        (1, 4),
        (2, 4),
    ] {
        for key in ["a", "return", "fn+left"] {
            let mut desk = Desk::new(&settings, platform, library).by_rules();
            desk.may_be_taken_off = true;
            desk.tap(INTO);
            desk.tap(KEY);
            desk.until(desk.now + SPOKEN_MS);
            let moment = |desk: &mut Desk, now: u32| {
                if now == taken {
                    desk.shared.app().locks(true);
                    if desk.records() {
                        assert_eq!(others(desk), 0, "{taken} to {back}: {key}");
                    }
                }
                if now == back {
                    desk.shared.app().locks(false);
                }
            };
            moment(&mut desk, 0);
            desk.press(key);
            moment(&mut desk, 1);
            desk.release(key);
            moment(&mut desk, 2);
            if desk.records() {
                desk.escape();
            }
            desk.finish();
            moment(&mut desk, 3);
            desk.until(desk.now + 5_000);
            desk.shared.app().sync();
            if others(&desk) > 0 {
                stay.push(format!("{taken} to {back}: {key}"));
            }
            assert!(!desk.records());
        }
    }
    assert_eq!(stay, Vec::<String>::new());
}

/// Whatever ends the recording gives every key back at once: Escape, one that
/// drops it, a microphone that doesn't open, another profile in front after
/// it, changed settings.
#[test]
fn every_way_out_gives_all_the_keys_back() {
    each(|platform, library, name| {
        let (mut settings, off, records) = his(platform, library);
        let ends = add(state(records), "press", "other", state(off), &INSERTS);
        changed(&mut settings, platform, ends);
        type Way<'w> = (&'w str, &'w dyn Fn(&mut Desk));
        let ways: [Way; 5] = [
            ("Escape", &|desk| desk.escape()),
            ("its own key", &|desk| desk.tap(KEY)),
            ("another profile", &|desk| {
                desk.profile(Some(super::workflow_states::WORK));
                desk.escape();
            }),
            ("changed settings", &|desk| {
                desk.change(settings.clone());
                desk.escape();
            }),
            ("another key held on", &|desk| {
                desk.press("a");
                desk.finish();
                desk.until(desk.now + 5_000);
                desk.release("a");
            }),
        ];
        for (way, leave) in ways {
            let mut desk = Desk::new(&settings, platform, library).by_rules();
            desk.tap(INTO);
            let before = desk.keys();
            desk.tap(KEY);
            desk.until(desk.now + SPOKEN_MS);
            assert!(desk.keys().len() > before.len() + 100, "{name}, {way}");
            leave(&mut desk);
            desk.finish();
            assert!(!desk.records(), "{name}, {way}");
            let ids = |desk: &Desk| {
                let app = desk.shared.app();
                let all = app.registered.values().map(|one| one.id.clone());
                all.filter(|id| decide::is_binding_of_other(id)).count()
            };
            assert_eq!(ids(&desk), 0, "{name}, {way}: none stays taken");
        }
        // The microphone doesn't open: nothing is recorded, nothing is taken.
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        desk.tap(INTO);
        let before = desk.keys();
        desk.shared.app().opens = false;
        desk.tap(KEY);
        desk.until(desk.now + SPOKEN_MS);
        assert!(!desk.records(), "{name}");
        assert_eq!(desk.keys(), before, "{name}: the microphone is refused");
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
            let key = &*heard_as(key, platform, library);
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
        desk.until(desk.now + SPOKEN_MS);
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

/// The page warns of a recording no key ends; any other key is one that does.
#[test]
fn it_counts_as_a_key_that_ends_the_recording() {
    each(|platform, library, name| {
        let (mut settings, off, records) = his(platform, library);
        let warned = |settings: &AppSettings| {
            let view = view_by(settings, &Scope::Defaults, platform, false, true).unwrap();
            let mut without = view.without_end.iter();
            without.any(|one| view.diagram.states[one.state as usize].circle == records)
        };
        assert!(warned(&settings), "{name}: only dropped there");
        let ends = add(state(records), "press", "other", state(off), &INSERTS);
        changed(&mut settings, platform, ends);
        assert!(!warned(&settings), "{name}");
    });
}

/// No binding and no line of the log about the registrations says which key
/// somebody pressed.
#[test]
fn the_log_names_no_other_key() {
    let binding = |id: String, keys: &str| crate::settings::ShortcutBinding {
        id,
        name: String::new(),
        description: String::new(),
        default_binding: keys.to_string(),
        current_binding: keys.to_string(),
    };
    let pressed = binding(decide::binding_of_other(256), "b");
    let own = binding(decide::binding_in_state("w5"), KEY);
    assert_eq!(
        decide::for_the_log(&[pressed, own]),
        ["workflow_state:w5", "1 other keys"]
    );
    each(|platform, library, name| {
        let (mut settings, off, records) = his(platform, library);
        let ends = add(state(records), "press", "other", state(off), &INSERTS);
        changed(&mut settings, platform, ends);
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        desk.tap(INTO);
        desk.tap(KEY);
        let app = desk.shared.app();
        let taken = |key: &str| {
            let mut all = app.registered.values();
            all.find(|one| one.current_binding == key)
                .unwrap()
                .id
                .clone()
        };
        for key in ["return", "a", "keypad1"] {
            let id = taken(key);
            assert!(decide::is_binding_of_other(&id), "{name}: {id}");
            let number = id.rsplit(':').next().unwrap();
            assert!(number.parse::<u32>().is_ok(), "{name}: {id}");
        }
        drop(app);
        desk.until(desk.now + SPOKEN_MS);
        crate::log_capture::start();
        let before = crate::log_capture::mine().len();
        desk.tap("return");
        desk.finish();
        let lines = crate::log_capture::mine().split_off(before);
        let says = |line: &&String| line.contains("return") || line.contains("other:");
        assert_eq!(lines.iter().find(says), None, "{name}");
    });
}

/// Working out what is registered with the many keys, which is done anew at
/// each key; how long it takes is printed.
#[test]
fn the_many_keys_are_worked_out_once_each() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let (mut settings, off, records) = his(platform, library);
    let ends = add(state(records), "press", "other", state(off), &INSERTS);
    changed(&mut settings, platform, ends);
    let kept = super::workflow_states::app::workflow_for(false, &settings, platform, library);
    let evaluator = Evaluator::of(&kept.made.workflow);
    let place = Place {
        state: records,
        ..Place::rest()
    };
    let began = Instant::now();
    let now = KeysNow::at(&evaluator, &place, &[], platform);
    println!("{} keys, {:?}", now.keys().len(), began.elapsed());
    let names: BTreeSet<&String> = now.keys().iter().map(|key| &key.combo).collect();
    assert_eq!(names.len(), now.keys().len());
    assert!(names.len() > 150, "{}", names.len());
}

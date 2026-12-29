//! A box for any other key, as the page "Workflow" adds it (user, 2026-12-27:
//! while a recording runs, tapping any other key ends it and puts the text
//! in): which keys take it, with the registrations of the app, on every
//! system and with every library, and that nothing else changes. By the run
//! of the rules.

use std::collections::BTreeSet;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::workflow_proof::{library_name, system_name, LIBRARIES, SYSTEMS};
use super::workflow_states::{factory, Desk, Shared};
use super::{DecidedBy, TranscriptionCoordinator};
use crate::append_text::KeyPlatform;
use crate::key_lease::{Answer, KeyLease, Part, Way};
use crate::profile_layers::Scope;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::{AppSettings, KeyboardImplementation, ShortcutBinding};
use crate::workflow::any_other_key::{why_unheard, NOT_ON_LINUX, NOT_THROUGH_SYSTEM};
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

/// Somebody spoke; longer than a press right after the recording began may be
/// taken for a repeat (`QUIET_MS`).
pub(super) const SPOKEN_MS: u64 = 400;

/// Every system any other key is heard on, whichever this one is, with the
/// library that hears it; there is one.
pub(super) fn each(check: impl Fn(KeyPlatform, KeyboardImplementation, &str)) {
    let mut played = 0;
    for platform in SYSTEMS {
        for library in LIBRARIES {
            if why_unheard(platform, library).is_none() {
                let name = format!("{} with {}", system_name(platform), library_name(library));
                check(platform, library, &name);
                played += 1;
            }
        }
    }
    assert!(played > 0, "any other key is heard nowhere");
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

/// F3 and F11 are macOS's own (Mission Control, the desktop), with fn and
/// without; elsewhere they are keys like any other.
#[test]
fn mission_control_stays_the_systems() {
    each(|platform, library, name| {
        let (mut settings, off, records) = his(platform, library);
        let ends = add(state(records), "press", "other", state(off), &INSERTS);
        changed(&mut settings, platform, ends);
        for key in ["f3", "fn+f3", "shift+f11", "fn+f11"] {
            if platform != KeyPlatform::Macos && key.contains("fn+") {
                continue;
            }
            let mut desk = Desk::new(&settings, platform, library).by_rules();
            desk.tap(INTO);
            desk.tap(KEY);
            desk.tap(key);
            let is_the_systems = platform == KeyPlatform::Macos;
            assert_eq!(desk.records(), is_the_systems, "{name}: {key}");
            let reached = desk.reached();
            assert_eq!(
                reached == [key],
                is_the_systems,
                "{name}: {key}: {reached:?}"
            );
        }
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

/// However long the system waits before it repeats a key (macOS up to 1.8 s,
/// Windows 1 s), one held on from before the recording is no press; and where
/// that is read, any other one is from the first moment on.
#[test]
fn a_key_held_on_from_before_ends_nothing_however_late_it_repeats() {
    each(|platform, library, name| {
        let (mut settings, off, records) = his(platform, library);
        let ends = add(state(records), "press", "other", state(off), &INSERTS);
        changed(&mut settings, platform, ends);
        for repeats_after in [250, 500, 1_000, 1_800, 5_000] {
            let name = format!("{name}, after {repeats_after} ms");
            let mut desk = Desk::new(&settings, platform, library).by_rules();
            desk.tap(INTO);
            desk.press("a");
            desk.tap(KEY);
            desk.until(desk.now + repeats_after);
            for _ in 0..5 {
                desk.comes_again("a");
                assert!(desk.records(), "{name}: only held on");
                desk.until(desk.now + 90);
            }
            // Another one meanwhile is pressed.
            let mut beside = desk.clone();
            beside.tap("b");
            assert!(!beside.records(), "{name}: b is pressed");
            desk.release("a");
            assert!(desk.records(), "{name}");
            desk.tap("a");
            assert!(!desk.records(), "{name}: pressed anew");
            desk.finish();
            assert_eq!(desk.circle(), off, "{name}");
        }
    });
}

/// A press right after the recording began ends it, and so does one of a key
/// let go of since, though nobody heard that it was down or went up.
#[test]
fn a_press_counts_from_the_first_moment_on() {
    each(|platform, library, name| {
        let (mut settings, off, records) = his(platform, library);
        let ends = add(state(records), "press", "other", state(off), &INSERTS);
        changed(&mut settings, platform, ends);
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        desk.tap(INTO);
        desk.tap(KEY);
        assert!(desk.records(), "{name}");
        let mut held = Desk::new(&settings, platform, library).by_rules();
        desk.press_after(1, "a");
        assert!(!desk.records(), "{name}: at once");
        held.tap(INTO);
        held.press("a");
        held.tap(KEY);
        held.release("a");
        held.until(held.now + 60);
        assert!(held.records(), "{name}");
        held.press_after(1, "a");
        assert!(!held.records(), "{name}: let go of and pressed");
    });
}

/// Where nobody can say which keys are down (Wayland), a press right after the
/// recording began is taken for the repeat of one held on, and later ones
/// count.
#[test]
fn where_the_keys_cant_be_read_the_first_moment_is_left_out() {
    each(|platform, library, name| {
        let (mut settings, off, records) = his(platform, library);
        let ends = add(state(records), "press", "other", state(off), &INSERTS);
        changed(&mut settings, platform, ends);
        let desk = || {
            let mut desk = Desk::new(&settings, platform, library).by_rules();
            desk.shared.app().says_down = false;
            desk.tap(INTO);
            desk
        };
        let mut held = desk();
        held.press("a");
        held.tap(KEY);
        for _ in 0..30 {
            held.until(held.now + 90);
            held.comes_again("a");
            assert!(held.records(), "{name}: only held on");
        }
        for (after, ends) in [(100, false), (SPOKEN_MS, true)] {
            let mut desk = desk();
            desk.tap(KEY);
            desk.press_after(after, "a");
            assert_eq!(!desk.records(), ends, "{name}: {after}");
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

/// Where nothing is recorded nobody could type any more.
#[test]
fn where_nothing_is_recorded_it_is_turned_down() {
    each(|platform, library, name| {
        let settings = factory(platform, library);
        let ends = add(state(REST), "press", "other", state(REST), &[]);
        let code = refusal(&settings, &Scope::Defaults, &ends, platform);
        assert_eq!(code.as_deref(), Some("other-key-not-here:other"), "{name}");
    });
}

/// The way to a flow on its own thread; whoever else is asked answers.
struct ToTheFlow {
    flow: Arc<TranscriptionCoordinator>,
    told: Sender<&'static str>,
}

impl Way for ToTheFlow {
    fn ask(&self, part: Part, answer: Answer) {
        match part {
            Part::Flow => self.flow.ask(answer),
            Part::Registration | Part::Keyboard => answer(),
        }
    }
    fn let_go(&self, _keys: &[ShortcutBinding]) -> bool {
        self.told.send("let go").is_ok()
    }
    fn back(&self, _keys: Vec<ShortcutBinding>) {
        self.flow.keys_back();
        let _ = self.told.send("back");
    }
}

const PATIENCE: Duration = Duration::from_secs(20);

/// The user's recording on the flow's own thread and the real clock, its keys
/// looked after.
struct OnItsThread {
    app: Shared,
    flow: Arc<TranscriptionCoordinator>,
    /// What the keys came to.
    hears: Receiver<&'static str>,
}

impl OnItsThread {
    fn start() -> Self {
        let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
        let (mut settings, off, records) = his(platform, library);
        let ends = add(state(records), "press", "other", state(off), &INSERTS);
        changed(&mut settings, platform, ends);
        let desk = Desk::new(&settings, platform, library).by_rules();
        let flow = TranscriptionCoordinator::decided_by(DecidedBy::Rules, desk.shared.same());
        let flow = Arc::new(flow);
        let (told, hears) = channel();
        let way = ToTheFlow {
            flow: flow.clone(),
            told,
        };
        desk.shared.app().lease = Some(KeyLease::new(way));
        let app = desk.shared.same();
        let started = Self { app, flow, hears };
        // As the app tells it at its start.
        started.flow.workflow_changed();
        started.done();
        started.tap(INTO);
        started
    }

    /// Everything told before is done.
    fn done(&self) {
        let (says, said) = channel();
        self.flow.ask(Box::new(move || {
            let _ = says.send(());
        }));
        said.recv_timeout(PATIENCE).expect("the flow answers");
    }

    fn edge(&self, keys: &str, is_pressed: bool) {
        let binding = {
            let app = self.app.app();
            let mut all = app.registered.values();
            let one = all.find(|one| one.current_binding == keys).cloned();
            one.unwrap_or_else(|| panic!("{keys} is registered"))
        };
        let now = Instant::now();
        self.flow
            .send_input(&binding.id, keys, is_pressed, Duration::ZERO, now);
    }

    fn tap(&self, keys: &str) {
        self.edge(keys, true);
        self.done();
        std::thread::sleep(Duration::from_millis(60));
        self.edge(keys, false);
        self.done();
        std::thread::sleep(Duration::from_millis(60));
    }

    /// Whether it records, or no more, soon: what a release does comes only
    /// after its grace.
    fn comes_to(&self, records: bool) -> bool {
        let until = Instant::now() + PATIENCE;
        while self.app.app().recording != records && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        self.app.app().recording == records
    }

    fn others(&self) -> usize {
        let app = self.app.app();
        let ids = app.registered.keys();
        ids.filter(|id| decide::is_binding_of_other(id)).count()
    }

    fn stops(&self) -> usize {
        let app = self.app.app();
        let did = app.did.iter();
        did.filter(|did| did.starts_with("stop")).count()
    }
}

/// The flow's thread hangs in the middle of a recording: the keys are given
/// back while it does, and once it goes on so does the recording. What was
/// pressed before that, a key that ends it and Escape, isn't made up for;
/// from then on a press counts as ever.
#[test]
fn a_recording_whose_flow_hung_runs_on_and_ends_by_the_next_press() {
    let his = OnItsThread::start();
    his.tap(KEY);
    assert!(his.comes_to(true), "it records: {:?}", his.app.app().did);
    his.done();
    // Nothing of a busy computer is taken for the hang.
    while his.hears.recv_timeout(Duration::from_millis(500)).is_ok() {}
    let (goes_on, waits) = channel::<()>();
    his.flow.ask(Box::new(move || {
        let _ = waits.recv();
    }));
    his.edge("a", true);
    his.edge("a", false);
    his.flow.cancel_pressed("escape", Instant::now());
    assert_eq!(his.hears.recv_timeout(PATIENCE), Ok("let go"));
    goes_on.send(()).unwrap();
    assert_eq!(his.hears.recv_timeout(PATIENCE), Ok("let go"), "for good");
    assert_eq!(his.hears.recv_timeout(PATIENCE), Ok("back"));
    his.done();
    assert!(his.app.app().recording, "nothing of before ended it");
    his.tap("a");
    assert!(his.comes_to(false), "the next press does");
    assert_eq!(his.stops(), 1, "{:?}", his.app.app().did);
}

/// A microphone that takes three seconds to open is no hang: no other key is
/// taken from the app in front before it is open, so none is given back, and
/// then each counts.
#[test]
fn a_slow_microphone_is_no_hang() {
    let his = OnItsThread::start();
    his.app.app().opens_within = Duration::from_secs(3);
    his.tap(KEY);
    assert!(his.comes_to(true), "it records: {:?}", his.app.app().did);
    his.done();
    assert_eq!(his.app.app().others_as_it_opens, [0], "not while it opens");
    assert!(his.others() > 100, "{}", his.others());
    assert!(his.hears.try_recv().is_err(), "nothing was given back");
    his.tap("a");
    assert!(his.comes_to(false), "the first press ends it");
    assert_eq!(his.stops(), 1, "{:?}", his.app.app().did);
}

/// On every system any other key is taken only once the microphone is open;
/// the keys with a box of their own are as before. A key that went down while
/// it opened typed in the app in front, and its repeats end nothing.
#[test]
fn no_other_key_is_taken_before_the_microphone_is_open() {
    each(|platform, library, name| {
        let (mut settings, off, records) = his(platform, library);
        let ends = add(state(records), "press", "other", state(off), &INSERTS);
        changed(&mut settings, platform, ends);
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        desk.tap(INTO);
        for round in 1..=2 {
            desk.tap(KEY);
            assert!(desk.records(), "{name}");
            let app = desk.shared.app();
            assert_eq!(app.others_as_it_opens, vec![0; round], "{name}");
            let ids = app.registered.keys();
            let others = ids.filter(|id| decide::is_binding_of_other(id)).count();
            assert!(others > 100, "{name}: {others}");
            drop(app);
            desk.press_after(1, "a");
            assert!(!desk.records(), "{name}: and then it counts");
            desk.release("a");
            desk.finish();
        }
    });
}

/// Through the system's shortcuts and on Linux the keyboard could stay dead
/// (`any-other-key.json`): there no such box can be added, and one that is there
/// takes no key from the app in front, does nothing and says why.
#[test]
fn where_the_keyboard_could_stay_dead_it_takes_no_key_and_says_so() {
    use KeyPlatform::{Linux, Macos, Windows};
    use KeyboardImplementation::{HandyKeys, Tauri};
    let (system, linux) = (NOT_THROUGH_SYSTEM, NOT_ON_LINUX);
    for (platform, library, why) in [
        (Macos, HandyKeys, None),
        (Windows, HandyKeys, None),
        (Macos, Tauri, Some(system)),
        (Windows, Tauri, Some(system)),
        (Linux, HandyKeys, Some(linux)),
        (Linux, Tauri, Some(linux)),
    ] {
        let name = format!("{} with {}", system_name(platform), library_name(library));
        assert_eq!(why_unheard(platform, library), why, "{name}");
        let (mut settings, off, records) = his(platform, library);
        let ends = add(state(records), "press", "other", state(off), &INSERTS);
        let code = refusal(&settings, &Scope::Defaults, &ends, platform);
        assert_eq!(code, why.map(|why| format!("{why}:other")), "{name}");
        let page = editing(&settings, &Scope::Defaults, platform).unwrap();
        assert_eq!(page.others_unheard.as_deref(), why, "{name}");

        // Brought from another computer, or by an older version.
        let edit = serde_json::from_value(ends).unwrap();
        stored::edit_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform).unwrap();
        stored::settle(&mut settings, platform, None);
        let view = view_by(&settings, &Scope::Defaults, platform, false, true).unwrap();
        let hints = view.hints.iter().map(|hint| hint.code.as_str());
        let about: Vec<&str> = hints
            .filter(|code| code.contains("other-key") || code.contains("linux"))
            .collect();
        assert_eq!(about, why.into_iter().collect::<Vec<_>>(), "{name}");
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        desk.tap(INTO);
        desk.tap(KEY);
        if why.is_none() {
            assert!(desk.keys().len() > 100, "{name}");
            continue;
        }
        assert!(desk.keys().len() < 30, "{name}: {:?}", desk.keys());
        for key in OTHERS {
            desk.tap(key);
            assert_eq!(desk.reached(), [key], "{name}");
            assert!(desk.records(), "{name}: {key} does nothing");
        }
        // The rest of the workflow may be changed beside it.
        let beside = add(state(records), "press", "ctrl+f7", state(off), &INSERTS);
        changed(&mut settings, platform, beside);
    }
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
        settings.keyboard_implementation = KeyboardImplementation::Tauri;
        assert!(warned(&settings), "{name}: not where it isn't heard");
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

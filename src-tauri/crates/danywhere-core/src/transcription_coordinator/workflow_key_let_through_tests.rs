//! A transition that drops the recording and lets its own key through
//! ([`Action::PassKey`]). Where that key is a shortcut, the system or the
//! library took it from the app in front: it arrives only as DanyWhere sends it.
//! Played on every system with every keyboard library.

use super::workflow_states::{doing, edited, everywhere, exit, factory, Desk, REST_, THREE, TWO};
use crate::append_text::KeyPlatform;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::KeyboardImplementation;
use crate::workflow::edit::{Edit, Target};
use crate::workflow::{stored, Action, On, Step as WorkflowStep, OTHER_KEY, PRESSED_KEY};

/// Holds a recording that stays hidden until its hold time. Only macOS with
/// handy-keys has a shortcut begin one at rest without a modifier.
const HOLD: &str = "ctrl+f9";
/// Begins a recording that shows and runs on.
const STARTS: &str = "ctrl+f8";

const ENDS: [Action; 4] = [
    Action::StopRecording,
    Action::Recognize,
    Action::History,
    Action::Insert,
];

/// Whether the library holds [`HOLD`] back from the app in front.
fn held_back(platform: KeyPlatform, library: KeyboardImplementation) -> bool {
    platform == KeyPlatform::Macos && library == KeyboardImplementation::HandyKeys
}

/// `keys` drops the recording in `from` and then does `steps`.
fn drops(from: Target, keys: &str, steps: &[WorkflowStep]) -> Edit {
    let mut edit = exit(from, On::Press, keys, REST_);
    if let Edit::AddExit { steps: does, .. } = &mut edit {
        does.push(WorkflowStep::of(Action::DiscardRecording));
        does.extend_from_slice(steps);
    }
    edit
}

fn passes(keys: &str) -> WorkflowStep {
    WorkflowStep::with_key(Action::PassKey, keys)
}

fn sends(keys: &str) -> WorkflowStep {
    WorkflowStep::with_key(Action::SendKey, keys)
}

/// A desk on every system with every library that hears keys, whose workflow has
/// [`HOLD`], [`STARTS`] and what `also` draws, as the page stores it: with a
/// state that waits for what is still down. [`HOLD`] let go of early only drops
/// the recording, so whatever arrives is another key's doing. `check` gets
/// whether the library holds [`HOLD`] back, and the name of both.
fn at_each(also: impl Fn() -> Vec<Edit>, check: impl Fn(Desk, bool, &str)) {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let dropped = [Action::DiscardRecording];
        let shows = [Action::RevealRecording];
        let starts = [Action::StartRecording];
        let mut boxes = vec![
            doing(exit(REST_, On::Press, HOLD, TWO), &[Action::StartSecret]),
            doing(exit(TWO, On::Time, HOLD, THREE), &shows),
            doing(exit(TWO, On::Release, HOLD, REST_), &dropped),
            doing(exit(THREE, On::Release, HOLD, REST_), &ENDS),
            doing(exit(REST_, On::Press, STARTS, THREE), &starts),
            doing(exit(THREE, On::Press, "ctrl+f7", REST_), &ENDS),
        ];
        boxes.extend(also());
        let settings = factory(platform, library);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, boxes, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tells_passes = true;
        check(desk, held_back(platform, library), name);
    });
}

/// [`HOLD`] and then `keys`, which drops the recording that is hidden still, go
/// down and up again. Only where the library holds the first one back does it
/// drop anything: there the keys of `sent` are sent, each once and in their order,
/// after the library handed on the one it held back, whatever is drawn
/// (`pass_key`). Elsewhere the recording shows at once and no other key drops it,
/// so that key is no shortcut and arrives by itself.
fn plays(desk: &mut Desk, keys: &str, is_held_back: bool, sent: &[&str], what: &str) {
    desk.press(HOLD);
    assert_eq!(desk.hears(keys).is_some(), is_held_back, "{what}");
    desk.press(keys);
    if is_held_back {
        let did = ["start_secret", "discard_recording", "pass_key"].map(str::to_string);
        let sent = sent.iter().map(|keys| now(keys));
        let did: Vec<String> = did.into_iter().chain(sent).collect();
        assert_eq!(desk.did(), did, "{what}");
        assert_eq!(desk.reached(), [HOLD], "{what}");
    } else {
        assert_eq!(desk.did(), ["start_recording"], "{what}");
        assert_eq!(desk.reached(), [keys], "{what}");
    }
    desk.release(keys);
    desk.release(HOLD);
    desk.until(desk.now + 3_000);
    let later = desk.did();
    assert!(!later.iter().any(|did| did.starts_with("keys")), "{what}");
    assert_eq!(desk.reached(), Vec::<String>::new(), "{what}");
}

fn now(keys: &str) -> String {
    format!("keys now {:?}", [keys])
}

/// One key, and each of two that do the same.
const OWN: [&[&str]; 3] = [&["g"], &["j", "k"], &["shift+g", "ctrl+shift+j"]];

#[test]
fn the_key_of_the_transition_arrives_once() {
    for drawn in OWN {
        let through = |keys: &&str| drops(TWO, keys, &[passes(keys)]);
        let also = || drawn.iter().map(through).collect();
        at_each(also, |mut desk, is_held_back, name| {
            for keys in drawn.iter().chain(drawn) {
                let what = format!("{name}: {keys}");
                plays(&mut desk, keys, is_held_back, &[keys], &what);
            }
        });
    }
}

/// The key held back goes first: the library lets it out before it tells of the
/// other one, which is sent after that.
#[test]
fn both_keys_arrive_in_their_order() {
    for drawn in OWN {
        let both = |keys: &&str| drops(TWO, keys, &[passes(HOLD), passes(keys)]);
        let also = || drawn.iter().map(both).collect();
        at_each(also, |mut desk, is_held_back, name| {
            for keys in drawn {
                let what = format!("{name}: {keys}");
                plays(&mut desk, keys, is_held_back, &[keys], &what);
            }
        });
    }
}

/// Whoever draws both, lets the key through and presses the key pressed, means
/// one key. Without either it stays with DanyWhere.
#[test]
fn a_key_let_through_and_pressed_besides_arrives_once() {
    let sent: [(Vec<WorkflowStep>, &[&str]); 5] = [
        (vec![passes("g"), sends(PRESSED_KEY)], &["g"]),
        (vec![sends(PRESSED_KEY)], &["g"]),
        (vec![passes("g"), sends("return")], &["g", "return"]),
        (vec![passes(HOLD)], &[]),
        (vec![], &[]),
    ];
    for (steps, sent) in sent {
        let also = || vec![drops(TWO, "g", &steps)];
        at_each(also, |mut desk, is_held_back, name| {
            let what = format!("{name}: {steps:?}");
            plays(&mut desk, "g", is_held_back, sent, &what);
        });
    }
}

/// It belongs to what was dropped, so it waits for no text of a recording that
/// begins with the same press.
#[test]
fn a_key_let_through_waits_for_no_recording_that_begins_with_it() {
    let also = || {
        let starts = WorkflowStep::of(Action::StartRecording);
        let mut anew = drops(TWO, "g", &[passes("g"), starts]);
        if let Edit::AddExit { to, .. } = &mut anew {
            *to = THREE;
        }
        vec![anew]
    };
    at_each(also, |mut desk, is_held_back, name| {
        desk.press(HOLD);
        desk.did();
        desk.press("g");
        let sent = now("g");
        let did: &[&str] = match is_held_back {
            true => &["discard_recording", "pass_key", &sent, "start_recording"],
            false => &[],
        };
        assert_eq!(desk.did(), did, "{name}");
    });
}

/// A key no shortcut is on reaches the app in front by itself, so nothing sends
/// it, whatever is drawn.
#[test]
fn any_other_key_is_not_sent_besides() {
    for steps in [
        vec![passes(OTHER_KEY)],
        vec![passes(HOLD), passes(OTHER_KEY)],
        vec![passes(OTHER_KEY), sends(PRESSED_KEY)],
        vec![],
    ] {
        let also = || vec![drops(TWO, OTHER_KEY, &steps)];
        at_each(also, |mut desk, is_held_back, name| {
            let what = format!("{name}: {steps:?}");
            desk.press(HOLD);
            desk.tap("g");
            desk.release(HOLD);
            desk.until(desk.now + 3_000);
            let did = desk.did();
            assert!(!did.iter().any(|did| did.starts_with("keys")), "{what}");
            let before: &[&str] = if is_held_back { &[HOLD, "g"] } else { &["g"] };
            assert_eq!(desk.reached(), before, "{what}");
        });
    }
}

/// A recording that shows holds nothing back: the key that drops it arrives, and
/// nothing else does, be it the one that began it or another.
#[test]
fn a_key_that_drops_a_recording_that_shows_arrives_too() {
    for drawn in [&[STARTS][..], &["g"], &["j", "k"]] {
        let through = |keys: &&str| drops(THREE, keys, &[passes(keys)]);
        let also = || drawn.iter().map(through).collect();
        at_each(also, |mut desk, _, name| {
            for keys in drawn {
                let what = format!("{name}: {keys}");
                if name.starts_with("linux") {
                    // Linux registers no key of a recording but those of the lists.
                    assert!(desk.hears(STARTS).is_none(), "{what}");
                    continue;
                }
                desk.tap(STARTS);
                desk.until(desk.now + 1_000);
                assert_eq!(desk.did(), ["start_recording"], "{what}");
                assert!(desk.hears(keys).is_some(), "{what}");
                desk.tap(keys);
                desk.until(desk.now + 1_000);
                assert_eq!(desk.did(), ["discard_recording", &now(keys)], "{what}");
                assert_eq!(desk.reached(), Vec::<String>::new(), "{what}");
            }
        });
    }
}

/// The workflow the lists make lets a key through that the library hands on, its
/// own release's or one pressed besides: each arrives once, and none is sent.
#[test]
fn a_hold_shortcut_of_the_lists_is_handed_on_by_the_library_alone() {
    everywhere(|platform, library, name| {
        if !held_back(platform, library) {
            return;
        }
        let mut settings = factory(platform, library);
        settings.hold_keys[0].shortcut = HOLD.to_string();
        settings.default_values = Some(ProfileValues::from_settings(&settings));
        stored::settle(&mut settings, platform, None);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(HOLD);
        desk.until(desk.now + 1_000);
        assert_eq!(desk.reached(), [HOLD], "{name}");
        desk.press(HOLD);
        desk.tap("b");
        desk.release(HOLD);
        desk.until(desk.now + 1_000);
        assert_eq!(desk.reached(), [HOLD, "b"], "{name}");
        let did = ["start_secret", "discard_recording"];
        assert_eq!(desk.did(), [did, did].concat(), "{name}");
    });
}

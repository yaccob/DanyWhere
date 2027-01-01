//! "Append the key pressed" where that combination can't be sent on this
//! computer: no other key goes out in its place, and the dictation's text goes in
//! all the same. A Return in place of Option+Return could send a message.
//!
//! What can't be sent goes by the session the tests run in: under Wayland every
//! key but the five named ones (`WAYLAND_DISPLAY=<any> cargo test …`), elsewhere
//! on Linux and on Windows only what has no key there, such as Fn. On macOS each
//! of [`PRESSED`] can be sent.

use super::workflow_states::{
    doing, drawn_on_the_page, everywhere, exit, factory, Desk, REST_, SWITCH, THREE, TWO,
};
use crate::append_text::{for_value, AppendKey, KeyPlatform};
use crate::end_run::{key_of, plan_after, Goes};
use crate::own_keys::combination_of;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::KeyboardImplementation;
use crate::workflow::edit::{Edit, Target};
use crate::workflow::orders::KeptKeys;
use crate::workflow::{Action, On, Step as WorkflowStep, OTHER_KEY, PRESSED_KEY};

/// The combinations pressed, each on the main key the release is drawn for.
const PRESSED: [&str; 4] = ["return", "shift+return", "option+return", "fn+return"];
/// The state one of them is down in.
const DOWN: Target = Target::New(3);
const ENDING: [Action; 4] = [
    Action::StopRecording,
    Action::Recognize,
    Action::History,
    Action::Insert,
];

fn on_any(edit: Edit, keys: &[&str]) -> [Edit; 2] {
    let keys = keys.iter().map(|keys| keys.to_string()).collect();
    [edit, Edit::SetKeys { exit: None, keys }]
}

/// `edit`, after its steps `does`, presses its key.
fn sending(edit: Edit, does: &[Action]) -> Edit {
    let mut edit = doing(edit, does);
    if let Edit::AddExit { steps, .. } = &mut edit {
        steps.push(WorkflowStep::with_key(Action::SendKey, PRESSED_KEY));
    }
    edit
}

/// [`SWITCH`] leads to the state [`TWO`] and back.
fn switches() -> Vec<Edit> {
    let [on, off] = [10, 11].map(Target::New);
    vec![
        exit(REST_, On::Press, SWITCH, on),
        exit(on, On::Release, SWITCH, TWO),
        exit(TWO, On::Press, SWITCH, off),
        exit(off, On::Release, SWITCH, REST_),
    ]
}

/// F8 begins a dictation in the state [`switches`] leads to, and during it any of
/// [`PRESSED`] leads into the state [`DOWN`], which `ways` lead out of.
fn during_a_recording(ways: impl IntoIterator<Item = Edit>) -> Vec<Edit> {
    let begins = Target::New(12);
    let start = exit(TWO, On::Press, "f8", begins);
    let mut edits = switches();
    edits.extend([
        doing(start, &[Action::StartRecording]),
        exit(begins, On::Release, "f8", THREE),
    ]);
    edits.extend(on_any(exit(THREE, On::Press, PRESSED[0], DOWN), &PRESSED));
    edits.extend(ways);
    edits
}

/// Plays each of [`PRESSED`] that is heard with `edits` drawn beside the
/// factory's workflow, on every system with every library.
fn each_pressed(edits: impl Fn() -> Vec<Edit>, play: impl Fn(Desk, &str, &str)) {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let factory = factory(platform, library);
        let settings = drawn_on_the_page(&factory, DEFAULT_PROFILE_ID, edits(), platform);
        for keys in PRESSED {
            let mut desk = Desk::new(&settings, platform, library);
            desk.tap(SWITCH);
            play(desk, keys, &format!("{name}, {keys}"));
        }
    });
}

/// The keys that follow the text of the one dictation that ended at `desk`: those
/// kept during it, then the one of an end that presses its own.
fn followed(desk: &mut Desk, name: &str) -> Vec<AppendKey> {
    let kept = desk.shared.app().kept.pop().unwrap_or_default();
    let ended = desk.shared.app().ended_with.clone();
    let [ended] = &ended[..] else {
        panic!("{name}: ended by {ended:?}")
    };
    let mut steps: Vec<WorkflowStep> = ENDING.map(WorkflowStep::of).to_vec();
    if ended != "f8" {
        steps.push(WorkflowStep::with_key(Action::SendKey, PRESSED_KEY));
    }
    let plan = plan_after(&steps, key_of(ended), &kept.untimed()).expect(name);
    let part = plan.one_part().expect("the text with its keys");
    assert_eq!(part.text, Some(Goes::Insert), "{name}: the text goes in");
    going_out(&part.keys)
}

/// Those of `keys` that go out on this computer.
fn going_out(keys: &[AppendKey]) -> Vec<AppendKey> {
    let sent = keys.iter().filter_map(|key| {
        let keys = combination_of(*key).to_handy_string_for(true);
        key_of(&keys)
    });
    sent.collect()
}

/// What may follow where `keys` were pressed: they, or nothing.
fn they_or_nothing(keys: &str) -> Vec<AppendKey> {
    key_of(keys).into_iter().collect()
}

/// Whether `keys` are registered now, which with Fn they aren't everywhere.
fn is_heard(desk: &Desk, keys: &str, name: &str) -> bool {
    let is_heard = desk.hears(keys).is_some();
    assert!(is_heard || keys.starts_with("fn"), "{name}");
    is_heard
}

/// Whether [`is_heard`], or this is Linux, where a key is registered only where its
/// press does something itself or its release ends a recording (`registration`).
fn is_heard_but_on_linux(desk: &Desk, keys: &str, name: &str) -> bool {
    match name.starts_with("linux") {
        true => desk.hears(keys).is_some(),
        false => is_heard(desk, keys, name),
    }
}

/// The keys that follow the text of a dictation ended by `keys` going down and,
/// long after, up again; none where they aren't heard.
fn ends_by(desk: &mut Desk, keys: &str, name: &str) -> Option<Vec<AppendKey>> {
    desk.tap("f8");
    assert!(desk.records(), "{name}: begun");
    desk.until(desk.now + 1_000);
    if !is_heard(desk, keys, name) {
        return None;
    }
    desk.press(keys);
    desk.until(desk.now + 1_000);
    desk.release(keys);
    desk.until(desk.now + 1_000);
    assert!(!desk.records(), "{name}: ended");
    desk.finish();
    Some(followed(desk, name))
}

/// One release drawn on the main key alone serves each of them.
#[test]
fn no_other_key_follows_the_text_where_the_release_is_drawn_for_return() {
    let edits = || {
        let up = exit(DOWN, On::Release, "return", TWO);
        during_a_recording([sending(up, &ENDING)])
    };
    each_pressed(edits, |mut desk, keys, name| {
        if let Some(followed) = ends_by(&mut desk, keys, name) {
            assert_eq!(followed, they_or_nothing(keys), "{name}");
        }
    });
}

/// The release names each of them; the one that can't be sent doesn't run, and
/// another one's is taken for it.
#[test]
fn no_other_key_follows_the_text_where_the_release_is_drawn_for_each() {
    let edits = || {
        let up = sending(exit(DOWN, On::Release, PRESSED[0], TWO), &ENDING);
        during_a_recording(on_any(up, &PRESSED))
    };
    each_pressed(edits, |mut desk, keys, name| {
        if let Some(followed) = ends_by(&mut desk, keys, name) {
            assert_eq!(followed, they_or_nothing(keys), "{name}");
        }
    });
}

/// The same where the hold time ends it, not the release.
#[test]
fn no_other_key_follows_the_text_where_the_hold_time_ends_it() {
    let edits = || {
        let over = Target::New(4);
        during_a_recording([
            sending(exit(DOWN, On::Time, "return", over), &ENDING),
            exit(over, On::Release, "return", TWO),
            // Without an end of its own the key isn't heard on Linux.
            doing(exit(DOWN, On::Release, "return", TWO), &ENDING),
        ])
    };
    each_pressed(edits, |mut desk, keys, name| {
        if let Some(followed) = ends_by(&mut desk, keys, name) {
            assert_eq!(followed, they_or_nothing(keys), "{name}");
        }
    });
}

/// The recording goes on, and the key would go in with its text at the end.
#[test]
fn no_other_key_is_kept_for_the_text_during_a_recording() {
    let edits = || {
        let up = exit(DOWN, On::Release, "return", THREE);
        during_a_recording([
            sending(up, &[]),
            doing(exit(THREE, On::Press, "f8", TWO), &ENDING),
        ])
    };
    each_pressed(edits, |mut desk, keys, name| {
        desk.tap("f8");
        if !is_heard_but_on_linux(&desk, keys, name) {
            return;
        }
        desk.tap(keys);
        assert!(desk.records(), "{name}: goes on");
        desk.tap("f8");
        assert!(!desk.records(), "{name}: ended");
        assert_eq!(followed(&mut desk, name), they_or_nothing(keys), "{name}");
    });
}

/// Nothing is recorded, so the key would go out at once.
#[test]
fn no_other_key_goes_out_where_nothing_is_recorded() {
    let edits = || {
        let mut edits = switches();
        edits.extend(on_any(exit(TWO, On::Press, PRESSED[0], DOWN), &PRESSED));
        edits.push(sending(exit(DOWN, On::Release, "return", TWO), &[]));
        edits
    };
    each_pressed(edits, |mut desk, keys, name| {
        desk.did();
        if !is_heard_but_on_linux(&desk, keys, name) {
            return;
        }
        desk.tap(keys);
        let did = desk.did().into_iter();
        let sent: Vec<String> = did.filter(|did| did.starts_with("keys now")).collect();
        let own = format!("keys now {:?}", [keys]);
        // That it wasn't sent may be told from its name; another key's never.
        match key_of(keys) {
            Some(_) => assert_eq!(sent, [own], "{name}"),
            None => assert!(sent.iter().all(|sent| *sent == own), "{name}: {sent:?}"),
        }
    });
}

/// A key kept during the recording that can't be sent takes nothing of the text
/// away, nor another key's place.
#[test]
fn the_text_goes_in_without_a_kept_key_that_cant_be_sent() {
    let steps = ENDING.map(WorkflowStep::of);
    for keys in PRESSED {
        let kept = KeptKeys {
            keys: vec![(Some(keys.to_string()), None)],
            ..KeptKeys::default()
        };
        let plan = plan_after(&steps, None, &kept);
        let plan = plan.unwrap_or_else(|refused| panic!("{keys}: no text goes in, {refused}"));
        let part = plan.one_part().expect("the text with its keys");
        assert_eq!(part.text, Some(Goes::Insert), "{keys}");
        assert_eq!(going_out(&part.keys), they_or_nothing(keys), "{keys}");
    }
}

/// Sending stops at it, in whichever part the others would follow: so its notice
/// comes once for a dictation, and no key that goes out later ends it.
#[test]
fn no_key_follows_one_that_cant_be_sent_in_any_part() {
    // Modifiers alone go out on no system.
    let cant = "option";
    let at = Some(std::time::Instant::now());
    let kept = |keys: &[&str]| KeptKeys {
        keys: keys.iter().map(|key| (Some(key.to_string()), at)).collect(),
        since: at,
        until: at,
    };
    let keys_in = |kept: &KeptKeys, steps: &[WorkflowStep]| {
        let plan = plan_after(steps, key_of("enter"), kept).expect("the text goes in");
        assert!(plan.inserts());
        assert_eq!(plan.text_with("said"), "said.");
        let parts = plan.parts.iter().map(|part| {
            // What is sent is read from the part's value.
            let value = part.value(KeyPlatform::current());
            assert_eq!(for_value(&value).keys, part.keys);
            part.keys.len()
        });
        parts.collect::<Vec<_>>()
    };
    let mut steps = ENDING.map(WorkflowStep::of).to_vec();
    steps.push(WorkflowStep::with_key(Action::SendKey, PRESSED_KEY));
    steps.push(WorkflowStep {
        text: Some(".".to_string()),
        ..WorkflowStep::of(Action::TypeText)
    });
    steps.push(WorkflowStep::with_key(Action::SendKey, "tab"));
    // Each kept key waits for what was typed before it, in a part of its own.
    assert_eq!(keys_in(&kept(&["tab", "tab"]), &steps), [0, 1, 2, 1]);
    assert_eq!(keys_in(&kept(&["tab", cant]), &steps), [0, 1, 1, 0]);
    assert_eq!(keys_in(&kept(&[cant, cant]), &steps), [0, 1, 0]);
}

/// A shortcut pressed at any other key, which that presses, is the same key as at
/// any other exit: where it can't be sent, the one of the end doesn't follow it,
/// and it stays the one that is told of.
#[test]
fn no_key_follows_one_pressed_at_any_other_key_that_cant_be_sent() {
    // A key held records, so that the shortcuts of where it was pressed stay.
    const HOLD: &str = "alt+space";
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        // Under Wayland neither can be sent, elsewhere the one with Fn by
        // nobody but a Mac.
        for keys in ["alt+f5", "ctrl+fn+f5"] {
            let what = format!("{name}, {keys}");
            let mut boxes = switches();
            // A shortcut of its own, which records there.
            let records = Target::New(12);
            boxes.extend([
                doing(
                    exit(TWO, On::Press, keys, records),
                    &[Action::StartRecording],
                ),
                doing(exit(records, On::Release, keys, TWO), &ENDING),
                doing(exit(TWO, On::Press, HOLD, THREE), &[Action::StartRecording]),
                doing(exit(THREE, On::Release, HOLD, TWO), &ENDING),
                sending(exit(THREE, On::Press, OTHER_KEY, THREE), &[]),
                sending(exit(THREE, On::Press, "return", TWO), &ENDING),
            ]);
            let settings = factory(platform, library);
            let settings = drawn_on_the_page(&settings, DEFAULT_PROFILE_ID, boxes, platform);
            let mut desk = Desk::new(&settings, platform, library);
            desk.tap(SWITCH);
            desk.press(HOLD);
            desk.until(desk.now + 1_000);
            assert!(desk.records(), "{what}: begun");
            // Not every library and system hears a key with Fn.
            if desk.hears(keys).is_none() {
                assert!(keys.contains("fn"), "{what}");
                continue;
            }
            desk.tap(keys);
            desk.tap("return");
            desk.release(HOLD);
            desk.until(desk.now + 1_000);
            assert!(!desk.records(), "{what}: ended");
            desk.finish();
            let kept = desk.shared.app().kept.pop().expect(&what);
            assert_eq!(desk.shared.app().ended_with, ["return"], "{what}");
            let mut steps = ENDING.map(WorkflowStep::of).to_vec();
            steps.push(WorkflowStep::with_key(Action::SendKey, PRESSED_KEY));
            let plan = plan_after(&steps, key_of("return"), &kept.untimed()).expect(&what);
            let part = plan.one_part().expect("the text with its keys");
            assert_eq!(part.text, Some(Goes::Insert), "{what}: the text goes in");
            // The first that can't be sent is left in, for `own_keys` to tell of.
            let follow = match key_of(keys) {
                Some(key) => vec![key, AppendKey::Enter],
                None => vec![AppendKey::named(keys).expect(&what)],
            };
            assert_eq!(part.keys, follow, "{what}");
        }
    });
}

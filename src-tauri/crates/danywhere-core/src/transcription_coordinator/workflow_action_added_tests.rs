//! An action given to a box that only led on, as the page "Workflow" does it
//! (user, 2026-12-28), with the changes it hands over: a key let go of in a
//! state without a recording starts one from then on, a key of the state it
//! leads to ends it, and nothing begins or runs on by itself. And one a box has
//! that goes, or applies as the key goes up in the place of down (user,
//! 2026-12-27). By the run of the rules, on every system.

use serde_json::{json, Value};

use super::workflow_states::{everywhere, factory, Desk};
use crate::append_text::KeyPlatform;
use crate::profile_layers::Scope;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::page::{edit, editing, refusal, EditableExit};
use crate::workflow::{stored, REST};

/// The key into the state "Off", in the place of the user's ⌥ Space, which
/// starts a dictation in the factory's workflow.
const INTO: &str = "ctrl+f9";
/// The key pressed and let go of there.
const KEY: &str = "ctrl+f8";

fn exits(settings: &AppSettings, platform: KeyPlatform) -> Vec<EditableExit> {
    editing(settings, &Scope::Defaults, platform).unwrap().exits
}

/// The exit out of `from` on `on` of `keys`.
fn exit(
    settings: &AppSettings,
    platform: KeyPlatform,
    from: u32,
    on: &str,
    keys: &str,
) -> EditableExit {
    exits(settings, platform)
        .into_iter()
        .find(|exit| exit.from == from && exit.on == on && exit.keys.as_deref() == Some(keys))
        .unwrap_or_else(|| panic!("an exit out of {from} on {on} of {keys}"))
}

fn changed(settings: &mut AppSettings, platform: KeyPlatform, change: Value) -> Value {
    let done = edit(settings, &Scope::Defaults, &change, platform)
        .unwrap_or_else(|code| panic!("{change}: refused with {code}"));
    stored::settle(settings, platform, None);
    done.undo.expect("something changed")
}

fn add(from: Value, on: &str, keys: &str, to: Value, steps: Value) -> Value {
    json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
            "steps": steps, "like": null })
}

/// The factory's workflow with the user's branch: [`INTO`] into "Off" and
/// back, there [`KEY`] down, and let go of into a state nothing leads out of.
/// With it the states "Off" and the one [`KEY`] is down in.
fn his(platform: KeyPlatform, library: KeyboardImplementation) -> (AppSettings, u32, u32) {
    let mut settings = factory(platform, library);
    let state = |nr: u32| json!({ "circle": nr });
    let new = |nr: u32| json!({ "new": nr });
    changed(
        &mut settings,
        platform,
        json!({ "op": "several", "edits": [
            add(state(REST), "press", INTO, new(1), json!([])),
            add(new(1), "release", INTO, new(0), json!([])),
            add(new(0), "press", INTO, new(2), json!([])),
            add(new(2), "release", INTO, state(REST), json!([])),
            { "op": "set_circle_name", "circle": new(0), "name": "Off" },
        ] }),
    );
    let down = exit(&settings, platform, REST, "press", INTO).to;
    let off = exit(&settings, platform, down, "release", INTO).to;
    changed(
        &mut settings,
        platform,
        add(state(off), "press", KEY, new(0), json!([])),
    );
    let held = exit(&settings, platform, off, "press", KEY).to;
    // The page adds a state only with a way out, which the person then takes
    // away.
    changed(
        &mut settings,
        platform,
        json!({ "op": "several", "edits": [
            add(state(held), "release", KEY, new(0), json!([])),
            add(new(0), "press", KEY, new(1), json!([])),
            add(new(1), "release", KEY, state(REST), json!([])),
        ] }),
    );
    let last = exit(&settings, platform, held, "release", KEY).to;
    let out = exit(&settings, platform, last, "press", KEY).id;
    changed(
        &mut settings,
        platform,
        json!({ "op": "remove_exit", "exit": out }),
    );
    (settings, off, held)
}

fn of_the_box(exit: &EditableExit, steps: Value) -> Value {
    json!({ "op": "set_steps_of_end", "exit": exit.id, "steps": steps })
}

#[test]
fn letting_go_starts_the_recording_and_a_key_added_there_ends_it() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let (mut settings, off, held) = his(platform, library);
        let gone = exit(&settings, platform, held, "release", KEY);
        // Without the action nothing begins.
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        desk.tap(INTO);
        desk.tap(KEY);
        assert!(!desk.records(), "{name}: nothing begins by itself");

        let start = of_the_box(&gone, json!([{ "do": "start_recording" }]));
        assert_eq!(
            refusal(&settings, &Scope::Defaults, &start, platform),
            None,
            "{name}: the state it leads to fits"
        );
        changed(&mut settings, platform, start);
        let now = exit(&settings, platform, held, "release", KEY);
        assert_eq!(now.to, gone.to, "{name}: the state it leads to stays");
        changed(
            &mut settings,
            platform,
            json!({ "op": "several", "edits": [
                add(json!({ "circle": now.to }), "press", KEY, json!({ "new": 1 }), json!([
                    { "do": "stop_recording" }, { "do": "recognize" }, { "do": "history" },
                    { "do": "insert" },
                ])),
                add(json!({ "new": 1 }), "release", KEY, json!({ "circle": off }), json!([])),
            ] }),
        );

        let mut desk = Desk::new(&settings, platform, library).by_rules();
        desk.tap(INTO);
        assert_eq!(desk.circle(), off, "{name}");
        desk.did();
        desk.press(KEY);
        assert!(!desk.records(), "{name}: not while the key is down");
        desk.release(KEY);
        assert!(
            desk.records(),
            "{name}: letting go starts it: {:?}",
            desk.did()
        );
        // While it records the state told is the one a cancel leads back to.
        assert_eq!(desk.circle(), off, "{name}");
        desk.tap(KEY);
        assert!(!desk.records(), "{name}: the key ends it: {:?}", desk.did());
        desk.finish();
        assert_eq!(desk.circle(), off, "{name}: and leads back");
        desk.tap(INTO);
        assert_eq!(desk.circle(), REST, "{name}");
        assert!(!desk.records(), "{name}");
    });
}

/// Into a state another way reaches without a recording it isn't taken, and
/// nothing changes; with a new state it is, in one change that one undo takes
/// back.
#[test]
fn where_the_state_does_not_fit_it_is_taken_with_a_new_one() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let (mut settings, off, held) = his(platform, library);
        let gone = exit(&settings, platform, held, "release", KEY);
        changed(
            &mut settings,
            platform,
            json!({ "op": "set_target", "exit": gone.id, "to": { "circle": off } }),
        );
        let gone = exit(&settings, platform, held, "release", KEY);
        let start = of_the_box(&gone, json!([{ "do": "start_recording" }]));
        let refused = refusal(&settings, &Scope::Defaults, &start, platform);
        assert!(
            refused
                .as_deref()
                .is_some_and(|code| code.starts_with("breaks:")),
            "{name}: {refused:?}"
        );
        let before = settings.clone();
        let undo = changed(
            &mut settings,
            platform,
            json!({ "op": "several", "edits": [
                start,
                { "op": "set_target", "exit": gone.id, "to": { "new": 0 } },
                add(json!({ "new": 0 }), "press", KEY, json!({ "new": 2 }), json!([
                    { "do": "stop_recording" }, { "do": "recognize" }, { "do": "history" },
                    { "do": "insert" },
                ])),
                add(json!({ "new": 2 }), "release", KEY, json!({ "circle": off }), json!([])),
            ] }),
        );
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        desk.tap(INTO);
        desk.tap(KEY);
        assert!(desk.records(), "{name}");
        desk.tap(KEY);
        assert!(!desk.records(), "{name}");
        desk.finish();
        assert_eq!(desk.circle(), off, "{name}");
        changed(&mut settings, platform, undo);
        assert_eq!(
            serde_json::to_value(exits(&settings, platform)).unwrap(),
            serde_json::to_value(exits(&before, platform)).unwrap(),
            "{name}: one undo takes it back"
        );
    });
}

/// An action at the hold time: a spoken instruction begins there from a state
/// without a recording, and in a recording that shows it goes on with one,
/// once the key is held that long and not before.
#[test]
fn at_the_hold_time_an_instruction_begins_or_goes_on() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let spoken = json!([
            { "do": "stop_recording" }, { "do": "recognize" },
            { "do": "post_process_with_instruction" }, { "do": "history" }, { "do": "insert" },
        ]);
        let state = |nr: u32| json!({ "circle": nr });
        let new = |nr: u32| json!({ "new": nr });
        let held = |from: Value, back: Value| {
            json!({ "op": "several", "edits": [
                add(from, "press", KEY, new(0), json!([])),
                add(new(0), "release", KEY, back, json!([])),
                add(new(0), "time", KEY, new(1), json!([])),
                add(new(1), "release", KEY, new(2), json!([])),
                add(new(2), "press", KEY, new(3), json!([])),
                add(new(3), "release", KEY, state(REST), json!([])),
            ] })
        };
        let mut settings = factory(platform, library);
        changed(&mut settings, platform, held(state(REST), state(REST)));
        let down = exit(&settings, platform, REST, "press", KEY).to;
        let time = exit(&settings, platform, down, "time", KEY);
        // What the page hands over where the state after it doesn't fit.
        changed(
            &mut settings,
            platform,
            json!({ "op": "several", "edits": [
                of_the_box(&time, json!([{ "do": "start_instruction" }])),
                { "op": "set_target", "exit": time.id, "to": new(0) },
                add(new(0), "release", KEY, state(REST), spoken.clone()),
            ] }),
        );
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        desk.tap(KEY);
        assert!(!desk.records(), "{name}: a tap begins nothing");
        desk.did();
        desk.press(KEY);
        assert!(!desk.records(), "{name}: not before the hold time");
        desk.until(desk.now + 2_000);
        let did = desk.did();
        assert!(desk.records(), "{name}: held it begins: {did:?}");
        desk.release(KEY);
        assert!(
            !desk.records(),
            "{name}: let go of it ends: {:?}",
            desk.did()
        );
        desk.finish();
        assert_eq!(desk.circle(), REST, "{name}");
    });
}

fn ends() -> Value {
    json!([
        { "do": "stop_recording" }, { "do": "recognize" }, { "do": "history" }, { "do": "insert" },
    ])
}

/// The user's case: in "Off" [`KEY`] starts a recording as it goes down;
/// tapped again it ends it, back to "Off". With it "Off" and the state
/// [`KEY`] is down in.
fn begun_in_off(platform: KeyPlatform, library: KeyboardImplementation) -> (AppSettings, u32, u32) {
    let (mut settings, off, held) = his(platform, library);
    let press = exit(&settings, platform, off, "press", KEY);
    changed(
        &mut settings,
        platform,
        of_the_box(&press, json!([{ "do": "start_recording" }])),
    );
    let runs = exit(&settings, platform, held, "release", KEY).to;
    changed(
        &mut settings,
        platform,
        json!({ "op": "several", "edits": [
            add(json!({ "circle": runs }), "press", KEY, json!({ "new": 0 }), ends()),
            add(json!({ "new": 0 }), "release", KEY, json!({ "circle": off }), json!([])),
        ] }),
    );
    (settings, off, held)
}

/// Two dictations from "Off", each begun and ended with [`KEY`], and back to
/// rest: `at_release` says when the recording begins.
fn dictates_twice(
    settings: &AppSettings,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    off: u32,
    at_release: bool,
    name: &str,
) {
    let mut desk = Desk::new(settings, platform, library).by_rules();
    desk.tap(INTO);
    assert_eq!(desk.circle(), off, "{name}");
    for nr in 1..=2 {
        assert!(!desk.records(), "{name}: {nr}: nothing begins by itself");
        desk.press(KEY);
        assert_eq!(desk.records(), !at_release, "{name}: {nr}: down");
        desk.release(KEY);
        assert!(desk.records(), "{name}: {nr}: up: {:?}", desk.did());
        desk.tap(KEY);
        assert!(!desk.records(), "{name}: {nr}: ended: {:?}", desk.did());
        desk.finish();
        assert_eq!(desk.circle(), off, "{name}: {nr}: and leads back");
        desk.did();
    }
    desk.tap(INTO);
    assert_eq!(desk.circle(), REST, "{name}");
    assert!(!desk.records(), "{name}");
}

#[test]
fn a_start_moves_from_the_press_to_letting_go_and_back() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let (mut settings, off, held) = begun_in_off(platform, library);
        let before = serde_json::to_value(exits(&settings, platform)).unwrap();
        dictates_twice(&settings, platform, library, off, false, name);

        let start = json!([{ "do": "start_recording" }]);
        let press = exit(&settings, platform, off, "press", KEY);
        let release = exit(&settings, platform, held, "release", KEY);
        changed(
            &mut settings,
            platform,
            json!({ "op": "several", "edits": [
                of_the_box(&press, json!([])), of_the_box(&release, start.clone()),
            ] }),
        );
        dictates_twice(&settings, platform, library, off, true, name);

        changed(
            &mut settings,
            platform,
            json!({ "op": "several", "edits": [
                of_the_box(&release, json!([])), of_the_box(&press, start),
            ] }),
        );
        assert_eq!(
            serde_json::to_value(exits(&settings, platform)).unwrap(),
            before,
            "{name}: as it was"
        );
        dictates_twice(&settings, platform, library, off, false, name);
    });
}

/// Without the action nothing begins, the boxes of its recording are gone, and
/// one undo brings them back.
#[test]
fn a_start_taken_away_begins_nothing_and_leaves_no_recording() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let (mut settings, off, held) = begun_in_off(platform, library);
        let before = serde_json::to_value(exits(&settings, platform)).unwrap();
        let press = exit(&settings, platform, off, "press", KEY);
        let release = exit(&settings, platform, held, "release", KEY);
        let away = of_the_box(&press, json!([]));
        assert!(
            refusal(&settings, &Scope::Defaults, &away, platform).is_some(),
            "{name}: its end has nothing to end"
        );
        let undo = changed(
            &mut settings,
            platform,
            json!({ "op": "several", "edits": [
                away,
                { "op": "set_target", "exit": release.id, "to": { "circle": off } },
            ] }),
        );
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        desk.tap(INTO);
        for _ in 0..3 {
            desk.tap(KEY);
            assert!(!desk.records(), "{name}: {:?}", desk.did());
            assert_eq!(desk.circle(), off, "{name}");
        }
        desk.tap(INTO);
        assert_eq!(desk.circle(), REST, "{name}");
        changed(&mut settings, platform, undo);
        assert_eq!(
            serde_json::to_value(exits(&settings, platform)).unwrap(),
            before,
            "{name}: one undo takes it back"
        );
    });
}

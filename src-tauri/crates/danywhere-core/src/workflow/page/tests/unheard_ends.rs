//! An end on a key DanyWhere never registers on Linux, since it registers
//! none for a recording only: it is stored as it is drawn, doesn't run
//! there and says so at its box. The system goes in as a value, so each test
//! holds wherever it runs.

use super::*;
use crate::settings::{KeyboardImplementation, SystemFacts};
use crate::workflow::runnable::{Lacks, NotRunning};
use crate::workflow::view::{view, END_NOT_ON_LINUX};

const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];
const LIBRARIES: [KeyboardImplementation; 3] = [
    KeyboardImplementation::HandyKeys,
    KeyboardImplementation::Tauri,
    KeyboardImplementation::None,
];
const DEFAULTS: Scope = Scope::Defaults;
const START: &str = "ctrl+f11";
const END: &str = "ctrl+f12";

/// A new installation on `platform` with `library`.
fn installed(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    let facts = SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    };
    let mut settings = crate::settings::loaded_for(&facts, json!({}));
    settings.keyboard_implementation = library;
    stored::settle(&mut settings, platform, None);
    settings
}

fn each(systems: &[KeyPlatform], check: impl Fn(KeyPlatform, KeyboardImplementation)) {
    for platform in systems {
        for library in LIBRARIES {
            check(*platform, library);
        }
    }
}

fn end_of(settings: &AppSettings, platform: KeyPlatform) -> EditableExit {
    press_end(&editing(settings, &DEFAULTS, platform).unwrap())
}

fn add(from: Value, on: &str, keys: &str, to: Value, like: Option<&EditableExit>) -> Value {
    json!({
        "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
        "steps": like.map_or(json!([]), |like| like.steps.clone()),
        "like": like.map(|like| like.id.clone()),
    })
}

fn rest() -> Value {
    json!({ "circle": 0 })
}

fn new(circle: u32) -> Value {
    json!({ "new": circle })
}

fn starts(keys: &str, to: Value) -> Value {
    let mut start = add(rest(), "press", keys, to, None);
    start["steps"] = json!([{ "do": "start_recording" }]);
    start
}

fn several(edits: Vec<Value>) -> Value {
    json!({ "op": "several", "edits": edits })
}

/// A new circle `start` begins a recording into and `end` ends it out of.
fn circle(settings: &AppSettings, platform: KeyPlatform, start: &str, end: &str) -> Value {
    let like = end_of(settings, platform);
    several(vec![
        starts(start, new(0)),
        add(new(0), "press", end, rest(), Some(&like)),
    ])
}

/// What the page says of ends that never end a recording here, at a box a
/// person drew or, where the lists made it, in a hint: the boxes' keys.
fn said(settings: &AppSettings, platform: KeyPlatform) -> Vec<String> {
    let shown = view(settings, &DEFAULTS, platform, false).unwrap();
    let hints = shown.hints.iter();
    let hints = hints.filter(|hint| hint.code == END_NOT_ON_LINUX);
    let hints = hints.filter_map(|hint| hint.exit.clone());
    let its_own = |one: &&NotRunning| {
        let mut lacks = one.lacks.iter();
        lacks.any(|lacks| {
            matches!(lacks, Lacks::Fault { exit, code } if *exit == one.id && code == END_NOT_ON_LINUX)
        })
    };
    let boxes = shown.not_running.iter().filter(its_own);
    let mut said: Vec<String> = boxes.map(|one| one.id.clone()).collect();
    said.dedup();
    said.extend(hints);
    let exits = editing(settings, &DEFAULTS, platform).unwrap().exits;
    let keys_of = |id: &String| {
        let at = shown.diagram.transitions.iter();
        assert!(at.clone().any(|one| one.exit.as_ref() == Some(id)), "{id}");
        let exit = exits.iter().find(|exit| exit.id == *id).unwrap();
        exit.keys.clone().unwrap()
    };
    said.iter().map(keys_of).collect()
}

/// `settings` with `change` as another computer's page brought it: stored,
/// never asked of this system.
fn brought(settings: &AppSettings, change: &Value, platform: KeyPlatform) -> AppSettings {
    let mut settings = settings.clone();
    let change = serde_json::from_value(change.clone()).unwrap();
    stored::edit_layer(&mut settings, layer_id(&DEFAULTS), &change, platform).unwrap();
    stored::settle(&mut settings, platform, None);
    settings
}

fn json_of(settings: &AppSettings) -> Value {
    serde_json::to_value(settings).unwrap()
}

#[test]
fn a_new_circle_with_an_end_key_of_its_own_says_so_on_linux_alone() {
    each(&SYSTEMS, |platform, library| {
        let mut settings = installed(platform, library);
        let drawn = circle(&settings, platform, START, END);
        let done = edit(&mut settings, &DEFAULTS, &drawn, platform);
        let what = format!("{platform:?} {library:?}");
        assert_eq!(done.unwrap().told, Told::Changed, "{what}");
        let expected: &[&str] = match (platform, library) {
            // That no key is heard is said of all of them.
            (_, KeyboardImplementation::None) => &[],
            (KeyPlatform::Linux, _) => &[END],
            _ => &[],
        };
        assert_eq!(said(&settings, platform), expected, "{what}");
    });
}

#[test]
fn the_same_key_to_start_and_to_end_is_taken_on_every_system() {
    each(&SYSTEMS, |platform, library| {
        let mut settings = installed(platform, library);
        let other = settings.default_values.clone().unwrap().start_keys[0]
            .shortcut
            .clone();
        // The key that starts into the circle, or another start key.
        for end in [START, other.as_str()] {
            let mut settings = settings.clone();
            let drawn = circle(&settings, platform, START, end);
            edit(&mut settings, &DEFAULTS, &drawn, platform)
                .unwrap_or_else(|code| panic!("{platform:?} {library:?}, {end}: {code}"));
            assert_eq!(said(&settings, platform), Vec::<String>::new());
        }
        // Renamed, it goes along at rest too.
        let drawn = circle(&settings, platform, START, START);
        edit(&mut settings, &DEFAULTS, &drawn, platform).unwrap();
        let renamed = json!({ "op": "rename_key", "from": START, "to": END });
        edit(&mut settings, &DEFAULTS, &renamed, platform).unwrap();
        assert_eq!(said(&settings, platform), Vec::<String>::new());
    });
}

#[test]
fn every_way_to_such_an_end_is_stored_and_says_so_on_linux() {
    each(&[KeyPlatform::Linux], |platform, library| {
        let mut settings = installed(platform, library);
        let drawn = circle(&settings, platform, START, START);
        edit(&mut settings, &DEFAULTS, &drawn, platform).unwrap();
        let page = editing(&settings, &DEFAULTS, platform).unwrap();
        let exits = page.exits.iter();
        let mut own = exits.filter(|exit| exit.keys.as_deref() == Some(START));
        let (start, end) = (own.next().unwrap(), own.next().unwrap());
        assert_eq!(start.from, 0);
        assert!(rests(&page.exits, end.to));
        let there = json!({ "circle": end.from });
        let set = |exit: &EditableExit, keys: &str| json!({ "op": "set_event", "exit": exit.id, "on": "press", "keys": keys });
        let like = end_of(&settings, platform);
        for (what, change, keys) in [
            (
                "one more end",
                add(there.clone(), "press", END, rest(), Some(end)),
                END,
            ),
            (
                "one more end of the lists'",
                add(
                    json!({ "circle": like.from }),
                    "press",
                    END,
                    rest(),
                    Some(&like),
                ),
                END,
            ),
            ("the end's key changed", set(end, END), END),
            (
                "the start's key changed, the end's left",
                set(start, END),
                START,
            ),
            (
                "a key pressed there that ends going up",
                several(vec![
                    add(there.clone(), "press", END, new(0), None),
                    add(new(0), "release", END, rest(), Some(end)),
                ]),
                END,
            ),
        ] {
            let mut settings = settings.clone();
            edit(&mut settings, &DEFAULTS, &change, platform).unwrap();
            let said = said(&settings, platform);
            match library {
                // Its boxes may lack something else, which is said then.
                KeyboardImplementation::None => assert!(said.iter().all(|one| one == keys)),
                _ => assert_eq!(said, [keys], "{library:?}: {what}"),
            }
        }
    });
}

/// Where a key switches to a circle without a recording, a recording's own
/// end keys are registered on Linux too.
#[test]
fn beside_a_state_such_an_end_works_and_is_taken_on_linux() {
    each(&[KeyPlatform::Linux], |platform, library| {
        let mut settings = installed(platform, library);
        let state = several(vec![
            add(rest(), "press", "ctrl+f9", new(0), None),
            add(new(0), "press", "ctrl+f9", rest(), None),
        ]);
        edit(&mut settings, &DEFAULTS, &state, platform).unwrap();
        let drawn = circle(&settings, platform, START, END);
        edit(&mut settings, &DEFAULTS, &drawn, platform).unwrap();
        assert_eq!(said(&settings, platform), Vec::<String>::new());
        // The state taken away again goes in, and the box says what it lost.
        let page = editing(&settings, &DEFAULTS, platform).unwrap();
        let mut exits = page.exits.iter();
        let switch = exits.find(|exit| exit.keys.as_deref() == Some("ctrl+f9"));
        let gone = json!({ "op": "remove_exit", "exit": switch.unwrap().id });
        let done = edit(&mut settings, &DEFAULTS, &gone, platform).unwrap();
        let expected: &[&str] = match library {
            // That no key is heard is said of all of them.
            KeyboardImplementation::None => &[],
            _ => &[END],
        };
        assert_eq!(said(&settings, platform), expected, "{library:?}");
        edit(&mut settings, &DEFAULTS, &done.undo.unwrap(), platform).unwrap();
        assert_eq!(said(&settings, platform), Vec::<String>::new());
    });
}

/// Deleting a state takes its name along (`removal` in `workflowEdits.ts`), and
/// that only takes away, too: nobody chose a key for the end left without it.
#[test]
fn a_state_with_a_name_goes_on_every_system() {
    each(&SYSTEMS, |platform, library| {
        let what = format!("{platform:?} {library:?}");
        let mut settings = installed(platform, library);
        let state = several(vec![
            add(rest(), "press", "ctrl+f9", new(0), None),
            add(new(0), "press", "ctrl+f9", rest(), None),
            json!({ "op": "set_circle_name", "circle": new(0), "name": "Letters" }),
        ]);
        edit(&mut settings, &DEFAULTS, &state, platform).unwrap();
        let drawn = circle(&settings, platform, START, END);
        edit(&mut settings, &DEFAULTS, &drawn, platform).unwrap();
        let before = editing(&settings, &DEFAULTS, platform).unwrap();
        let named = before.circle_names[0].circle;
        let named_so = json!({ "circle": named });
        let no_name = json!({ "op": "set_circle_name", "circle": named_so, "name": null });
        let its = before.exits.iter();
        let its = its.filter(|exit| exit.from == named || exit.to == named);
        let its = its.map(|exit| json!({ "op": "remove_exit", "exit": exit.id }));
        let gone = several(std::iter::once(no_name).chain(its).collect());
        let done = edit(&mut settings, &DEFAULTS, &gone, platform);
        let done = done.unwrap_or_else(|code| panic!("{what}: {code}"));
        let expected: &[&str] = match (platform, library) {
            (KeyPlatform::Linux, KeyboardImplementation::None) => &[],
            (KeyPlatform::Linux, _) => &[END],
            _ => &[],
        };
        assert_eq!(said(&settings, platform), expected, "{what}");
        let left = editing(&settings, &DEFAULTS, platform).unwrap();
        assert!(left.circle_names.is_empty(), "{what}");
        assert!(!left.circles.contains(&named), "{what}");
        edit(&mut settings, &DEFAULTS, &done.undo.unwrap(), platform).unwrap();
        let back = editing(&settings, &DEFAULTS, platform).unwrap();
        assert_eq!(back, before, "{what}: undone");
    });
}

/// A workflow from another computer: on Linux it is stored as it was, each of
/// its boxes on such a key says so, and it can be changed
/// otherwise, undone and put right.
#[test]
fn a_stored_end_on_such_a_key_stays_and_its_box_says_so() {
    let linux = KeyPlatform::Linux;
    for library in [
        KeyboardImplementation::HandyKeys,
        KeyboardImplementation::Tauri,
    ] {
        let settings = installed(linux, library);
        let drawn = circle(&settings, linux, START, END);
        let settings = brought(&settings, &drawn, linux);
        // Read again, it is the same, byte for byte.
        let file = json_of(&settings);
        let mut read: AppSettings = serde_json::from_value(file.clone()).unwrap();
        stored::settle(&mut read, linux, None);
        assert_eq!(json_of(&read), file, "{library:?}");
        assert_eq!(said(&read, linux), [END], "{library:?}");
        for elsewhere in [KeyPlatform::Macos, KeyPlatform::Windows] {
            assert_eq!(said(&read, elsewhere), Vec::<String>::new());
        }

        // Another circle that ends by the key is one more such box.
        let second = circle(&read, linux, "ctrl+f10", END);
        let two = brought(&read, &second, linux);
        assert_eq!(said(&two, linux), [END, END], "{library:?}");

        // Another change goes in, and leaves the box.
        let mut changed = read.clone();
        let held = json!({ "op": "set_hold_ms", "ms": 700 });
        edit(&mut changed, &DEFAULTS, &held, linux).unwrap();
        assert_eq!(said(&changed, linux), [END], "{library:?}");

        // The start key put on the box puts it right; undone, it is back.
        let right = json!({ "op": "rename_key", "from": END, "to": START });
        let done = edit(&mut changed, &DEFAULTS, &right, linux).unwrap();
        assert_eq!(said(&changed, linux), Vec::<String>::new(), "{library:?}");
        edit(&mut changed, &DEFAULTS, &done.undo.unwrap(), linux).unwrap();
        assert_eq!(said(&changed, linux), [END], "{library:?}");
    }
}

/// An end shortcut of the lists on a key of its own has always been there on
/// Linux: its boxes say it, and the page still takes other changes.
#[test]
fn an_end_shortcut_of_the_lists_on_such_a_key_says_so_too() {
    let linux = KeyPlatform::Linux;
    let mut settings = installed(linux, KeyboardImplementation::Tauri);
    let values = settings.default_values.as_mut().unwrap();
    let mut own = values.end_keys[0].clone();
    own.id = "own".to_string();
    own.shortcut = END.to_string();
    values.end_keys.push(own);
    stored::settle(&mut settings, linux, None);
    let ends = said(&settings, linux);
    assert!(
        !ends.is_empty() && ends.iter().all(|keys| keys == END),
        "{ends:?}"
    );
    let held = json!({ "op": "set_hold_ms", "ms": 700 });
    edit(&mut settings, &DEFAULTS, &held, linux).unwrap();
    assert_eq!(said(&settings, linux), ends);
}

/// A key at rest that isn't registered, or one the keyboard library doesn't
/// take, has another reason, which this sentence would hide.
#[test]
fn a_key_that_is_unheard_for_another_reason_isnt_said_to_be_linux() {
    let linux = KeyPlatform::Linux;
    let handy = installed(linux, KeyboardImplementation::HandyKeys);
    let bare = circle(&handy, linux, "f9", "f9");
    let settings = brought(&handy, &bare, linux);
    let shown = view(&settings, &DEFAULTS, linux, false).unwrap();
    assert!(!shown.unregistered.is_empty(), "F9 alone isn't registered");
    assert_eq!(said(&settings, linux), Vec::<String>::new());
    let one_side = circle(&handy, linux, START, "ctrl_right+f12");
    let mut settings = brought(&handy, &one_side, linux);
    assert_eq!(said(&settings, linux), ["ctrl_right+f12"]);
    settings.keyboard_implementation = KeyboardImplementation::Tauri;
    assert_eq!(said(&settings, linux), Vec::<String>::new());
}

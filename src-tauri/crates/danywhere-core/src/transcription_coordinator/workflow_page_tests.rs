//! The states a person adds, names, changes and takes away on the page
//! "Workflow", with the very changes the page hands over
//! (`src/components/settings/workflow/testdata/state-edits.json`, which the
//! page's own test, `StateExitField.test.tsx`, makes with clicks and keys):
//! after each one what is stored, which keys are registered and what they
//! do, in the defaults and in a profile's own workflow, and undo.
//!
//! What the page then reads is kept beside the changes (`states.json`),
//! written anew with `DANYWHERE_WRITE_WORKFLOW_VIEWS=1`.

use serde_json::Value;

use super::workflow_states::{a_key_ends_it, everywhere, factory, Desk, WORK};
use super::Command;
use crate::append_text::KeyPlatform;
use crate::profile_layers::Scope;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::complete::testing::as_in_the_files;
use crate::workflow::page::{edit, editing, EditableExit, WorkflowEditing};
use crate::workflow::view::{view, WorkflowView};
use crate::workflow::{stored, Workflow, REST};

const EDITS: &str =
    include_str!("../../../../../src/components/settings/workflow/testdata/state-edits.json");

/// One system's settings as the page changes them.
struct Page {
    settings: AppSettings,
    scope: Scope,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    known: Known,
}

/// What the changes name of the factory's workflow.
struct Known {
    /// The recording of a text that runs on with no key down.
    free: u32,
    /// The press that ends it, and one that ends a spoken instruction's.
    end: EditableExit,
    spoken: EditableExit,
}

impl Known {
    fn of(page: &WorkflowEditing) -> Self {
        let waits = |circle: u32| {
            page.exits
                .iter()
                .any(|exit| exit.from == circle && (exit.on == "release" || exit.on == "time"))
        };
        let end = |phase: &str| {
            let found = page.exits.iter().find(|exit| {
                exit.phase == phase && exit.on == "press" && exit.end.is_some() && !waits(exit.from)
            });
            found.expect("a press ends it").clone()
        };
        let (end, spoken) = (end("text"), end("instruction"));
        Self {
            free: end.from,
            end,
            spoken,
        }
    }
}

impl Page {
    fn new(platform: KeyPlatform, library: KeyboardImplementation, scope: Scope) -> Self {
        let settings = factory(platform, library);
        let read = editing(&settings, &Scope::Defaults, platform).unwrap();
        Self {
            known: Known::of(&read),
            settings,
            scope,
            platform,
            library,
        }
    }

    fn reads(&self) -> WorkflowEditing {
        editing(&self.settings, &self.scope, self.platform).unwrap()
    }

    /// Whether the picture says that no way leads to rest from a circle.
    fn warns(&self) -> bool {
        let view = view(&self.settings, &self.scope, self.platform, false).unwrap();
        let mut hints = view.hints.iter();
        hints.any(|hint| hint.code == "no-way-to-rest")
    }

    /// The circle the key that switches leads to, and its two boxes.
    fn state(&self) -> Option<(u32, String, String)> {
        let page = self.reads();
        // There and back may be on two keys.
        let is_a_switch = |exit: &EditableExit| {
            let keys = exit.keys.as_deref();
            matches!(keys, Some("ctrl+f9" | "ctrl+f8"))
        };
        let mut at_rest = page.exits.iter().filter(|exit| exit.from == REST);
        let switch = at_rest.find(|exit| is_a_switch(exit))?;
        let back = page
            .exits
            .iter()
            .find(|exit| exit.from == switch.to && is_a_switch(exit))?;
        Some((switch.to, switch.id.clone(), back.id.clone()))
    }

    /// What the names in the changes stand for here.
    fn names(&self) -> serde_json::Map<String, Value> {
        let mut names = serde_json::Map::new();
        names.insert("$end".into(), self.known.end.id.clone().into());
        names.insert("$endSteps".into(), self.known.end.steps.clone());
        names.insert("$spokenEnd".into(), self.known.spoken.id.clone().into());
        names.insert("$spokenEndSteps".into(), self.known.spoken.steps.clone());
        names.insert("$free".into(), self.known.free.into());
        if let Some((circle, switch, back)) = self.state() {
            names.insert("$state".into(), circle.into());
            names.insert("$switch".into(), switch.into());
            names.insert("$back".into(), back.into());
        }
        names
    }

    /// Makes `change` and stores it; gives back what undoes it.
    fn make(&mut self, change: &Value) -> Value {
        let done = edit(&mut self.settings, &self.scope, change, self.platform)
            .unwrap_or_else(|refused| panic!("the page's change is taken: {refused}\n{change}"));
        stored::settle(&mut self.settings, self.platform, None);
        let file = serde_json::to_string(&self.settings).unwrap();
        self.settings = serde_json::from_str(&file).unwrap();
        stored::settle(&mut self.settings, self.platform, None);
        done.undo.expect("undo")
    }

    fn desk(&self) -> Desk {
        let mut desk = Desk::new(&self.settings, self.platform, self.library);
        if let Scope::Profile { id } = &self.scope {
            desk.profile(Some(id));
        }
        desk
    }
}

/// `value` with each name of `names` put in.
fn filled(value: &Value, names: &serde_json::Map<String, Value>) -> Value {
    match value {
        Value::String(text) if text.starts_with('$') => names
            .get(text)
            .unwrap_or_else(|| panic!("{text} stands for something"))
            .clone(),
        Value::Array(each) => each.iter().map(|one| filled(one, names)).collect(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, one)| (name.clone(), filled(one, names)))
            .collect::<serde_json::Map<_, _>>()
            .into(),
        other => other.clone(),
    }
}

fn changes() -> Vec<(String, Value)> {
    let each: Vec<Value> = serde_json::from_str(EDITS).unwrap();
    each.into_iter()
        .map(|one| {
            (
                one["name"].as_str().unwrap().to_string(),
                one["edit"].clone(),
            )
        })
        .collect()
}

/// The defaults' settings before and after each change, by its name: the
/// workflows `states.json` shows.
pub(super) fn settings_after_each_change(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<(String, AppSettings)> {
    let mut page = Page::new(platform, library, Scope::Defaults);
    let mut all = vec![("before the changes".to_string(), page.settings.clone())];
    for (name, edit) in changes() {
        let edit = filled(&edit, &page.names());
        page.make(&edit);
        all.push((name, page.settings.clone()));
    }
    all
}

fn starts(did: &[String]) -> usize {
    did.iter().filter(|what| what.starts_with("start_")).count()
}

/// A press of `key` records, the next one ends it, twice; the circle after.
fn dictates_twice(desk: &mut Desk, key: &str, step: &str, name: &str) -> u32 {
    for _ in 0..2 {
        desk.tap(key);
        assert!(desk.records(), "{name}: {key} starts");
        desk.tap(key);
        assert!(!desk.records(), "{name}: {key} ends");
        let did = desk.did();
        assert_eq!(did.len(), 2, "{name}: {did:?}");
        assert_eq!(did[0], step, "{name}");
        assert!(did[1].starts_with("stop_recording"), "{name}: {did:?}");
    }
    desk.circle()
}

/// What holds after the change called `change`.
fn holds(page: &Page, change: &str, before: &Desk, name: &str) {
    let mut desk = page.desk();
    let name = &format!("{name}, {change}");
    let has = |desk: &Desk, key: &str| desk.keys().iter().any(|one| one == key);
    let circle_name = |circle: u32| {
        let page = page.reads();
        let found = page.circle_names.iter().find(|one| one.circle == circle);
        found.map(|one| one.name.clone())
    };
    if change == "the way in taken away" {
        assert!(page.state().is_none(), "{name}");
        assert_eq!(desk.keys(), before.keys(), "{name}");
        assert!(page.reads().circle_names.is_empty(), "{name}");
        return;
    }
    let (circle, ..) = page.state().expect("a state");
    let (switch, gone, called) = match change {
        "a key that switches, and back" => ("ctrl+f9", "ctrl+f8", "English"),
        "another name" => ("ctrl+f9", "ctrl+f8", "Letters"),
        _ => ("ctrl+f8", "ctrl+f9", "Letters"),
    };
    assert_eq!(circle_name(circle).as_deref(), Some(called), "{name}");
    assert!(has(&desk, switch) && !has(&desk, gone), "{name}");
    // At rest the letters are the app's in front.
    desk.tap("t");
    assert_eq!(desk.reached(), ["t"], "{name}");
    if change == "only while the key is held" {
        desk.press(switch);
        assert_eq!(desk.circle(), circle, "{name}");
        desk.release(switch);
        assert_eq!(desk.circle(), REST, "{name}");
        return;
    }
    desk.tap(switch);
    assert_eq!(desk.circle(), circle, "{name}");
    // Its key changed at the box at rest alone, the one back is as it was.
    let back = match change {
        "another key" => "ctrl+f9",
        _ => switch,
    };
    let mut keys = vec![back.to_string()];
    let later = |what: &str| {
        let names: Vec<_> = changes().into_iter().map(|(name, _)| name).collect();
        let at = |one: &str| names.iter().position(|name| name == one).unwrap();
        at(change) >= at(what)
    };
    if later("a dictation on a letter, back in the state") {
        keys.push("t".into());
        let stands = dictates_twice(&mut desk, "t", "start_recording", name);
        assert_eq!(stands, circle, "{name}: the state stays");
    }
    if later("an instruction, back in the state") {
        keys.push("i".into());
        let stands = dictates_twice(&mut desk, "i", "start_instruction", name);
        assert_eq!(stands, circle, "{name}: the state stays");
    }
    if later("a dictation in the branch there is") {
        keys.push("e".into());
    }
    keys.sort();
    assert_eq!(desk.keys(), keys, "{name}: exactly the keys of its boxes");
    if later("a dictation in the branch there is") {
        // The branch there is ends at rest, as it is drawn.
        desk.tap("e");
        assert!(desk.records(), "{name}");
        desk.tap(page.known.end.keys.as_deref().unwrap());
        assert!(!desk.records(), "{name}");
        assert_eq!(starts(&desk.did()), 1, "{name}");
        assert_eq!(desk.circle(), REST, "{name}");
        desk.tap(switch);
    }
    desk.tap(back);
    assert_eq!(desk.circle(), REST, "{name}");
}

#[test]
fn what_the_page_adds_names_changes_and_takes_away_is_stored_registered_and_undone() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let own = Scope::Profile {
            id: WORK.to_string(),
        };
        for scope in [Scope::Defaults, own] {
            let mut page = Page::new(platform, library, scope.clone());
            let name = format!("{name}, {scope:?}");
            let before = page.desk();
            let defaults = page.settings.default_values.clone();
            for (change, edit) in changes() {
                let was = (page.settings.clone(), page.reads(), page.desk().keys());
                let edit = filled(&edit, &page.names());
                let undo = page.make(&edit);
                holds(&page, &change, &before, &name);
                if scope != Scope::Defaults {
                    assert_eq!(page.settings.default_values, defaults, "{name}, {change}");
                }
                // Undo, and the change once more.
                let made = page.reads();
                page.make(&undo);
                assert_eq!(page.reads().exits, was.1.exits, "{name}, {change} undone");
                assert_eq!(page.reads().circle_names, was.1.circle_names, "{name}");
                assert_eq!(page.desk().keys(), was.2, "{name}, {change} undone");
                page.settings = was.0;
                page.make(&edit);
                assert_eq!(page.reads(), made, "{name}, {change} again");
            }
        }
    });
}

/// Every end the page offers a new recording, pressed or let go of where it
/// stands, ends it by a press as well (`circleFacts.ts`, `endsOf`).
#[test]
fn every_end_the_page_offers_ends_a_new_recording() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let offered = Page::new(platform, library, Scope::Defaults).reads().exits;
        let offered = offered.into_iter().filter(|exit| {
            exit.end.is_some()
                && matches!(exit.on.as_str(), "press" | "release")
                && matches!(exit.phase.as_str(), "text" | "instruction")
        });
        for end in offered {
            let mut page = Page::new(platform, library, Scope::Defaults);
            let step = match end.phase.as_str() {
                "text" => "start_recording",
                _ => "start_instruction",
            };
            let way = |from: Value, keys: &str, to: Value, steps: Value, like: Value| {
                serde_json::json!({ "op": "add_exit", "from": from, "on": "press", "keys": keys,
                    "to": to, "steps": steps, "like": like })
            };
            let circle = |nr: u32| serde_json::json!({ "circle": nr });
            let new = |nr: u32| serde_json::json!({ "new": nr });
            let edits = [
                way(
                    circle(0),
                    "ctrl+f9",
                    new(0),
                    serde_json::json!([]),
                    Value::Null,
                ),
                way(
                    new(0),
                    "ctrl+f9",
                    circle(0),
                    serde_json::json!([]),
                    Value::Null,
                ),
                way(
                    new(0),
                    "t",
                    new(1),
                    serde_json::json!([{ "do": step }]),
                    Value::Null,
                ),
                way(
                    new(1),
                    "t",
                    new(0),
                    end.steps.clone(),
                    end.id.clone().into(),
                ),
            ];
            page.make(&serde_json::json!({ "op": "several", "edits": edits }));
            let mut desk = page.desk();
            desk.tap("ctrl+f9");
            let circle = desk.circle();
            let name = format!("{name}, as {}", end.id);
            assert_eq!(
                dictates_twice(&mut desk, "t", step, &name),
                circle,
                "{name}"
            );
        }
    });
}

/// What the page can't add at rest: a letter alone, which nobody could type
/// any more. It is asked for as the page asks (`workflow:new:`), and in a
/// state as it asks there.
#[test]
fn a_letter_is_a_key_of_a_state_and_none_of_rest() {
    use crate::key_combo::registration::{key_registration, KeyRegistration};
    for platform in [KeyPlatform::Windows, KeyPlatform::Linux] {
        for library in [
            KeyboardImplementation::HandyKeys,
            KeyboardImplementation::Tauri,
        ] {
            let how = |id: &str| key_registration(id, "t", platform, library);
            assert_ne!(how("workflow:new:1"), KeyRegistration::Plain);
            assert_eq!(how("workflow_state:new:1"), KeyRegistration::Plain);
        }
    }
}

/// `states.json`: the workflow of the defaults before and after each change,
/// as the page reads it, for the systems whose templates this one changes.
#[test]
fn the_page_reads_what_the_file_beside_its_changes_says() {
    as_in_the_files(read_after_each_change);
}

fn read_after_each_change() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/components/settings/workflow/testdata/states.json");
    // The page's test runs on this system's; the others are played above.
    let platform = KeyPlatform::Linux;
    let mut page = Page::new(platform, KeyboardImplementation::HandyKeys, Scope::Defaults);
    let mut written = Vec::new();
    let mut add = |page: &Page| {
        written.push(serde_json::json!({
            "names": page.names(),
            "view": view(&page.settings, &page.scope, platform, false).unwrap(),
            "editing": page.reads(),
        }));
    };
    add(&page);
    for (_, edit) in changes() {
        let edit = filled(&edit, &page.names());
        page.make(&edit);
        add(&page);
    }
    let text = serde_json::to_string(&written).unwrap() + "\n";
    if std::env::var_os("DANYWHERE_WRITE_WORKFLOW_VIEWS").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        kept == text,
        "{} is not what the page reads; write it anew with DANYWHERE_WRITE_WORKFLOW_VIEWS=1",
        path.display()
    );
}

// ---- States as people build them, in the form's own changes ------------------

fn circle(nr: u32) -> Value {
    serde_json::json!({ "circle": nr })
}

fn new(nr: u32) -> Value {
    serde_json::json!({ "new": nr })
}

/// The press of `keys` out of `from`, as `addingOf` of `stateExit.ts` asks
/// for it: only switching, or with the step `does`.
fn press(from: Value, keys: &str, to: Value, does: Option<&str>) -> Value {
    let steps: Vec<Value> = does
        .into_iter()
        .map(|step| serde_json::json!({ "do": step }))
        .collect();
    serde_json::json!({ "op": "add_exit", "from": from, "on": "press", "keys": keys,
        "to": to, "steps": steps, "like": null })
}

/// The press that ends a new circle's recording as `end` does.
fn ends(from: Value, keys: &str, to: Value, end: &EditableExit) -> Value {
    serde_json::json!({ "op": "add_exit", "from": from, "on": "press", "keys": keys,
        "to": to, "steps": end.steps, "like": end.id })
}

fn called(circle: Value, name: &str) -> Value {
    serde_json::json!({ "op": "set_circle_name", "circle": circle, "name": name })
}

fn several(edits: &[Value]) -> Value {
    serde_json::json!({ "op": "several", "edits": edits })
}

impl Page {
    /// The circle the press of `keys` leads to out of `from`.
    fn after(&self, from: u32, keys: &str) -> u32 {
        let page = self.reads();
        let found = page.exits.iter().find(|exit| {
            exit.from == from && exit.on == "press" && exit.keys.as_deref() == Some(keys)
        });
        found
            .unwrap_or_else(|| panic!("{keys} leads out of {from}"))
            .to
    }

    /// The names of the circles, sorted.
    fn called(&self) -> Vec<String> {
        let mut names: Vec<_> = self.reads().circle_names;
        names.sort_by(|a, b| a.name.cmp(&b.name));
        names.into_iter().map(|one| one.name).collect()
    }
}

/// Rest, "English" on `switch`, and "Letters" on x from there; `t` dictates
/// in the first and gives an instruction in the second, each back where it
/// came from, and `p` in the first dictates and leads to rest.
fn a_state_in_a_state(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    switch: &str,
) -> (Page, u32, u32) {
    let mut page = Page::new(platform, library, Scope::Defaults);
    page.make(&several(&[
        press(circle(REST), switch, new(0), None),
        press(new(0), switch, circle(REST), None),
        called(new(0), "English"),
    ]));
    let outer = page.after(REST, switch);
    page.make(&several(&[
        press(circle(outer), "x", new(0), None),
        press(new(0), "x", circle(outer), None),
        called(new(0), "Letters"),
    ]));
    let inner = page.after(outer, "x");
    let (end, spoken) = (page.known.end.clone(), page.known.spoken.clone());
    page.make(&several(&[
        press(circle(outer), "t", new(0), Some("start_recording")),
        ends(new(0), "t", circle(outer), &end),
    ]));
    page.make(&several(&[
        press(circle(inner), "t", new(0), Some("start_instruction")),
        ends(new(0), "t", circle(inner), &spoken),
    ]));
    page.make(&several(&[
        press(circle(outer), "p", new(0), Some("start_recording")),
        ends(new(0), "p", circle(REST), &end),
    ]));
    (page, outer, inner)
}

fn with_a_keyboard(check: impl Fn(KeyPlatform, KeyboardImplementation, &str)) {
    everywhere(|platform, library, name| {
        if library != KeyboardImplementation::None {
            check(platform, library, name);
        }
    });
}

#[test]
fn own_a_key_means_another_thing_in_a_state_reached_from_a_state() {
    with_a_keyboard(|platform, library, name| {
        let (page, outer, inner) = a_state_in_a_state(platform, library, "ctrl+f9");
        assert_eq!(page.called(), ["English", "Letters"], "{name}");
        let mut desk = page.desk();
        desk.tap("ctrl+f9");
        assert_eq!(desk.circle(), outer, "{name}");
        let stands = dictates_twice(&mut desk, "t", "start_recording", name);
        assert_eq!(stands, outer, "{name}");
        desk.tap("x");
        assert_eq!(desk.keys(), ["t", "x"], "{name}: ⌃F9 leads nowhere here");
        let stands = dictates_twice(&mut desk, "t", "start_instruction", name);
        assert_eq!(stands, inner, "{name}");
        desk.tap("x");
        let stands = dictates_twice(&mut desk, "t", "start_recording", name);
        assert_eq!(stands, outer, "{name}");
        // The prefix: this one's recording leads to rest, where p is typed.
        desk.tap("p");
        assert!(desk.records(), "{name}");
        desk.tap("p");
        assert!(!desk.records(), "{name}");
        assert_eq!(starts(&desk.did()), 1, "{name}");
        assert_eq!(desk.circle(), REST, "{name}");
        desk.reached();
        desk.tap("p");
        desk.tap("t");
        assert_eq!(desk.reached(), ["p", "t"], "{name}");
        assert_eq!(desk.did(), Vec::<String>::new(), "{name}");
    });
}

#[test]
fn own_a_state_taken_away_takes_what_only_it_led_to_and_undo_brings_all_back() {
    with_a_keyboard(|platform, library, name| {
        let before = Page::new(platform, library, Scope::Defaults);
        let (mut page, outer, _) = a_state_in_a_state(platform, library, "ctrl+f9");
        let made = page.reads();
        let way_in = |page: &Page, from: u32, keys: &str| {
            let exits = page.reads().exits.into_iter();
            let mut found = exits.filter(|exit| exit.keys.as_deref() == Some(keys));
            found.find(|exit| exit.from == from).unwrap().id
        };
        let remove = |id: String| serde_json::json!({ "op": "remove_exit", "exit": id });
        // The inner one alone: the outer one stays as it is.
        let undo = page.make(&remove(way_in(&page, outer, "x")));
        assert_eq!(page.called(), ["English"], "{name}");
        assert_eq!(page.reads().circles.len(), made.circles.len() - 2, "{name}");
        page.make(&undo);
        assert_eq!(page.reads(), made, "{name}");
        // The outer one and with it all that was reached through it.
        let undo = page.make(&remove(way_in(&page, REST, "ctrl+f9")));
        assert_eq!(page.called(), Vec::<String>::new(), "{name}");
        assert_eq!(page.reads().exits, before.reads().exits, "{name}");
        assert_eq!(page.desk().keys(), before.desk().keys(), "{name}");
        page.make(&undo);
        assert_eq!(page.reads(), made, "{name}");
    });
}

#[test]
fn own_a_dictation_given_up_leaves_the_state_it_came_from() {
    with_a_keyboard(|platform, library, name| {
        let (page, outer, inner) = a_state_in_a_state(platform, library, "ctrl+f9");
        let mut desk = page.desk();
        desk.tap("ctrl+f9");
        for (from, key) in [(outer, "t"), (outer, "p"), (inner, "t")] {
            if from != desk.circle() {
                desk.tap("x");
            }
            desk.tap(key);
            assert!(desk.records(), "{name}: {key} in {from}");
            desk.escape();
            assert!(!desk.records(), "{name}: {key} in {from}");
            assert_eq!(desk.circle(), from, "{name}: {key}");
        }
    });
}

/// A branch that ends as another box does is a box of its own: that one's
/// steps changed, the branch's stay.
#[test]
fn own_an_end_changed_leaves_the_branches_that_end_like_it_alone() {
    with_a_keyboard(|platform, library, name| {
        let (mut page, ..) = a_state_in_a_state(platform, library, "ctrl+f9");
        let known = page.known.end.clone();
        let alike = |page: &Page| -> Vec<(String, Value)> {
            let exits = page.reads().exits.into_iter();
            exits
                .filter(|exit| exit.end == known.end && exit.phase == "text")
                .map(|exit| (exit.keys.unwrap_or_default(), exit.steps))
                .collect()
        };
        let before = alike(&page);
        assert!(before.iter().any(|(keys, _)| keys == "p"), "{name}");
        let mut steps = known.steps.as_array().expect("steps").clone();
        let kept = steps.len();
        steps.retain(|step| !step["do"].as_str().unwrap().contains("post_process"));
        assert_eq!(steps.len() + 1, kept, "{name}: {}", known.steps);
        page.make(
            &serde_json::json!({ "op": "set_steps_of_end", "exit": known.id,
            "steps": steps }),
        );
        let of = |keys: &str| {
            let exits = page.reads().exits.into_iter();
            let mut found = exits.filter(|exit| exit.keys.as_deref() == Some(keys));
            found.find(|exit| exit.phase == "text").unwrap().steps
        };
        let original = page
            .reads()
            .exits
            .into_iter()
            .find(|exit| exit.id == known.id);
        assert_eq!(original.unwrap().steps, Value::from(steps), "{name}");
        for keys in ["t", "p"] {
            assert_eq!(of(keys), known.steps, "{name}: {keys}");
        }
    });
}

/// A state that lasts while a key is held, with a dictation on T in it, its
/// circle and the key: F9, or ⌃F9 where a key without a modifier isn't
/// registered at rest (`key_combo::registration`). There T is pressed once
/// Ctrl is up again: the combination lasts until F9 goes up.
fn a_held_state(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> (Page, u32, &'static str) {
    for key in ["f9", "ctrl+f9"] {
        let (mut page, outer, _) = a_state_in_a_state(platform, library, key);
        let back = page.reads().exits.into_iter().find(|exit| {
            exit.from == outer && exit.on == "press" && exit.keys.as_deref() == Some(key)
        });
        page.make(
            &serde_json::json!({ "op": "set_event", "exit": back.unwrap().id,
            "on": "release", "keys": key }),
        );
        if page.desk().keys().iter().any(|one| one == key) {
            return (page, outer, key);
        }
    }
    panic!("no key is registered at rest");
}

#[test]
fn own_a_held_state_is_over_with_its_key_however_the_dictation_ends() {
    with_a_keyboard(|platform, library, name| {
        let (page, outer, key) = a_held_state(platform, library);
        let dictating = |busy: bool| {
            let mut desk = page.desk();
            desk.busy = busy;
            desk.press(key);
            desk.tap("t");
            assert!(desk.records(), "{name}");
            desk
        };
        // Cancelled, with the key let go of before or after.
        let mut desk = dictating(false);
        desk.release(key);
        assert!(desk.records(), "{name}: the dictation goes on");
        desk.escape();
        assert_eq!((desk.records(), desk.circle()), (false, REST), "{name}");
        let mut desk = dictating(false);
        desk.escape();
        assert_eq!((desk.records(), desk.circle()), (false, outer), "{name}");
        desk.release(key);
        assert_eq!(desk.circle(), REST, "{name}: after Escape");
        // While the dictation is worked on.
        let mut desk = dictating(true);
        desk.tap("t");
        assert_eq!((desk.records(), desk.circle()), (false, outer), "{name}");
        desk.release(key);
        assert_eq!(desk.circle(), REST, "{name}: at work");
        desk.finish();
        assert_eq!((desk.records(), desk.circle()), (false, REST), "{name}");
        // And with the next dictation remembered meanwhile: it is made.
        let mut desk = dictating(true);
        desk.tap("t");
        desk.tap("t");
        desk.release(key);
        desk.did();
        desk.finish();
        assert!(desk.records(), "{name}: the press remembered counts");
        assert_eq!(starts(&desk.did()), 1, "{name}");
        desk.tap("t");
        desk.finish();
        assert_eq!((desk.records(), desk.circle()), (false, REST), "{name}");
        // Or given up on the overlay; Escape is the app's in front meanwhile.
        let mut desk = dictating(true);
        desk.tap("t");
        desk.tap("t");
        desk.release(key);
        desk.command(Command::Cancel);
        desk.finish();
        assert_eq!((desk.records(), desk.circle()), (false, REST), "{name}");
        // Let go of in another profile.
        let mut desk = dictating(false);
        desk.profile(Some(WORK));
        desk.release(key);
        assert!(desk.records(), "{name}: the dictation goes on");
        desk.tap("t");
        assert_eq!((desk.records(), desk.circle()), (false, REST), "{name}");
        desk.profile(None);
        assert_eq!(desk.circle(), REST, "{name}: back in the first profile");
        // Down again before the dictation ends: it lasts on, where its
        // press came to DanyWhere.
        for cancelled in [false, true] {
            let mut desk = dictating(false);
            desk.release(key);
            let heard = desk.keys().iter().any(|one| one == key);
            desk.press(key);
            assert!(desk.records(), "{name}: the dictation goes on");
            if cancelled {
                desk.escape();
            } else {
                desk.tap("t");
            }
            let stands = if heard { outer } else { REST };
            assert_eq!((desk.records(), desk.circle()), (false, stands), "{name}");
            desk.release(key);
            assert_eq!(desk.circle(), REST, "{name}");
        }
    });
}

/// Every key's box out of a recording may go while a command from outside
/// is left to end it: what a start key then starts is over with Escape, and
/// with the command.
#[test]
fn own_a_recording_no_key_ends_is_over_with_escape_and_with_the_command() {
    with_a_keyboard(|platform, library, name| {
        let mut page = Page::new(platform, library, Scope::Defaults);
        for exit in page.reads().exits {
            if exit.phase != "idle" && exit.on != "command" {
                let remove = serde_json::json!({ "op": "remove_exit", "exit": exit.id });
                let tried = edit(&mut page.settings.clone(), &page.scope, &remove, platform);
                if tried.is_ok() {
                    page.make(&remove);
                }
            }
        }
        assert!(
            nobody_is_caught(&page.reads(), page.warns(), name),
            "{name}: a key ends all"
        );
        let (mut recordings, exits) = (0, page.reads().exits.into_iter());
        let starts = exits.filter(|exit| exit.from == REST && exit.on == "press");
        for key in starts.filter_map(|exit| exit.keys) {
            for (held, commanded) in [(50, false), (900, false), (50, true), (900, true)] {
                let what = format!("{name}: {key} for {held} ms, by command {commanded}");
                let mut desk = page.desk();
                for _ in 0..2 {
                    desk.press(&key);
                    desk.until(desk.now + held);
                    desk.release(&key);
                    if !desk.records() {
                        continue;
                    }
                    recordings += 1;
                    if commanded {
                        desk.commanded(crate::workflow::TOGGLE);
                    } else {
                        desk.escape();
                    }
                    assert_eq!((desk.records(), desk.circle()), (false, REST), "{what}");
                }
            }
        }
        assert!(recordings > 0, "{name}: nothing was recorded");
    });
}

#[test]
fn own_a_state_held_by_its_key_is_over_with_it_also_while_a_dictation_runs() {
    with_a_keyboard(|platform, library, name| {
        let (page, outer, key) = a_held_state(platform, library);
        let mut desk = page.desk();
        desk.press(key);
        assert_eq!(desk.circle(), outer, "{name}");
        let stands = dictates_twice(&mut desk, "t", "start_recording", name);
        assert_eq!(stands, outer, "{name}: still held");
        desk.tap("t");
        assert!(desk.records(), "{name}");
        desk.release(key);
        assert!(desk.records(), "{name}: the dictation goes on");
        desk.tap("t");
        assert!(!desk.records(), "{name}");
        assert_eq!(desk.circle(), REST, "{name}: nothing holds the state");
        desk.did();
        desk.reached();
        desk.tap("t");
        assert_eq!(desk.reached(), ["t"], "{name}: typed again");
        // And the key works as before.
        desk.press(key);
        assert_eq!(desk.circle(), outer, "{name}");
        desk.release(key);
        assert_eq!(desk.circle(), REST, "{name}");
    });
}

/// Numbers that look thrown, the same in every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % sides
    }

    fn one<T: Clone>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())].clone()
    }
}

const KEYS: [&str; 6] = ["t", "e", "x", "f9", "ctrl+f9", "ctrl+f8"];

/// A change the page can ask for, whether it makes sense or not.
fn thrown(dice: &mut Dice, page: &WorkflowEditing, known: &Known) -> Value {
    let idle: Vec<u32> = std::iter::once(REST)
        .chain(
            page.exits
                .iter()
                .filter(|exit| exit.phase == "idle")
                .map(|exit| exit.from),
        )
        .collect();
    let exit = dice.one(&page.exits);
    let (from, back) = (dice.one(&idle), dice.one(&idle));
    let (key, key_back) = (dice.one(&KEYS), dice.one(&KEYS));
    let on = dice.one(&["press", "release", "time"]);
    match dice.below(10) {
        0 | 1 => several(&[
            press(circle(from), key, new(0), None),
            press(new(0), key_back, circle(back), None),
        ]),
        2 | 3 => several(&[
            press(circle(from), key, new(0), Some("start_recording")),
            ends(new(0), key_back, circle(back), &known.end),
        ]),
        4 => several(&[
            press(circle(from), key, new(0), Some("start_instruction")),
            ends(new(0), key_back, circle(back), &known.spoken),
        ]),
        5 => {
            let mut only = press(circle(from), key, circle(dice.one(&page.circles)), None);
            only["on"] = on.into();
            only
        }
        6 => serde_json::json!({ "op": "remove_exit", "exit": exit.id }),
        7 => serde_json::json!({ "op": "set_event", "exit": exit.id, "on": on, "keys": key }),
        8 => serde_json::json!({ "op": "set_target", "exit": exit.id,
            "to": circle(dice.one(&page.circles)) }),
        _ => serde_json::json!({ "op": "rename_key",
            "from": exit.keys.unwrap_or_else(|| key.into()), "to": key_back }),
    }
}

/// What must hold for every workflow that is stored, read from its boxes
/// alone: from each circle keys lead into, keys or a command from outside
/// lead to rest, or the picture says that none does (`warned`), as where the
/// last box out of it was taken away, and a recording is left only by a box
/// that ends it. Gives back whether no key leads to rest from one of them, which leaves a
/// recording to Escape and to the command.
fn nobody_is_caught(page: &WorkflowEditing, warned: bool, name: &str) -> bool {
    let reach = |start: u32, commands: bool| {
        let (mut seen, mut next) = (vec![start], vec![start]);
        while let Some(at) = next.pop() {
            let leads =
                |exit: &&EditableExit| exit.from == at && (commands || exit.on != "command");
            for exit in page.exits.iter().filter(leads) {
                if !seen.contains(&exit.to) {
                    seen.push(exit.to);
                    next.push(exit.to);
                }
            }
        }
        seen
    };
    let mut by_no_key = false;
    for circle in reach(REST, false) {
        let ways = reach(circle, true);
        assert!(
            ways.contains(&REST) || warned,
            "{name}: caught in {circle}, and nothing says so"
        );
        by_no_key |= !reach(circle, false).contains(&REST);
    }
    let phase = |circle: u32| {
        let out = page.exits.iter().find(|exit| exit.from == circle);
        out.map_or("idle", |exit| exit.phase.as_str())
    };
    for exit in &page.exits {
        if exit.phase != "idle" && phase(exit.to) == "idle" {
            let steps = exit.steps.to_string();
            let ends = exit.end.is_some() || steps.contains("discard") || steps.contains("cancel");
            assert!(ends, "{name}: {exit:?} leaves the recording on");
        }
    }
    by_no_key
}

#[test]
fn own_whatever_is_built_a_recording_ends_and_rest_is_reached() {
    let machines = [
        (KeyPlatform::Macos, KeyboardImplementation::HandyKeys),
        (KeyPlatform::Windows, KeyboardImplementation::Tauri),
        (KeyPlatform::Linux, KeyboardImplementation::HandyKeys),
    ];
    let (mut taken, mut refused) = (0, 0);
    for seed in 0..30 {
        let (platform, library) = machines[seed % machines.len()];
        let mut dice = Dice(seed as u64 + 1);
        let mut page = Page::new(platform, library, Scope::Defaults);
        for step in 0..10 {
            let name = format!("{platform:?}, {seed}/{step}");
            let change = thrown(&mut dice, &page.reads(), &page.known);
            let before = page.settings.clone();
            let tried = edit(&mut page.settings, &page.scope, &change, platform);
            if tried.is_err() {
                refused += 1;
                let as_stored = |settings: &AppSettings| serde_json::to_value(settings).unwrap();
                let same = as_stored(&page.settings) == as_stored(&before);
                assert!(same, "{name}: refused changes nothing");
                continue;
            }
            if tried.is_ok_and(|done| done.undo.is_none()) {
                // It is so already.
                page.settings = before;
                continue;
            }
            taken += 1;
            page.settings = before;
            let read = page.reads();
            let undo = page.make(&change);
            nobody_is_caught(&page.reads(), page.warns(), &name);
            let made = page.settings.clone();
            page.make(&undo);
            assert_eq!(page.reads().exits, read.exits, "{name}: undone\n{change}");
            assert_eq!(page.reads().circle_names, read.circle_names, "{name}");
            page.settings = made;
        }
        // Any keys, pressed and held, in any order: with none down any more
        // the presses alone end the recording and lead to rest. Escape ends
        // every recording, and it is needed only where no key registered
        // meanwhile does.
        let mut keys: Vec<String> = page
            .reads()
            .exits
            .into_iter()
            .filter(|exit| ["press", "release", "time"].contains(&exit.on.as_str()))
            .filter_map(|exit| exit.keys)
            .collect();
        keys.sort();
        keys.dedup();
        let mut desk = page.desk();
        for round in 0..5 {
            for _ in 0..6 {
                let key = dice.one(&keys);
                desk.press(&key);
                desk.until(desk.now + [50, 900][dice.below(2)]);
                desk.release(&key);
            }
            let rests = |desk: &Desk| !desk.records() && desk.circle() == REST;
            let mut tries = 0;
            while !rests(&desk) && tries < 600 {
                let key = dice.one(&keys);
                desk.tap(&key);
                desk.until(desk.now + 1_000);
                tries += 1;
                // "Back to Rest" in the tray's menu, where the picture warns.
                if tries % 20 == 0 && !desk.records() && page.warns() {
                    desk.command(Command::ToRest);
                }
                if desk.records() {
                    let mut given_up = desk.clone();
                    given_up.escape();
                    assert!(!given_up.records(), "{seed}, round {round}: Escape");
                    if tries % 20 == 0 && !a_key_ends_it(&desk) {
                        desk = given_up;
                    }
                }
            }
            let (records, stands) = (desk.records(), desk.circle());
            assert!(
                rests(&desk),
                "{platform:?}, {seed}, round {round}: caught in {stands}, recording {records}\n{:?}",
                page.reads().exits.iter().map(|e| (e.from, &e.on, &e.keys, e.to)).collect::<Vec<_>>()
            );
        }
    }
    assert!(
        taken > 60 && refused > 30,
        "{taken} taken, {refused} refused"
    );
}

// ---- States no key leads back to rest from ----------------------------------

/// A state of the drawing by its circle and how many keys are down there.
type Shown = (u32, usize);

/// Where `view` says that rest is out of reach, by circle and keys down, and
/// where an exit there is missing.
fn out_of_reach(view: &WorkflowView) -> Vec<(Shown, Option<Shown>)> {
    let at = |index: u32| {
        let state = &view.diagram.states[index as usize];
        (state.circle, state.held.len())
    };
    let found = view.no_way_to_rest.iter();
    found.map(|one| (at(one.state), one.mend.map(at))).collect()
}

impl Page {
    fn shows(&self) -> WorkflowView {
        view(&self.settings, &self.scope, self.platform, false).unwrap()
    }

    fn takes_away(&mut self, exit: &str) {
        self.make(&serde_json::json!({ "op": "remove_exit", "exit": exit }));
    }

    /// The exit on `on` out of `from`.
    fn exit_on(&self, from: u32, on: &str) -> String {
        let page = self.reads();
        let mut exits = page.exits.iter();
        let found = exits.find(|exit| exit.from == from && exit.on == on);
        found.expect("an exit").id.clone()
    }

    /// The circle the release leads to out of `from`.
    fn after_release(&self, from: u32) -> u32 {
        let id = self.exit_on(from, "release");
        let page = self.reads();
        page.exits.iter().find(|exit| exit.id == id).unwrap().to
    }
}

/// A key tapped leads to a state of its own, whose last way out is gone: 1,
/// where the key is down, and 2, where it is up. With it 2.
fn tapped_and_left(page: &mut Page) -> (u32, u32) {
    page.make(&several(&[
        press(circle(REST), "ctrl+f7", new(1), None),
        serde_json::json!({ "op": "add_exit", "from": new(1), "on": "release",
            "keys": "ctrl+f7", "to": new(2), "steps": [], "like": null }),
        called(new(2), "Dictate"),
        press(new(2), "ctrl+f7", circle(REST), None),
    ]));
    let down = page.after(REST, "ctrl+f7");
    let up = page.after_release(down);
    let last = page.exit_on(up, "press");
    page.takes_away(&last);
    (down, up)
}

/// `deadEnds.json`: workflows with a state no key leads back to rest from, as
/// the page reads them: those of `states.json` with a box taken away, and a
/// tapped key's.
#[test]
fn the_page_reads_which_states_lack_a_way_back_and_where_it_is_missing() {
    as_in_the_files(read_without_a_way_back);
}

fn read_without_a_way_back() {
    let platform = KeyPlatform::Linux;
    let library = KeyboardImplementation::HandyKeys;
    let mut page = Page::new(platform, library, Scope::Defaults);
    let mut stored = vec![page.settings.clone()];
    for (_, edit) in changes() {
        let edit = filled(&edit, &page.names());
        page.make(&edit);
        stored.push(page.settings.clone());
    }
    let mut written = std::collections::BTreeMap::new();
    let mut write = |name: &str, page: &Page| {
        let read = serde_json::json!({ "view": page.shows(), "editing": page.reads() });
        written.insert(name.to_string(), read);
    };
    // The states the changes add, by their numbers; those that wait for a
    // release before rest have some between them.
    let circles = |settings: &AppSettings| -> Vec<u32> {
        let stored = settings.default_values.as_ref().unwrap().workflow.clone();
        let workflow = Workflow::from_json(&stored.unwrap()).unwrap();
        let workflow = crate::workflow::complete::whole(&workflow);
        let waits = crate::workflow::complete::changing::waits(&workflow);
        let mut circles = workflow.circle_numbers();
        circles.retain(|circle| !waits.contains(circle));
        circles.sort_unstable();
        circles
    };
    let known = circles(&stored[0]);
    let mut added = circles(&stored[5]);
    added.retain(|circle| !known.contains(circle));
    let (first, second) = (added[0], added[1]);
    // An exit can be added in the state itself, for one that only leads
    // there where it leads.
    for (n, gone, expected) in [
        (1, "w2", vec![((first, 0), Some((first, 0)))]),
        (
            5,
            "w2",
            vec![
                ((first, 0), Some((first, 0))),
                ((second, 1), Some((second, 1))),
                ((second, 0), Some((second, 0))),
            ],
        ),
        (
            5,
            "w4",
            vec![
                ((second, 1), Some((second, 1))),
                ((second, 0), Some((second, 0))),
            ],
        ),
    ] {
        page.settings = stored[n].clone();
        page.takes_away(gone);
        assert_eq!(out_of_reach(&page.shows()), expected, "{n} without {gone}");
        write(&format!("{n} {gone}"), &page);
    }
    page.settings = stored[0].clone();
    tapped_and_left(&mut page);
    write("tapped", &page);
    let text = serde_json::to_string(&written).unwrap() + "\n";
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/components/settings/workflow/testdata/deadEnds.json");
    if std::env::var_os("DANYWHERE_WRITE_WORKFLOW_VIEWS").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    assert!(
        std::fs::read_to_string(&path).unwrap_or_default() == text,
        "{} is not what the page reads; write it anew with DANYWHERE_WRITE_WORKFLOW_VIEWS=1",
        path.display()
    );
}

/// The user's workflow (2026-12-27): while the tapped key is down nothing can
/// be added there that leads to rest, since its release has a box and rest
/// has no key down. What is missing is an exit of the state after it; with
/// one, both lead back.
#[test]
fn a_state_that_can_take_no_exit_to_rest_names_the_one_that_can() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let mut page = Page::new(platform, KeyboardImplementation::HandyKeys, Scope::Defaults);
        let (down, up) = tapped_and_left(&mut page);
        assert_eq!(
            out_of_reach(&page.shows()),
            [((down, 1), Some((up, 0))), ((up, 0), Some((up, 0)))],
            "{platform:?}"
        );
        // Its release taken away too, it can be added again where it was.
        let release = page.exit_on(down, "release");
        page.takes_away(&release);
        let itself = ((down, 0), Some((down, 0)));
        assert_eq!(out_of_reach(&page.shows()), [itself], "{platform:?}");
    }
}

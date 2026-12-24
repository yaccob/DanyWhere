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

use super::workflow_states::{everywhere, factory, Desk, WORK};
use super::*;
use crate::append_text::KeyPlatform;
use crate::profile_layers::Scope;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::page::{edit, editing, EditableExit, WorkflowEditing};
use crate::workflow::view::view;
use crate::workflow::{stored, REST};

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

    /// The circle the key that switches leads to, and its two boxes.
    fn state(&self) -> Option<(u32, String, String)> {
        let page = self.reads();
        let switch = page.exits.iter().find(|exit| {
            let keys = exit.keys.as_deref();
            exit.from == REST && matches!(keys, Some("ctrl+f9" | "ctrl+f8"))
        })?;
        let back = page
            .exits
            .iter()
            .find(|exit| exit.from == switch.to && exit.keys == switch.keys)?;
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
    let mut keys = vec![switch.to_string()];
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
    desk.tap(switch);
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

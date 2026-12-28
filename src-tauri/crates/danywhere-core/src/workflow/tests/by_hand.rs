//! The changes the component tests make on the page "Workflow", once with
//! the keyboard and once with the mouse, and what this program makes of each
//! (`src/components/settings/workflow/testdata/byHand.json`): so what those
//! tests find stored is what the core stores, not what a stand-in makes up.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::view::settings_on;
use crate::append_text::KeyPlatform;
use crate::profile_layers::Scope;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::complete::testing::as_in_the_files;
use crate::workflow::view::view;
use crate::workflow::{page, stored};

/// One change: as the page hands it over, or the taking back of an earlier
/// one, by its place.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Change {
    Edit(Value),
    UndoOf(usize),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Step {
    change: Change,
    /// What the page is told, or the refusal's code.
    #[serde(default)]
    told: Value,
    #[serde(default)]
    refused: Option<String>,
    /// What is stored after it, by its checksum (`Hands::states`).
    #[serde(default)]
    state: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Hand {
    /// What stands there before the first change.
    #[serde(default)]
    state: String,
    steps: Vec<Step>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
struct Hands {
    hands: BTreeMap<String, Hand>,
    /// The values a step may hold its own of, the same in every state.
    #[serde(default)]
    parameters: Value,
    /// What the page reads of each state.
    #[serde(default)]
    states: BTreeMap<String, Value>,
}

/// The settings a sequence begins with.
fn begins_with(name: &str) -> AppSettings {
    let mut settings = settings_on(KeyPlatform::Macos);
    settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    match name {
        // Its boxes go one by one until none is left, and come back.
        "factory" => {}
        // A state gets a name and leaves the picture with the box before it.
        "named" => {}
        // From one key that starts and ends, up to several boxes and down
        // again.
        "small" => {
            let mut values = settings.default_values.clone().unwrap();
            values.start_keys.truncate(1);
            values.hold_keys.clear();
            let start = values.start_keys[0].shortcut.clone();
            values.end_keys.retain(|end| end.shortcut == start);
            values.instruction_keys.clear();
            settings.default_values = Some(values);
        }
        "large" => settings.default_values = Some(super::users_keys::users_keys()),
        _ => panic!("no such sequence: {name}"),
    }
    if !["factory", "named"].contains(&name) {
        // Their workflow was never the factory's, whose numbers it would keep.
        settings.default_values.as_mut().unwrap().workflow = None;
    }
    // What is in use is the defaults', as in settings read from the file.
    crate::profile_layers::propagate(&mut settings);
    stored::settle(&mut settings, KeyPlatform::Macos, None);
    settings
}

/// Notes what is stored of the workflow in `settings`, itself and the lists
/// it is written along with, and gives back its checksum. Nothing else, so a
/// new setting changes nothing here. What `known` has of it is taken from
/// there.
fn noted(settings: &AppSettings, hands: &mut Hands, known: &Hands) -> String {
    let platform = KeyPlatform::Macos;
    let values = serde_json::to_value(settings.default_values.as_ref().unwrap()).unwrap();
    let held: Vec<&Value> = ["workflow", "post_process_mode"]
        .iter()
        .chain(&stored::LISTS)
        .map(|field| &values[*field])
        .collect();
    let digest = Sha256::digest(serde_json::to_vec(&held).unwrap());
    let state: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    if let Some(read) = known.states.get(&state) {
        hands.parameters = known.parameters.clone();
        hands.states.insert(state.clone(), read.clone());
        return state;
    }
    let mut editing =
        serde_json::to_value(page::editing(settings, &Scope::Defaults, platform).unwrap()).unwrap();
    hands.parameters = editing["parameters"].take();
    editing.as_object_mut().unwrap().remove("parameters");
    let view = view(settings, &Scope::Defaults, platform, false).unwrap();
    hands
        .states
        .insert(state.clone(), json!({ "view": view, "editing": editing }));
    state
}

/// What the program makes of the changes `asked` for; what the page reads of a
/// state `known` has is taken from there.
fn played(asked: &Hands, known: &Hands) -> Hands {
    let mut out = Hands::default();
    for (name, hand) in &asked.hands {
        let mut settings = begins_with(name);
        let state = noted(&settings, &mut out, known);
        let mut undos: Vec<Option<Value>> = Vec::new();
        let mut steps = Vec::new();
        for step in &hand.steps {
            let edit = match &step.change {
                Change::Edit(edit) => edit.clone(),
                Change::UndoOf(at) => undos[*at].clone().unwrap(),
            };
            let done = page::edit(&mut settings, &Scope::Defaults, &edit, KeyPlatform::Macos);
            stored::settle(&mut settings, KeyPlatform::Macos, None);
            let (told, refused, undo) = match done {
                Ok(done) => (serde_json::to_value(done.told).unwrap(), None, done.undo),
                Err(code) => (Value::Null, Some(code), None),
            };
            undos.push(undo);
            steps.push(Step {
                change: step.change.clone(),
                told,
                refused,
                state: noted(&settings, &mut out, known),
            });
        }
        out.hands.insert(name.clone(), Hand { state, steps });
    }
    out
}

/// The settings after each change of `byHand.json`, each workflow once, by
/// the sequence and the number of the change.
pub(crate) fn settings_after_each_change() -> Vec<(String, AppSettings)> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/components/settings/workflow/testdata/byHand.json");
    let hands: Hands = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    as_in_the_files(|| after_each_change(&hands))
}

fn after_each_change(hands: &Hands) -> Vec<(String, AppSettings)> {
    let mut known = std::collections::BTreeSet::new();
    let mut all = Vec::new();
    for (name, hand) in &hands.hands {
        let mut settings = begins_with(name);
        let mut undos: Vec<Option<Value>> = Vec::new();
        if known.insert(hand.state.clone()) {
            all.push((format!("{name}, before the changes"), settings.clone()));
        }
        for (nr, step) in hand.steps.iter().enumerate() {
            let edit = match &step.change {
                Change::Edit(edit) => edit.clone(),
                Change::UndoOf(at) => undos[*at].clone().unwrap(),
            };
            let done = page::edit(&mut settings, &Scope::Defaults, &edit, KeyPlatform::Macos);
            stored::settle(&mut settings, KeyPlatform::Macos, None);
            undos.push(done.ok().and_then(|done| done.undo));
            if known.insert(step.state.clone()) {
                all.push((format!("{name}, after change {}", nr + 1), settings.clone()));
            }
        }
    }
    all
}

#[test]
fn what_the_component_tests_change_by_hand_is_what_this_program_makes_of_it() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/components/settings/workflow/testdata/byHand.json");
    let text = std::fs::read_to_string(&path).unwrap();
    let kept: Hands = serde_json::from_str(&text).unwrap();
    // The page's recorder asks after each change: only what is new is read then.
    let writing = std::env::var("DANYWHERE_WRITE_WORKFLOW_VIEWS").ok();
    let nothing = Hands::default();
    let known = match writing.as_deref() {
        Some("added") => &kept,
        _ => &nothing,
    };
    let now = as_in_the_files(|| played(&kept, known));
    if writing.is_some() {
        std::fs::write(&path, serde_json::to_string(&now).unwrap() + "\n").unwrap();
        return;
    }
    assert!(
        kept == now,
        "{} is not what the program makes of these changes; write it anew with \
         DANYWHERE_WRITE_WORKFLOW_VIEWS=1",
        path.display()
    );
}

//! The states kept before the settings' schema 6 (`workflows.json`), which
//! know no step that appends what was typed: the update that gives it to the
//! workflows of today gives it to them, so that one brought back later goes
//! on holding back what is typed, and differs only in what a person changed.

use super::*;
use crate::settings::AppSettings;
use crate::workflow::page::previous::WorkflowChanges;
use crate::workflow::stored::at_every_end;
use crate::workflow::stored::tests::typed_meanwhile::{appends, without_the_step};

const APPENDS: &str = "append_typed";
/// The key of the end that changed last.
const LAST: &str = "ctrl+alt+f9";

fn scopes() -> [(Scope, &'static str); 2] {
    [
        (Scope::Defaults, crate::profiles::DEFAULT_PROFILE_ID),
        (profile_scope(), PROFILE),
    ]
}

/// Has the end of `scope` on `keys` press Tab too.
fn tab_at_the_end_on(memory: &MemoryFile, scope: &Scope, keys: &str) {
    let mut ends = page_of(memory, scope).exits.into_iter().filter(|exit| {
        exit.on == "press" && exit.from != 0 && exit.steps[0]["do"] == "stop_recording"
    });
    let end = ends
        .find(|exit| exit.keys.as_deref() == Some(keys))
        .unwrap();
    let mut steps = end.steps;
    let tab = json!({ "do": "send_key", "key": "Tab" });
    steps.as_array_mut().unwrap().push(tab);
    let edit = json!({ "op": "set_steps", "exit": end.id, "steps": steps });
    edited(memory, scope, edit);
}

/// The files of a version before schema 6 with "Forward Typed Keys" as `on`,
/// not read yet by this one: the defaults and a profile have a workflow a
/// person drew, with a second end on [`LAST`], and last a Tab at that one.
fn files_before(on: bool) -> MemoryFile {
    let memory = with_profile();
    let nowhere = |settings: &mut AppSettings| {
        at_every_end(settings, false, platform());
        Ok(())
    };
    crate::settings::update(&memory, nowhere).unwrap();
    // A new installation ends by a second key on macOS alone. The profile
    // follows the defaults until its first change, so it has this one too.
    let first = press_end(&page_of(&memory, &Scope::Defaults));
    let second = json!({ "op": "add_exit", "from": { "circle": first.from }, "on": "press",
        "keys": LAST, "to": { "circle": 0 }, "steps": first.steps, "like": null });
    edited(&memory, &Scope::Defaults, second);
    for (scope, _) in scopes() {
        tab_at_the_end_on(&memory, &scope, first.keys.as_deref().unwrap());
        tab_at_the_end_on(&memory, &scope, LAST);
    }
    let (mut stored, mut kept) = (memory.stored().unwrap(), memory.kept().unwrap());
    // The first state is the lists', which make every end with the step.
    without_the_step(&mut stored);
    without_the_step(&mut kept);
    stored["settings_schema_version"] = json!(5);
    stored["forward_typed_keys"] = json!(on);
    MemoryFile::holding(stored).with_kept(kept)
}

/// What is kept in every layer to be brought back.
fn states(memory: &MemoryFile) -> Value {
    let mut kept = memory.kept().unwrap();
    let layers = kept["layers"].as_object_mut().unwrap();
    for layer in layers.values_mut().filter_map(Value::as_object_mut) {
        layer.retain(|part, _| ["before", "earlier", "older"].contains(&part.as_str()));
    }
    kept
}

/// The workflows in `value`, however deep.
fn workflows(value: &Value) -> Vec<Workflow> {
    match value {
        Value::Object(map) if map.contains_key("exits") => {
            vec![Workflow::from_json(value).unwrap()]
        }
        Value::Object(map) => map.values().flat_map(workflows).collect(),
        Value::Array(all) => all.iter().flat_map(workflows).collect(),
        _ => Vec::new(),
    }
}

fn holds_typed(memory: &MemoryFile, scope: &Scope) -> bool {
    let settings = crate::settings::load(memory);
    let values = values_of(&settings, scope).unwrap();
    let library = settings.keyboard_implementation;
    let hold_ms = settings.hold_threshold_ms;
    crate::workflow::make(&values, hold_ms, platform(), library).holds_typed()
}

#[test]
fn a_state_from_before_the_update_comes_back_with_what_is_typed_appended() {
    let memory = files_before(true);
    for (scope, id) in scopes() {
        let now = state_of(&memory);
        let previous = offered(&memory, &scope);
        let changes = WorkflowChanges {
            keys: vec![LAST.to_string()],
            ..Default::default()
        };
        assert_eq!(previous.as_ref().unwrap().changes, changes, "{id}");

        let undo = brought_back(&memory, &scope).unwrap();
        assert!(appends(&crate::settings::load(&memory), id), "{id}");
        assert!(holds_typed(&memory, &scope), "{id}");
        assert!(holds_typed(&restarted(&memory), &scope), "{id}");

        taken_back(&memory, &undo);
        assert_eq!(state_of(&memory), now, "{id}");
        assert_eq!(offered(&memory, &scope), previous, "{id}");
    }
}

/// `files` with a workflow the lists replaced twice, and one of a newer form,
/// beside the states.
fn with_replaced(files: &MemoryFile) -> MemoryFile {
    let mut kept = files.kept().unwrap();
    let layer = &mut kept["layers"]["default"];
    let drawn = layer["workflow"].clone();
    layer["earlier"] = json!({ "workflow": drawn, "at_ms": 1 });
    layer["older"] = json!([
        { "workflow": drawn, "at_ms": null },
        { "workflow": { "format": 99, "exits_of_a_newer_form": [] }, "at_ms": null },
    ]);
    MemoryFile::holding(files.stored().unwrap()).with_kept(kept)
}

#[test]
fn the_update_appends_what_is_typed_in_every_state_kept_once() {
    let files = with_replaced(&files_before(true));
    let before = states(&files);
    let _ = crate::settings::load(&files);
    let after = states(&files);
    let found = workflows(&after);
    assert_eq!(found.len(), workflows(&before).len());
    assert!(found.len() >= 6, "{}", found.len());
    for exit in found.iter().flat_map(|workflow| &workflow.exits) {
        let steps = serde_json::to_value(&exit.steps).unwrap();
        let steps: Vec<&Value> = steps.as_array().unwrap().iter().collect();
        let appends = steps.iter().filter(|step| step["do"] == APPENDS).count();
        let ends = crate::workflow::ends::ends_a_recording(exit);
        assert_eq!(appends, usize::from(ends), "{steps:?}");
        assert!(!ends || steps.last().unwrap()["do"] == APPENDS, "{steps:?}");
    }
    // Nothing else of them changed.
    let mut without = after.clone();
    without_the_step(&mut without);
    assert_eq!(without, before);

    let (stored, kept, writes) = (files.stored(), files.kept(), files.writes());
    let _ = crate::settings::load(&restarted(&files));
    let again = restarted(&files);
    assert_eq!(
        (again.stored(), again.kept(), again.writes()),
        (stored, kept, 0)
    );
    assert!(writes > 0);

    // A state that has the step already keeps it as it is.
    let mut stored = files.stored().unwrap();
    stored["settings_schema_version"] = json!(5);
    stored["forward_typed_keys"] = json!(true);
    let updated = MemoryFile::holding(stored).with_kept(files.kept().unwrap());
    let _ = crate::settings::load(&updated);
    assert_eq!(states(&updated), after);
}

#[test]
fn a_state_kept_while_typed_keys_were_not_forwarded_stays_as_it_is() {
    let files = files_before(false);
    for files in [&files, &with_replaced(&files)] {
        let before = states(files);
        let _ = crate::settings::load(files);
        assert_eq!(states(files), before);
    }
    for (scope, id) in scopes() {
        brought_back(&files, &scope).unwrap();
        let again = restarted(&files);
        assert!(!appends(&crate::settings::load(&again), id), "{id}");
        assert!(!holds_typed(&again, &scope), "{id}");
    }
}

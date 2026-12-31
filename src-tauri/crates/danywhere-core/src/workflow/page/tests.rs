//! The page's changes as the window hands them over, stored through
//! `settings::update`, and what the page reads to offer them.

use serde_json::json;

use super::*;
use crate::settings::testing::MemoryFile;

fn platform() -> KeyPlatform {
    crate::settings::system_platform()
}

/// What is recorded on the first way to `state`, as the tests ask for a box by
/// it ([`EditableExit::phase`]).
pub(super) fn phase_of(workflow: &Workflow, state: u32) -> String {
    use crate::workflow::keys_at::StatePhase;
    let phase = crate::workflow::phases_of(workflow).get(&state).copied();
    let phase = phase.map_or(StatePhase::Idle, StatePhase::from);
    format!("{phase:?}").to_lowercase()
}

/// Whether `circle` is rest, or only waits for the keys still down to go up
/// before it, as every end of a complete workflow by a press does.
fn rests(exits: &[EditableExit], circle: u32) -> bool {
    let mut out = exits.iter().filter(|exit| exit.from == circle).peekable();
    circle == 0
        || out.peek().is_some()
            && out.all(|exit| {
                exit.on == "release" && exit.steps == json!([]) && rests(exits, exit.to)
            })
}

/// The defaults' exit that ends a running recording with a press.
fn press_end(editing: &WorkflowEditing) -> EditableExit {
    editing
        .exits
        .iter()
        .find(|exit| {
            exit.on == "press"
                && exit.from != 0
                && rests(&editing.exits, exit.to)
                && exit.steps[0]["do"] == json!("stop_recording")
        })
        .cloned()
        .unwrap()
}

fn fresh() -> MemoryFile {
    let memory = MemoryFile::holding(json!({}));
    let _ = crate::settings::load(&memory);
    memory
}

fn page_of(memory: &MemoryFile, scope: &Scope) -> WorkflowEditing {
    editing(&crate::settings::load(memory), scope, platform()).unwrap()
}

/// [`edit`] as the tests here make their changes. What they say of an end on
/// a key of its own holds for one Linux wouldn't take too: there it comes as
/// from another computer (`unheard_ends` holds what the page itself says).
fn edit_anywhere(
    settings: &mut AppSettings,
    scope: &Scope,
    change: &Value,
) -> Result<WorkflowEdited, String> {
    match edit(settings, scope, change, platform()) {
        Err(code) if code.starts_with(crate::workflow::view::END_NOT_ON_LINUX) => {
            let edit = serde_json::from_value(change.clone()).unwrap();
            let before = settings.clone();
            let done = stored::edit_layer(settings, layer_id(scope), &edit, platform());
            let done = done.map_err(|refused| refused.code)?;
            let undo = done.undo.map(|undo| {
                let undo = serde_json::to_value(undo).unwrap();
                since::noted_once_stored(undo, &before, settings, layer_id(scope), platform())
            });
            Ok(WorkflowEdited {
                told: done.told,
                undo,
            })
        }
        done => done,
    }
}

fn change(memory: &MemoryFile, scope: &Scope, change: Value) -> Result<WorkflowEdited, String> {
    let mut out = None;
    crate::settings::update(memory, |settings| {
        out = Some(edit_anywhere(settings, scope, &change)?);
        Ok(())
    })?;
    Ok(out.unwrap())
}

#[test]
fn the_page_offers_the_stored_workflow_s_exits_as_they_run() {
    let memory = fresh();
    let page = page_of(&memory, &Scope::Defaults);
    assert!(page.editable);
    assert!(page.runs);
    assert!(!page.changed);
    assert_eq!(page.circles[0], 0);
    assert!(page
        .exits
        .iter()
        .any(|exit| exit.from == 0 && exit.on == "press"));
    assert!(page.exits.iter().any(|exit| exit.on == "command"));
    let end = press_end(&page);
    assert!(end.steps.as_array().is_some_and(|steps| !steps.is_empty()));
}

#[test]
fn a_change_from_the_page_is_stored_at_once_and_its_undo_brings_it_back() {
    let memory = fresh();
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    let done = change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_event", "exit": end.id, "on": "press", "keys": "f5" }),
    )
    .unwrap();
    assert_eq!(done.told, Told::Changed);
    let page = page_of(&memory, &Scope::Defaults);
    let now = page.exits.iter().find(|exit| exit.id == end.id).unwrap();
    assert_eq!(now.keys.as_deref(), Some("f5"));
    assert!(page.runs, "a changed workflow without an error runs");
    let undone = change(&memory, &Scope::Defaults, done.undo.unwrap()).unwrap();
    assert_eq!(undone.told, Told::Changed);
    let page = page_of(&memory, &Scope::Defaults);
    let back = page.exits.iter().find(|exit| exit.id == end.id).unwrap();
    assert_eq!(back.keys, end.keys);
}

#[test]
fn a_refused_change_says_its_code_and_stores_nothing() {
    let memory = fresh();
    let before = crate::settings::load(&memory);
    let refused = change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_hold_ms", "ms": 10 }),
    )
    .unwrap_err();
    assert_eq!(refused, "hold-time-out-of-range:50-3000");
    let unreadable =
        change(&memory, &Scope::Defaults, json!({ "op": "rings_a_bell" })).unwrap_err();
    assert!(unreadable.starts_with("unreadable:"), "{unreadable}");
    let gone = change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "remove_exit", "exit": "no_such_exit" }),
    )
    .unwrap_err();
    assert_eq!(gone, "exit-not-found:no_such_exit");
    assert_eq!(
        serde_json::to_value(crate::settings::load(&memory)).unwrap(),
        serde_json::to_value(before).unwrap()
    );
}

#[test]
fn the_hold_time_changes_in_the_workflow_alone() {
    let memory = fresh();
    let threshold = crate::settings::load(&memory).hold_threshold_ms;
    change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_hold_ms", "ms": 700 }),
    )
    .unwrap();
    let page = page_of(&memory, &Scope::Defaults);
    assert_eq!(page.hold_ms, 700);
    assert!(page.changed);
    assert_eq!(crate::settings::load(&memory).hold_threshold_ms, threshold);
}

#[test]
fn an_exit_added_like_an_end_does_what_it_does_and_runs() {
    let memory = fresh();
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    let done = change(
        &memory,
        &Scope::Defaults,
        json!({
            "op": "add_exit",
            "from": { "circle": end.from },
            "on": "press",
            "keys": "f6",
            "to": { "circle": 0 },
            "steps": end.steps,
            "like": end.id,
        }),
    )
    .unwrap();
    assert_eq!(done.told, Told::Changed);
    let page = page_of(&memory, &Scope::Defaults);
    assert!(page.runs);
    let added = page
        .exits
        .iter()
        .find(|exit| exit.keys.as_deref() == Some("f6"))
        .unwrap();
    assert_eq!(added.steps, end.steps);
}

#[test]
fn the_starting_picture_of_the_defaults_is_the_factory_s() {
    let memory = fresh();
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_event", "exit": end.id, "on": "press", "keys": "f5" }),
    )
    .unwrap();
    let factory = crate::settings::load(&fresh()).default_values.unwrap();
    crate::settings::update(&memory, |settings| {
        start_over(settings, &Scope::Defaults, &factory, platform())
    })
    .unwrap();
    let page = page_of(&memory, &Scope::Defaults);
    assert!(!page.changed);
    assert_eq!(page.exits, page_of(&fresh(), &Scope::Defaults).exits);
}

#[test]
fn a_profile_that_follows_the_defaults_shows_their_workflow() {
    let memory = fresh();
    crate::settings::update(&memory, |settings| {
        let values = settings.default_values.clone().unwrap();
        settings.profiles.push(crate::profiles::Profile::new(
            "profile_1795300000001",
            "Follows",
            values,
        ));
        Ok(())
    })
    .unwrap();
    let scope = Scope::Profile {
        id: "profile_1795300000001".to_string(),
    };
    let page = page_of(&memory, &scope);
    assert!(page.editable);
    assert_eq!(page.exits, page_of(&memory, &Scope::Defaults).exits);
    let gone = Scope::Profile {
        id: "profile_gone".to_string(),
    };
    assert!(editing(&crate::settings::load(&memory), &gone, platform()).is_none());
}

/// The keys of the whole app's shortcuts and of cancel in `settings`,
/// each with its binding id, where it has keys.
fn shortcuts_beside_the_workflow(settings: &crate::settings::AppSettings) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = crate::app_keys::APP_BINDINGS
        .iter()
        .chain(["cancel"].iter())
        .filter_map(|id| {
            let keys = settings
                .bindings
                .get(*id)?
                .current_binding
                .trim()
                .to_string();
            (!keys.is_empty()).then(|| (id.to_string(), keys))
        })
        .collect();
    out.sort();
    out
}

/// A start at rest on `keys` with its end on the same keys.
fn own_start_on(end: &EditableExit, keys: &str) -> Value {
    json!({
        "op": "several",
        "edits": [
            {
                "op": "add_exit",
                "from": { "circle": 0 },
                "on": "press",
                "keys": keys,
                "to": { "new": 1 },
                "steps": [{ "do": "start_recording" }],
            },
            {
                "op": "add_exit",
                "from": { "new": 1 },
                "on": "press",
                "keys": keys,
                "to": { "circle": 0 },
                "steps": end.steps,
                "like": end.id,
            },
        ],
    })
}

/// An end added on `keys` in the circle `end` leaves, doing what it does.
fn end_on(end: &EditableExit, keys: &str) -> Value {
    json!({
        "op": "add_exit",
        "from": { "circle": end.from },
        "on": "press",
        "keys": keys,
        "to": { "circle": 0 },
        "steps": end.steps,
        "like": end.id,
    })
}

#[test]
fn a_key_of_a_whole_app_shortcut_or_of_cancel_is_refused_and_nothing_is_stored() {
    let memory = fresh();
    let settings = crate::settings::load(&memory);
    let taken = shortcuts_beside_the_workflow(&settings);
    assert!(
        taken.iter().any(|(id, _)| id == "cancel") && taken.len() >= 4,
        "{taken:?}"
    );
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    let before = serde_json::to_value(&settings).unwrap();
    for (id, keys) in &taken {
        for edit in [own_start_on(&end, keys), end_on(&end, keys)] {
            let refused = change(&memory, &Scope::Defaults, edit.clone())
                .expect_err(&format!("{id} on {keys}: {edit}"));
            assert!(
                refused.starts_with(&format!("key-of-shortcut:{id}:")),
                "{id} on {keys}: {refused}"
            );
            assert_eq!(
                serde_json::to_value(crate::settings::load(&memory)).unwrap(),
                before,
                "{id} on {keys}: nothing is stored"
            );
        }
    }
}

#[test]
fn in_a_profile_too_a_key_of_a_whole_app_shortcut_is_refused() {
    let memory = fresh();
    crate::settings::update(&memory, |settings| {
        let values = settings.default_values.clone().unwrap();
        settings.profiles.push(crate::profiles::Profile::new(
            "profile_1795300000001",
            "Own",
            values,
        ));
        Ok(())
    })
    .unwrap();
    let scope = Scope::Profile {
        id: "profile_1795300000001".to_string(),
    };
    let settings = crate::settings::load(&memory);
    let (id, keys) = shortcuts_beside_the_workflow(&settings)
        .into_iter()
        .find(|(id, _)| id == crate::app_keys::PASTE_LAST_BINDING)
        .unwrap();
    let end = press_end(&page_of(&memory, &scope));
    let refused = change(&memory, &scope, end_on(&end, &keys)).unwrap_err();
    assert!(
        refused.starts_with(&format!("key-of-shortcut:{id}:")),
        "{refused}"
    );
    let changed = change(
        &memory,
        &scope,
        json!({ "op": "set_event", "exit": end.id, "on": "press", "keys": keys }),
    )
    .unwrap_err();
    assert!(
        changed.starts_with(&format!("key-of-shortcut:{id}:")),
        "{changed}"
    );
}

#[test]
fn a_free_key_is_still_taken_beside_the_whole_app_s_shortcuts() {
    let memory = fresh();
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    change(&memory, &Scope::Defaults, own_start_on(&end, "ctrl+f9")).unwrap();
    change(&memory, &Scope::Defaults, end_on(&end, "ctrl+f10")).unwrap();
    assert!(page_of(&memory, &Scope::Defaults).runs);
}

/// A profile with two end shortcuts of its own, "f7" and "f6", beside the
/// defaults'.
fn with_own_entries(memory: &MemoryFile) -> Scope {
    crate::settings::update(memory, |settings| {
        let values = settings.default_values.clone().unwrap();
        settings.profiles.push(crate::profiles::Profile::new(
            "profile_1795300000001",
            "Own",
            values,
        ));
        Ok(())
    })
    .unwrap();
    let scope = Scope::Profile {
        id: "profile_1795300000001".to_string(),
    };
    crate::settings::update(memory, |settings| {
        let values = crate::profiles::default_values(settings);
        let mut ends = serde_json::to_value(&values.end_keys).unwrap();
        for (id, keys) in [("end_1795307930035", "f7"), ("end_1795307930036", "f6")] {
            let mut own = ends[0].clone();
            own["id"] = json!(id);
            own["shortcut"] = json!(keys);
            ends.as_array_mut().unwrap().push(own);
        }
        crate::profile_layers::set_value(settings, &scope, "end_keys", ends)
    })
    .unwrap();
    scope
}

#[test]
fn the_page_knows_how_many_own_entries_a_profile_s_starting_picture_takes_away() {
    let memory = fresh();
    let scope = with_own_entries(&memory);
    let page = serde_json::to_value(page_of(&memory, &scope)).unwrap();
    assert_eq!(page["own_entries"], json!(2), "two of its own");
    let defaults = serde_json::to_value(page_of(&memory, &Scope::Defaults)).unwrap();
    assert_eq!(defaults["own_entries"], json!(0));
    crate::settings::update(&memory, |settings| {
        start_over(settings, &scope, &factory_values(), platform())
    })
    .unwrap();
    let after = serde_json::to_value(page_of(&memory, &scope)).unwrap();
    assert_eq!(
        after["own_entries"],
        json!(0),
        "gone with the starting picture"
    );
}

#[test]
fn the_defaults_starting_picture_comes_back_whatever_keys_the_lists_hold_now() {
    let memory = fresh();
    let factory = crate::settings::load(&fresh()).default_values.unwrap();
    let start = factory.start_keys[0].shortcut.clone();
    let hold = factory.hold_keys[0].shortcut.clone();
    // The start shortcut and the ends on its keys moved to "f8", the hold
    // shortcut to the start's keys, as a stored file may hold them: each
    // list set alone to the factory's would meet the others as they are
    // (on Linux a start needs an end on its keys, `start_keys::still_starts`).
    crate::settings::update(&memory, |settings| {
        let mut defaults = settings.default_values.clone().unwrap();
        for end in defaults.end_keys.iter_mut() {
            if crate::key_sides::identical_press(&end.shortcut, &start) {
                end.shortcut = "f8".to_string();
            }
        }
        defaults.start_keys[0].shortcut = "f8".to_string();
        defaults.hold_keys[0].shortcut = start.clone();
        defaults.apply_to(settings);
        settings.default_values = Some(defaults);
        Ok(())
    })
    .unwrap();
    let swapped = crate::profiles::default_values(&crate::settings::load(&memory));
    assert_eq!(swapped.start_keys[0].shortcut, "f8");
    assert_eq!(swapped.hold_keys[0].shortcut, start);
    crate::settings::update(&memory, |settings| {
        start_over(settings, &Scope::Defaults, &factory, platform())
    })
    .expect("the factory's lists are set together");
    let back = crate::profiles::default_values(&crate::settings::load(&memory));
    assert_eq!(back.start_keys[0].shortcut, start);
    assert_eq!(back.hold_keys[0].shortcut, hold);
    assert_eq!(
        page_of(&memory, &Scope::Defaults).exits,
        page_of(&fresh(), &Scope::Defaults).exits
    );
}

mod beside;
mod defaults;
mod drawn_entries;
mod editor_review;
mod faults;
mod missing_end;
mod no_library;
mod numbers;
mod plain_cases;
mod previous;
mod shared_release;
mod taking_away;
mod to_be_continued;
mod undone_form;
mod unheard_ends;
mod verbatim;

/// The entry of the lists an exit of `page` stands for, by list and id.
fn entries_of(page: &WorkflowEditing) -> Vec<(String, String, String)> {
    page.exits
        .iter()
        .filter_map(|exit| {
            let entry = exit.entry.as_ref()?;
            Some((exit.id.clone(), entry.list.clone(), entry.id.clone()))
        })
        .collect()
}

/// A fresh file whose layers post-process "On Request", so that the
/// instruction shortcuts and the ends' post-processing are in the workflow.
fn on_request() -> MemoryFile {
    let memory = fresh();
    crate::settings::update(&memory, |settings| {
        let on_request = crate::settings::PostProcessMode::WithInstructionKey;
        settings.post_process_mode = on_request;
        if let Some(defaults) = settings.default_values.as_mut() {
            defaults.post_process_mode = on_request;
        }
        Ok(())
    })
    .unwrap();
    memory
}

#[test]
fn an_end_names_the_entry_of_the_lists_its_name_is_kept_in() {
    let memory = on_request();
    let settings = crate::settings::load(&memory);
    let values = ProfileValues::from_settings(&settings);
    let page = page_of(&memory, &Scope::Defaults);
    let entries = entries_of(&page);
    // Every end, hold and instruction shortcut is named by an ending exit.
    for (list, keys) in [
        ("end_keys", &values.end_keys),
        ("hold_keys", &values.hold_keys),
        ("instruction_keys", &values.instruction_keys),
    ] {
        for key in keys.iter().filter(|key| !key.shortcut.trim().is_empty()) {
            assert!(
                entries.iter().any(|(_, l, id)| l == list && id == &key.id),
                "{list} {} named by no exit: {entries:?}",
                key.id
            );
        }
    }
    // Only exits that end a recording name one; a start or a cut doesn't.
    for exit in &page.exits {
        let ends = rests(&page.exits, exit.to) && exit.steps[0]["do"] == json!("stop_recording");
        if exit.entry.is_some() {
            assert!(ends, "exit {} names an entry but ends nothing", exit.id);
        }
    }
    // The ends a dictation reads alike name the same entry.
    for a in &page.exits {
        for b in &page.exits {
            if a.end.is_some() && a.end == b.end {
                assert_eq!(a.entry, b.entry, "{} and {}", a.id, b.id);
            }
        }
    }
}

#[test]
fn a_prompt_chosen_for_an_end_s_post_processing_is_stored_and_runs() {
    let memory = on_request();
    let page = page_of(&memory, &Scope::Defaults);
    let end = press_end(&page);
    // Its post-processing with a prompt of its own, right after the
    // recognition, whether it post-processed before or not.
    let mut with_prompt: Vec<Value> = Vec::new();
    for step in end.steps.as_array().unwrap() {
        if step["do"] == json!("post_process") {
            continue;
        }
        with_prompt.push(step.clone());
        if step["do"] == json!("recognize") {
            with_prompt.push(json!({ "do": "post_process", "prompt_id": "prompt_mail" }));
        }
    }
    let done = change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_steps_of_end", "exit": end.id, "steps": with_prompt }),
    )
    .unwrap();
    assert_eq!(done.told, Told::Changed);
    let page = page_of(&memory, &Scope::Defaults);
    assert!(page.runs);
    let now = page.exits.iter().find(|exit| exit.id == end.id).unwrap();
    assert!(now.steps.as_array().unwrap().iter().any(|step| {
        step["do"] == json!("post_process") && step["prompt_id"] == json!("prompt_mail")
    }));
    // Back to the default: no prompt stays stored.
    let without: Vec<Value> = now
        .steps
        .as_array()
        .unwrap()
        .iter()
        .map(|step| {
            let mut step = step.clone();
            step.as_object_mut().unwrap().remove("prompt_id");
            step
        })
        .collect();
    change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_steps_of_end", "exit": end.id, "steps": without }),
    )
    .unwrap();
    let page = page_of(&memory, &Scope::Defaults);
    let now = page.exits.iter().find(|exit| exit.id == end.id).unwrap();
    assert!(now
        .steps
        .as_array()
        .unwrap()
        .iter()
        .all(|step| step.get("prompt_id").is_none()));
}

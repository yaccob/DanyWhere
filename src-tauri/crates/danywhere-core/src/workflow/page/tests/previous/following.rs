//! Whether a profile follows the defaults' workflow or has its own: every
//! change made in it holds, and it comes to a workflow of its own or back
//! to the defaults' only by what the person did, as the page says.

use super::*;
use crate::workflow::model::Workflow;

/// What `scope` runs, whatever its exits and circles are called.
fn workflow_in(memory: &MemoryFile, scope: &Scope) -> Value {
    values_of(&crate::settings::load(memory), scope)
        .unwrap()
        .workflow
        .unwrap()
}

fn same(a: &Value, b: &Value) -> bool {
    crate::workflow::stored::same_workflow(a, b)
}

/// What the page says of the profile.
fn says_it_follows(memory: &MemoryFile) -> bool {
    let settings = crate::settings::load(memory);
    crate::workflow::view::view(&settings, &profile_scope(), platform(), false)
        .unwrap()
        .follows_defaults
}

/// The workflow the profile's lists make.
fn of_the_lists(memory: &MemoryFile) -> Workflow {
    let settings = crate::settings::load(memory);
    crate::workflow::from_lists(
        &values_of(&settings, &profile_scope()).unwrap(),
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    )
    .workflow
}

/// The exit of the running recording's end in `scope`, by the page.
fn end_in(memory: &MemoryFile, scope: &Scope) -> EditableExit {
    press_end(&page_of(memory, scope))
}

/// Another key for `exit` alone.
fn key_of(exit: &EditableExit, keys: &str) -> Value {
    json!({ "op": "set_event", "exit": exit.id, "on": "press", "keys": keys })
}

fn hold_exit_in(memory: &MemoryFile, scope: &Scope) -> Option<EditableExit> {
    page_of(memory, scope)
        .exits
        .into_iter()
        .find(|exit| exit.on == "time")
}

const SECOND_END: &str = "end_1795307930035";

/// A following profile, and a second end in the defaults, on F6.
fn with_second_end() -> MemoryFile {
    let memory = with_profile();
    end_in_the_list(&memory, &Scope::Defaults, SECOND_END, "f6");
    memory
}

/// The steps of the running recording's end with a key typed after them,
/// or without.
fn steps_with_key(steps: &Value, typed: bool) -> Value {
    let mut steps = steps.as_array().unwrap().clone();
    steps.retain(|step| step["do"] != json!("send_key"));
    if typed {
        steps.push(json!({ "do": "send_key", "key": "Enter" }));
    }
    Value::Array(steps)
}

fn defaults_hold(memory: &MemoryFile) -> u32 {
    page_of(memory, &Scope::Defaults).hold_ms
}

#[test]
fn a_hold_time_set_in_a_following_profile_holds_though_the_lists_say_it_too() {
    let memory = with_profile();
    let lists = crate::settings::load(&memory).hold_threshold_ms as u32;
    hold_ms(&memory, &Scope::Defaults, 600);
    assert!(says_it_follows(&memory));
    let done = hold_ms(&memory, &profile_scope(), lists);
    assert_eq!(done.told, Told::Changed);
    for memory in [&memory, &restarted(&memory)] {
        assert_eq!(page_of(memory, &profile_scope()).hold_ms, lists);
        assert_eq!(defaults_hold(memory), 600);
        assert!(!says_it_follows(memory));
        assert!(page_of(memory, &profile_scope()).runs);
    }
    // And it stays through a change of the defaults.
    hold_ms(&memory, &Scope::Defaults, 700);
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, lists);
}

/// One thing the lists and the workflow both say: how the page changes it
/// in a layer, and back to what the lists say.
type Change = fn(&MemoryFile, &Scope) -> Value;

#[test]
fn whatever_the_lists_say_too_set_back_in_a_following_profile_holds() {
    let changes: [(&str, Change, Change); 6] = [
        (
            "the key",
            |memory, scope| key_of(&end_in(memory, scope), "f9"),
            |memory, scope| {
                let lists = of_the_lists(memory);
                let end = end_in(memory, scope);
                let was = lists.exits.iter().find(|exit| exit.id == end.id).unwrap();
                key_of(&end, was.keys.as_deref().unwrap())
            },
        ),
        (
            "the steps at the end",
            |memory, scope| {
                let end = end_in(memory, scope);
                json!({ "op": "set_steps_of_end", "exit": end.id,
                    "steps": steps_with_key(&end.steps, true) })
            },
            |memory, scope| {
                let end = end_in(memory, scope);
                json!({ "op": "set_steps_of_end", "exit": end.id,
                    "steps": steps_with_key(&end.steps, false) })
            },
        ),
        (
            "a hold time of its own",
            |memory, scope| match hold_exit_in(memory, scope) {
                Some(exit) => json!({ "op": "set_exit_ms", "exit": exit.id, "ms": 900 }),
                None => json!({ "op": "set_hold_ms", "ms": 900 }),
            },
            |memory, scope| match hold_exit_in(memory, scope) {
                Some(exit) => json!({ "op": "set_exit_ms", "exit": exit.id, "ms": null }),
                None => json!({ "op": "set_hold_ms",
                    "ms": crate::settings::load(memory).hold_threshold_ms }),
            },
        ),
        (
            "press or release",
            |memory, scope| {
                let end = end_in(memory, scope);
                json!({ "op": "several", "edits": [
                    { "op": "add_exit", "from": { "circle": end.from }, "on": "press",
                      "keys": "f10", "to": { "new": 0 }, "steps": [] },
                    { "op": "add_exit", "from": { "new": 0 }, "on": "release",
                      "keys": "f10", "to": { "circle": 0 }, "steps": end.steps,
                      "like": end.id },
                ] })
            },
            |memory, scope| {
                let added = page_of(memory, scope)
                    .exits
                    .into_iter()
                    .find(|exit| exit.on == "press" && exit.keys.as_deref() == Some("f10"))
                    .unwrap();
                json!({ "op": "remove_exit", "exit": added.id })
            },
        ),
        (
            "the pieces at the end",
            |memory, scope| {
                json!({ "op": "set_pieces_of_end", "exit": end_in(memory, scope).id,
                    "pieces": { "text": { "along": false } } })
            },
            |memory, scope| {
                json!({ "op": "set_pieces_of_end", "exit": end_in(memory, scope).id,
                    "pieces": null })
            },
        ),
        (
            "earlier dictations",
            |memory, scope| {
                json!({ "op": "set_earlier_dictations",
                    "value": !page_of(memory, scope).defaults.earlier_dictations })
            },
            |memory, scope| {
                json!({ "op": "set_earlier_dictations",
                    "value": !page_of(memory, scope).defaults.earlier_dictations })
            },
        ),
    ];
    let mut lost = Vec::new();
    for (what, change, back) in changes {
        let memory = with_second_end();
        let lists = workflow_in(&memory, &profile_scope());
        edited(&memory, &Scope::Defaults, change(&memory, &Scope::Defaults));
        let defaults = workflow_in(&memory, &Scope::Defaults);
        assert!(!same(&defaults, &lists), "{what}: the defaults changed");
        let edit = back(&memory, &profile_scope());
        let told = edited(&memory, &profile_scope(), edit).told;
        assert_ne!(told, Told::Unchanged, "{what}");
        let memory = restarted(&memory);
        if !same(&workflow_in(&memory, &profile_scope()), &lists) || says_it_follows(&memory) {
            lost.push(what);
        }
        assert!(
            same(&workflow_in(&memory, &Scope::Defaults), &defaults),
            "{what}: the defaults stay"
        );
    }
    assert_eq!(lost, Vec::<&str>::new(), "set and not kept");
}

#[test]
fn a_time_limit_at_a_step_set_back_in_a_following_profile_holds() {
    let memory = with_second_end();
    crate::settings::update(&memory, |settings| {
        let mut ends = crate::profiles::default_values(settings).end_keys;
        ends.last_mut().unwrap().post_processes = true;
        let mode = serde_json::to_value(PostProcessMode::WithInstructionKey).unwrap();
        crate::profile_layers::set_value(settings, &Scope::Defaults, "post_process_mode", mode)?;
        let ends = serde_json::to_value(ends).unwrap();
        crate::profile_layers::set_value(settings, &Scope::Defaults, "end_keys", ends)
    })
    .unwrap();
    let lists = workflow_in(&memory, &profile_scope());
    let limit = |scope: &Scope, limit: Option<u32>| {
        let is_post_processing = |step: &Value| step["do"] == json!("post_process");
        let end = page_of(&memory, scope).exits.into_iter().find(|exit| {
            let steps = exit.steps.as_array().unwrap();
            exit.keys.as_deref() == Some("f6") && steps.iter().any(is_post_processing)
        });
        let end = end.expect("an end that post-processes");
        let mut steps = end.steps.clone();
        for step in steps.as_array_mut().unwrap() {
            if is_post_processing(step) {
                let step = step.as_object_mut().unwrap();
                step.remove("values");
                if let Some(secs) = limit {
                    step.insert(
                        "values".to_string(),
                        json!({ "post_process_timeout_secs": secs }),
                    );
                }
            }
        }
        let edit = json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps });
        assert_eq!(edited(&memory, scope, edit).told, Told::Changed);
    };
    limit(&Scope::Defaults, Some(42));
    let defaults = workflow_in(&memory, &Scope::Defaults);
    assert!(!same(&defaults, &lists));
    limit(&profile_scope(), None);
    let memory = restarted(&memory);
    assert!(same(&workflow_in(&memory, &profile_scope()), &lists));
    assert!(!says_it_follows(&memory));
    assert!(same(&workflow_in(&memory, &Scope::Defaults), &defaults));
}

#[test]
fn a_name_given_in_a_following_profile_holds_and_keeps_the_defaults_workflow_there() {
    let memory = with_profile();
    named(&memory, &Scope::Defaults, "In the defaults");
    hold_ms(&memory, &Scope::Defaults, 600);
    named(&memory, &profile_scope(), "Here");
    assert_eq!(name_of(&memory, &profile_scope()), "Here");
    assert_eq!(name_of(&memory, &Scope::Defaults), "In the defaults");
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 600);
    assert!(!says_it_follows(&memory));
}

#[test]
fn a_workflow_of_its_own_that_only_equals_the_defaults_is_said_to_be_its_own() {
    let memory = with_profile();
    hold_ms(&memory, &profile_scope(), 600);
    hold_ms(&memory, &Scope::Defaults, 600);
    let defaults = workflow_in(&memory, &Scope::Defaults);
    assert!(same(&workflow_in(&memory, &profile_scope()), &defaults));
    assert!(!says_it_follows(&memory), "it has its own");
    hold_ms(&memory, &Scope::Defaults, 700);
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 600);
    assert!(!says_it_follows(&memory));
}

#[test]
fn a_workflow_of_its_own_set_to_what_the_defaults_say_stays_its_own() {
    let memory = with_profile();
    let lists = defaults_hold(&memory);
    hold_ms(&memory, &profile_scope(), 400);
    hold_ms(&memory, &profile_scope(), lists);
    assert!(!says_it_follows(&memory));
    let memory = restarted(&memory);
    hold_ms(&memory, &Scope::Defaults, 600);
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, lists);
    // The starting picture makes it follow again.
    started_over(&memory, &profile_scope());
    assert!(says_it_follows(&memory));
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 600);
}

#[test]
fn undoing_the_change_that_gave_a_profile_its_own_workflow_makes_it_follow_again() {
    // Beside a changed workflow of the defaults, and one that changes
    // between the change and its undo.
    let memory = with_profile();
    hold_ms(&memory, &Scope::Defaults, 600);
    let before = state_of(&memory);
    let done = hold_ms(&memory, &profile_scope(), 400);
    edited(&memory, &profile_scope(), done.undo.unwrap());
    assert_eq!(state_of(&memory), before);
    assert!(says_it_follows(&memory));
    assert_eq!(offered(&memory, &profile_scope()), None);
    let done = hold_ms(&memory, &profile_scope(), 400);
    hold_ms(&memory, &Scope::Defaults, 700);
    edited(&memory, &profile_scope(), done.undo.unwrap());
    assert!(says_it_follows(&memory));
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 700);
}

/// The key of the defaults' second end ([`with_second_end`]), renamed in
/// every exit, which the lists take along.
fn renamed(from: &str, to: &str) -> Value {
    json!({ "op": "rename_key", "from": from, "to": to })
}

fn has_key(memory: &MemoryFile, scope: &Scope, keys: &str) -> bool {
    let exits = page_of(memory, scope).exits;
    exits.iter().any(|exit| exit.keys.as_deref() == Some(keys))
}

#[test]
fn undoing_a_key_renamed_in_a_following_profile_makes_it_follow_again() {
    let memory = with_second_end();
    let before = state_of(&memory);
    let done = edited(&memory, &profile_scope(), renamed("f6", "f9"));
    assert!(!says_it_follows(&memory));
    assert_eq!(page_of(&memory, &profile_scope()).own_entries, 1);
    edited(&memory, &profile_scope(), done.undo.unwrap());
    assert_eq!(state_of(&memory), before);
    edited(&memory, &Scope::Defaults, renamed("f6", "f8"));
    assert!(has_key(&memory, &profile_scope(), "f8"));
    assert!(!has_key(&memory, &profile_scope(), "f6"));
}

#[test]
fn undoing_a_renamed_key_couples_only_the_entry_the_change_took() {
    // The profile has an end of its own beside it.
    let memory = with_second_end();
    end_in_the_list(&memory, &profile_scope(), "end_1795307930036", "f7");
    let before = state_of(&memory);
    let done = edited(&memory, &profile_scope(), renamed("f6", "f9"));
    assert_eq!(page_of(&memory, &profile_scope()).own_entries, 2);
    edited(&memory, &profile_scope(), done.undo.unwrap());
    assert_eq!(state_of(&memory), before);
}

#[test]
fn a_name_given_after_the_change_stays_when_the_change_is_undone() {
    let memory = with_second_end();
    let done = edited(&memory, &profile_scope(), renamed("f6", "f9"));
    let name = |memory: &MemoryFile| {
        let settings = crate::settings::load(memory);
        let ends = values_of(&settings, &profile_scope()).unwrap().end_keys;
        ends.into_iter().find(|end| end.id == SECOND_END).unwrap()
    };
    let mut end = name(&memory);
    end.name = "Given since".to_string();
    crate::settings::update(&memory, |settings| {
        let end = serde_json::to_value(end).unwrap();
        crate::profile_layers::set_entry(settings, &profile_scope(), "end_keys", SECOND_END, end)
    })
    .unwrap();
    edited(&memory, &profile_scope(), done.undo.unwrap());
    assert_eq!(name(&memory).name, "Given since");
    assert_eq!(name(&memory).shortcut, "f6");
    assert!(!says_it_follows(&memory));
}

#[test]
fn an_end_of_its_own_taken_away_in_the_diagram_leaves_the_profile_its_own_workflow() {
    let memory = with_profile();
    let lists = defaults_hold(&memory);
    end_in_the_list(&memory, &profile_scope(), "end_1795307930036", "f7");
    hold_ms(&memory, &Scope::Defaults, 600);
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, lists);
    let before = state_of(&memory);
    let gone: Vec<Value> = page_of(&memory, &profile_scope())
        .exits
        .into_iter()
        .filter(|exit| exit.keys.as_deref() == Some("f7"))
        .map(|exit| json!({ "op": "remove_exit", "exit": exit.id }))
        .collect();
    let gone = json!({ "op": "several", "edits": gone });
    let done = edited(&memory, &profile_scope(), gone);
    assert!(!has_key(&memory, &profile_scope(), "f7"));
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, lists);
    assert!(!says_it_follows(&memory));
    edited(&memory, &profile_scope(), done.undo.unwrap());
    assert_eq!(state_of(&memory), before);
}

#[test]
fn an_undo_onto_the_profile_s_own_cancel_is_refused_and_changes_nothing() {
    // F5 came into the defaults' workflow, and the profile's cancel onto it,
    // while the profile had its own.
    let memory = with_profile();
    let done = hold_ms(&memory, &profile_scope(), 400);
    let end = end_in(&memory, &Scope::Defaults);
    edited(&memory, &Scope::Defaults, end_on(&end, "f5"));
    crate::settings::update(&memory, |settings| {
        let mut cancel = crate::profiles::default_values(settings).bindings["cancel"].clone();
        cancel.current_binding = "f5".to_string();
        let cancel = serde_json::to_value(cancel).unwrap();
        crate::profile_layers::set_entry(settings, &profile_scope(), "bindings", "cancel", cancel)
    })
    .unwrap();
    let before = state_of(&memory);
    let refused = change(&memory, &profile_scope(), done.undo.unwrap()).unwrap_err();
    assert!(refused.starts_with("key-of-shortcut:cancel:"), "{refused}");
    assert_eq!(state_of(&memory), before);
}

#[test]
fn an_undo_of_before_this_version_is_still_taken() {
    let memory = with_profile();
    let lists = defaults_hold(&memory);
    let done = hold_ms(&memory, &profile_scope(), 400);
    let mut undo = done.undo.unwrap();
    undo.as_object_mut()
        .unwrap()
        .retain(|field, _| ["op", "workflow", "entries", "left"].contains(&field.as_str()));
    edited(&memory, &profile_scope(), undo);
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, lists);
}

#[test]
fn a_state_of_its_own_brought_back_stays_its_own_though_the_lists_say_it() {
    let memory = with_profile();
    let lists = defaults_hold(&memory);
    hold_ms(&memory, &Scope::Defaults, 600);
    hold_ms(&memory, &profile_scope(), lists);
    started_over(&memory, &profile_scope());
    let memory = restarted(&memory);
    assert!(says_it_follows(&memory));
    brought_back(&memory, &profile_scope()).unwrap();
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, lists);
    assert!(!says_it_follows(&memory));
}

#[test]
fn a_replaced_workflow_kept_without_its_state_comes_back_as_its_own_too() {
    // As a version before the states were kept left it.
    let memory = with_profile();
    let lists = defaults_hold(&memory);
    hold_ms(&memory, &Scope::Defaults, 600);
    hold_ms(&memory, &profile_scope(), 400);
    hold_ms(&memory, &profile_scope(), lists);
    started_over(&memory, &profile_scope());
    let mut kept = memory.kept().unwrap();
    let layer = kept["layers"][PROFILE].as_object_mut().unwrap();
    layer.remove("before");
    assert!(layer.contains_key("earlier"));
    let memory = MemoryFile::holding(memory.stored().unwrap()).with_kept(kept);
    brought_back(&memory, &profile_scope()).unwrap();
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, lists);
    assert!(!says_it_follows(&memory));
}

#[test]
fn a_workflow_without_a_keyboard_library_is_never_kept_as_one_without_keys() {
    let memory = with_profile();
    let library = |library: KeyboardImplementation| {
        crate::settings::update(&memory, |settings| {
            settings.keyboard_implementation = library;
            Ok(())
        })
        .unwrap();
    };
    let lists = defaults_hold(&memory);
    let keys = page_of(&memory, &profile_scope()).exits.len();
    let before = crate::settings::load(&memory).keyboard_implementation;
    library(KeyboardImplementation::None);
    hold_ms(&memory, &profile_scope(), 400);
    hold_ms(&memory, &profile_scope(), lists);
    library(before);
    assert_eq!(page_of(&memory, &profile_scope()).exits.len(), keys);
}

mod built_by_hand;
mod built_by_hand_sequences;
mod by_others;
mod given_back;
mod imported_beside;
mod imported_between;
mod keys_taken_back;
mod made_again;
mod sequences;
mod three_profiles;
mod undo_after_choice;
mod undo_and_choice;
mod undo_over_new_defaults;
mod undone_in_defaults;
mod undone_together;

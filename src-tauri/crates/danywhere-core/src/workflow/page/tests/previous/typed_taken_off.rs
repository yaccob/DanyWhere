//! An end a person took the step from that appends what was typed so far
//! stays without it: after every start, beside a change taken back or the
//! state before it brought back, and in a profile exported and imported.

use super::*;
use crate::fake_app::FakeApp;
use crate::profile_transfer::{build_export, import_stored, preview, KeyConflictChoice};
use crate::settings::AppSettings;
use crate::workflow::ends::ends_a_recording;
use crate::workflow::On;

fn scopes() -> [(Scope, &'static str); 2] {
    [
        (Scope::Defaults, crate::profiles::DEFAULT_PROFILE_ID),
        (profile_scope(), PROFILE),
    ]
}

/// The workflow of `scope` as it runs.
fn running(settings: &AppSettings, scope: &Scope) -> Workflow {
    let values = values_of(settings, scope).unwrap();
    let library = settings.keyboard_implementation;
    let hold_ms = settings.hold_threshold_ms;
    let (made, _) = crate::workflow::stored::runs(&values, hold_ms, platform(), library);
    made.workflow
}

fn exits(memory: &MemoryFile, scope: &Scope) -> Value {
    let running = running(&crate::settings::load(memory), scope);
    serde_json::to_value(running.exits).unwrap()
}

/// The ends of `scope` that append what was typed.
fn appending(memory: &MemoryFile, scope: &Scope) -> Vec<(String, On)> {
    let exits = running(&crate::settings::load(memory), scope).exits;
    let ends = exits.into_iter().filter(ends_a_recording);
    ends.filter(|end| end.appends_typed())
        .map(|end| (end.id, end.on))
        .collect()
}

/// Sets the steps of the exit `id` as the page does: `change` of them.
fn steps_set(
    memory: &MemoryFile,
    scope: &Scope,
    id: &str,
    change: impl FnOnce(&mut Vec<Value>),
) -> WorkflowEdited {
    let mut found = page_of(memory, scope).exits.into_iter();
    let mut steps = found.find(|exit| exit.id == id).unwrap().steps;
    change(steps.as_array_mut().unwrap());
    let edit = json!({ "op": "set_steps", "exit": id, "steps": steps });
    edited(memory, scope, edit)
}

fn taken_off(memory: &MemoryFile, scope: &Scope, id: &str) -> WorkflowEdited {
    steps_set(memory, scope, id, |steps| {
        steps.retain(|step| step["do"] != "append_typed");
    })
}

/// Calls `test` with the files in which one end of the defaults' or a
/// profile's workflow lost the step, one for each event that ends a
/// recording there ([`On`]), and with that change.
fn for_each_kind_of_end(test: impl Fn(&MemoryFile, &Scope, &str, &WorkflowEdited, &str)) {
    for (scope, layer) in scopes() {
        let mut kinds = std::collections::BTreeSet::new();
        let ends = appending(&with_profile(), &scope).into_iter();
        for (id, _) in ends.filter(|(_, on)| kinds.insert(format!("{on:?}"))) {
            let memory = with_profile();
            let done = taken_off(&memory, &scope, &id);
            let left = appending(&memory, &scope);
            assert!(!left.is_empty(), "{layer} {id}");
            assert!(left.iter().all(|(other, _)| *other != id), "{layer} {id}");
            test(&memory, &scope, layer, &done, &format!("{layer} {id}"));
        }
        assert!(kinds.len() > 1, "{kinds:?}");
    }
}

#[test]
fn a_restart_gives_no_end_the_step_back() {
    for_each_kind_of_end(|memory, scope, _, _, case| {
        let drawn = exits(memory, scope);
        let first = restarted(memory);
        let second = restarted(&first);
        for next in [&first, &second] {
            assert_eq!(exits(next, scope), drawn, "{case}");
            assert_eq!(next.stored(), memory.stored(), "{case}");
            assert_eq!(next.kept(), memory.kept(), "{case}");
        }
    });
}

#[test]
fn what_is_taken_back_after_a_restart_is_what_stood_there() {
    for_each_kind_of_end(|memory, scope, _, done, case| {
        let factory = exits(&with_profile(), scope);
        let drawn = exits(memory, scope);
        // The step itself, by the undo and by the state before.
        let next = restarted(memory);
        edited(&next, scope, done.undo.clone().unwrap());
        assert_eq!(exits(&restarted(&next), scope), factory, "{case}");
        let next = restarted(memory);
        let undo = brought_back(&next, scope).unwrap();
        assert_eq!(exits(&restarted(&next), scope), factory, "{case}");
        taken_back(&next, &undo);
        assert_eq!(exits(&restarted(&next), scope), drawn, "{case}");

        // A later change at another end and of the whole workflow.
        let (other, _) = appending(memory, scope).remove(0);
        let tab = |memory: &MemoryFile| {
            steps_set(memory, scope, &other, |steps| {
                steps.push(json!({ "do": "send_key", "key": "Tab" }));
            })
        };
        let hold = |memory: &MemoryFile| hold_ms(memory, scope, 700);
        for later in [&tab as &dyn Fn(&MemoryFile) -> WorkflowEdited, &hold] {
            let changed = restarted(memory);
            let undo = later(&changed).undo.unwrap();
            let next = restarted(&changed);
            edited(&next, scope, undo);
            assert_eq!(exits(&restarted(&next), scope), drawn, "{case}");
            let next = restarted(&changed);
            brought_back(&next, scope).unwrap();
            assert_eq!(exits(&restarted(&next), scope), drawn, "{case}");
        }
    });
}

/// The profile `from` of `memory` exported and imported into the files `here`
/// as the app does it; the id it has there.
fn imported(memory: &MemoryFile, from: &str, here: &MemoryFile) -> String {
    let yaml = build_export(&crate::settings::load(memory), from, "Default", None).unwrap();
    let settings = crate::settings::load(here);
    let shown = preview(&yaml, &settings).unwrap();
    assert_eq!(shown.workflow_not_taken, None);
    let (app, keep) = (FakeApp::with(&settings), KeyConflictChoice::Keep);
    let now = 1_795_300_100_000;
    let result = import_stored(&app, &yaml, None, keep, &shown.needs_consent, now).unwrap();
    crate::settings::update(here, |settings| {
        *settings = app.settings();
        Ok(())
    })
    .unwrap();
    result.profile.unwrap().id
}

#[test]
fn a_profile_imported_gets_no_end_with_the_step_back() {
    for_each_kind_of_end(|memory, scope, layer, _, case| {
        let drawn = exits(memory, scope);
        for here in [restarted(memory), fresh()] {
            let id = imported(memory, layer, &here);
            let there = Scope::Profile { id };
            assert_eq!(exits(&here, &there), drawn, "{case}");
            assert_eq!(exits(&restarted(&here), &there), drawn, "{case}");
        }
    });
}

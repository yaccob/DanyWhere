//! A key a transition lets through, changed on the page, and the file of the
//! profile with it (`from_file`).

use super::*;
use crate::settings::on_system;
use crate::workflow::{Action, Exit};

/// Whether the profile's workflow, with a key let through and then changed at
/// every transition on it, is read again from its file as it was written.
fn read_again_with_another_key() {
    let (memory, _) = work_changed();
    let drawn = |id: &str| what_runs(&crate::settings::load(&memory), id);
    let first = |exit: &Exit| exit.steps.first().map(|step| step.action.clone());
    let mut exits = drawn(WORK).0.workflow.exits;
    let dropped = Some(Action::DiscardRecording);
    let release = exits
        .iter_mut()
        .find(|exit| exit.on == On::Release && first(exit) == dropped)
        .unwrap();
    let old = release.keys.clone().unwrap();
    let pass = json!({ "do": "pass_key", "key": old });
    release.steps.push(serde_json::from_value(pass).unwrap());
    let steps = release.steps.clone();
    let exit = release.id.clone();
    change_stored(&memory, WORK, Edit::SetSteps { exit, steps });
    let on_it = exits.iter().filter(|exit| exit.keys.as_ref() == Some(&old));
    let exits = on_it.map(|exit| exit.id.clone()).collect();
    let keys = "ctrl+alt+f9".to_string();
    change_stored(&memory, WORK, Edit::ChangeKey { exits, keys });

    let there = drawn(WORK).0.workflow;
    let id = imported_through_update(&memory, |_, _| {});
    let (here, source) = drawn(&id);
    assert_eq!(source, Source::Stored);
    assert_eq!(bare(&here.workflow), bare(&there));
    let passed = here.workflow.exits.iter().flat_map(|exit| &exit.steps);
    let passed = passed.filter(|step| step.action == Action::PassKey);
    let passed: Vec<_> = passed.filter_map(|step| step.key.as_deref()).collect();
    assert!(passed.contains(&"ctrl+alt+f9") && !passed.contains(&old.as_str()));
}

#[test]
fn a_profile_whose_key_let_through_was_changed_is_read_from_its_file() {
    for platform in SYSTEMS {
        on_system(platform, read_again_with_another_key);
    }
}

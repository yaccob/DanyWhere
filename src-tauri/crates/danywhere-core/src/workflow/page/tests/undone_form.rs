//! A workflow stands in the file in one of two forms: complete, with the
//! circles that wait for a release and the mark that they were made
//! (`complete::COMPLETE`), or shorter, without either, as an older file has it
//! and as an undo may leave it. Whoever reads the file has the same workflow
//! from either, whichever run decides: it shows and does the same. Versions
//! before 0.12.0 read no workflow from the file at all.

use std::path::Path;

use super::taking_away::{LIBRARIES, SYSTEMS};
use super::*;
use crate::settings::SystemFacts;
use crate::workflow::complete::changing::{older, waits};
use crate::workflow::complete::{testing, whole, COMPLETE};
use crate::workflow::edit::STANDS_FOR;
use crate::workflow::numbers::same_but_for_numbers;
use crate::workflow::view::view_by;

/// The newest settings file kept with a workflow in it.
fn newest() -> Value {
    let file = "../danywhere-storage/settings-files/0.13.0/settings_store.json";
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
    let stored: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    stored["settings"].clone()
}

/// The defaults' workflow as the file holds it.
fn in_the_file(settings: &AppSettings) -> Workflow {
    let values = values_of(settings, &Scope::Defaults).unwrap();
    let Stored::Known(workflow) = Stored::read(&values.workflow.unwrap()) else {
        panic!("a workflow this build reads");
    };
    workflow
}

/// `workflow` as it is used once read, without the notes that do nothing. The
/// boxes of the states that wait come last: read from the shorter form they are
/// made anew behind all others, in the complete one a box added since is behind
/// them. The order in each state stays, and that is what is shown.
fn read(workflow: &Workflow) -> Workflow {
    let mut workflow = whole(workflow);
    let waits = waits(&workflow);
    workflow
        .exits
        .sort_by_key(|exit| waits.contains(&exit.from));
    for note in [COMPLETE, stored::FROM_LISTS, STANDS_FOR] {
        workflow.extra.remove(note);
    }
    workflow
}

/// A key that begins a recording as it is tapped, and ends it as it is tapped
/// again.
fn a_tapped_recording() -> Value {
    let leads = |from: Value, on: &str, to: Value, steps: &[&str]| {
        let steps: Vec<Value> = steps.iter().map(|step| json!({ "do": step })).collect();
        json!({ "op": "add_exit", "from": from, "on": on, "keys": "ctrl+alt+f9", "to": to,
                "steps": steps, "like": null })
    };
    let rest = json!({ "circle": 0 });
    let ends = ["stop_recording", "recognize", "history", "insert"];
    json!({ "op": "several", "edits": [
        leads(rest.clone(), "press", json!({ "new": 0 }), &["start_recording"]),
        leads(json!({ "new": 0 }), "release", json!({ "new": 1 }), &[]),
        leads(json!({ "new": 1 }), "press", rest, &ends),
    ]})
}

#[test]
fn both_forms_of_a_workflow_in_the_file_are_read_alike_whichever_run_decides() {
    let mut other = 0;
    for platform in SYSTEMS {
        for file in [json!({}), newest()] {
            let at = format!("{platform:?}, a file: {}", file != json!({}));
            let facts = SystemFacts {
                platform: Some(platform),
                ..SystemFacts::default()
            };
            let (complete, shorter) = testing::switched_on(|| {
                let mut complete = crate::settings::loaded_for(&facts, file);
                complete.keyboard_implementation = LIBRARIES[0];
                stored::settle(&mut complete, platform, None);
                // An end by a press leaves its key down before rest.
                edit(
                    &mut complete,
                    &Scope::Defaults,
                    &a_tapped_recording(),
                    platform,
                )
                .unwrap();
                stored::settle(&mut complete, platform, None);
                let mut workflow = older(&in_the_file(&complete));
                workflow.extra.remove(COMPLETE);
                let mut shorter = complete.clone();
                let values = shorter.default_values.as_mut().expect("the defaults");
                values.workflow = Some(workflow.to_json());
                (complete, shorter)
            });
            let (was, is) = (in_the_file(&complete), in_the_file(&shorter));
            other += usize::from(was.exits != is.exits);
            let alike = |by_rules: bool| {
                let (a, b) = (read(&was), read(&is));
                assert!(same_but_for_numbers(&a, &b), "{at}: {a:?} and {b:?}");
                let shown = |settings: &AppSettings| {
                    let scope = Scope::Defaults;
                    let view = view_by(settings, &scope, platform, false, by_rules).unwrap();
                    let ways = view.diagram.transitions;
                    let ways: Vec<_> = ways
                        .into_iter()
                        .map(|way| (way.from, way.on, way.keys, way.to, way.steps))
                        .collect();
                    (ways, view.hints, view.without_end, view.unregistered)
                };
                assert_eq!(
                    shown(&complete),
                    shown(&shorter),
                    "{at} by rules {by_rules}"
                );
            };
            testing::switched_on(|| alike(true));
            testing::switched_off(|| alike(false));
        }
    }
    assert!(other > 0, "the two forms are the same one everywhere");
}

//! An undo may leave a workflow in the file in its shorter form, without the
//! circles that wait for a release and without the mark that they were made
//! (`complete::COMPLETE`). Whoever reads the file has the same workflow from
//! either form, whichever run decides: it shows and does the same. Versions
//! before 0.12.0 read no workflow from the file at all.

use std::path::Path;

use super::taking_away::{LIBRARIES, SYSTEMS};
use super::*;
use crate::settings::SystemFacts;
use crate::workflow::complete::{testing, whole, COMPLETE};
use crate::workflow::edit::STANDS_FOR;
use crate::workflow::view::view_by;

/// The newest settings file kept with a workflow in it.
fn newest() -> Value {
    let file = "../danywhere-storage/settings-files/0.13.0/settings_store.json";
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
    let stored: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    stored["settings"].clone()
}

/// The workflow the file holds for `scope`.
fn in_the_file(settings: &AppSettings, scope: &Scope) -> Workflow {
    let values = values_of(settings, scope).unwrap();
    let Stored::Known(workflow) = Stored::read(&values.workflow.unwrap()) else {
        panic!("a workflow this build reads");
    };
    workflow
}

/// `workflow` as it is used once read, without the notes that do nothing.
fn read(workflow: &Workflow) -> Workflow {
    let mut workflow = whole(workflow);
    for note in [COMPLETE, stored::FROM_LISTS, STANDS_FOR] {
        workflow.extra.remove(note);
    }
    workflow
}

#[test]
fn both_forms_an_undo_may_leave_are_read_alike_whichever_run_decides() {
    let (mut tried, mut other) = (0, 0);
    for platform in SYSTEMS {
        for file in [json!({}), newest()] {
            let facts = SystemFacts {
                platform: Some(platform),
                ..SystemFacts::default()
            };
            let mut before = crate::settings::loaded_for(&facts, file);
            before.keyboard_implementation = LIBRARIES[0];
            let changes = testing::switched_on(|| {
                stored::settle(&mut before, platform, None);
                let scope = Scope::Defaults;
                let exits = editing(&before, &scope, platform).unwrap().exits;
                let presses: Vec<String> = exits
                    .into_iter()
                    .filter(|exit| exit.on != "command")
                    .map(|exit| exit.id)
                    .collect();
                let some = presses.iter().step_by(presses.len().div_ceil(4));
                some.map(|exit| {
                    let mut after = before.clone();
                    let gone = json!({ "op": "remove_exit", "exit": exit });
                    let done = edit(&mut after, &scope, &gone, platform).unwrap();
                    stored::settle(&mut after, platform, None);
                    edit(&mut after, &scope, &done.undo.unwrap(), platform).unwrap();
                    stored::settle(&mut after, platform, None);
                    (exit.clone(), after)
                })
                .collect::<Vec<_>>()
            });
            for (exit, after) in changes {
                let scope = Scope::Defaults;
                let at = format!("{platform:?} {exit}");
                let (was, is) = (in_the_file(&before, &scope), in_the_file(&after, &scope));
                tried += 1;
                other += usize::from(was.exits != is.exits);
                let alike = |by_rules: bool| {
                    assert_eq!(read(&was), read(&is), "{at} by rules {by_rules}");
                    let shown = |settings| view_by(settings, &scope, platform, false, by_rules);
                    assert_eq!(shown(&before), shown(&after), "{at} by rules {by_rules}");
                };
                testing::switched_on(|| alike(true));
                testing::switched_off(|| alike(false));
            }
        }
    }
    assert!(tried >= 18, "{tried}");
    assert!(other > 0, "no undo left another form in {tried}");
}

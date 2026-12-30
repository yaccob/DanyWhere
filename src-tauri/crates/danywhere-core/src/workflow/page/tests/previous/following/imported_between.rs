//! A profile exported and imported while a change of the defaults can still
//! be undone: the import holds as its own what the original does and nothing
//! else, the undo leaves the others what they held, and the import does what
//! the original does after it, and after the next change of the defaults.

use std::collections::BTreeSet;

use super::undone_in_defaults::{
    difference, held, made, scope_of, three_profiles, three_profiles_by_the_lists, undone, AllHeld,
    OTHER, THIRD,
};
use super::*;
use crate::fake_app::FakeApp;
use crate::profile_transfer::{build_export, import_stored, preview, KeyConflictChoice};
use crate::settings::AppSettings;
use crate::workflow::templates::Template;

const BASE: i64 = 1_795_300_100_000;

/// Exports profile `from` and imports the file, all it asks for allowed.
pub(super) fn imported(memory: &MemoryFile, from: &str, now: i64, after: &str) -> String {
    let settings = crate::settings::load(memory);
    let yaml = build_export(&settings, from, "Default", None).unwrap();
    brought_in(memory, &yaml, from, now, after)
}

/// Imports the file `yaml` of profile `from`.
fn brought_in(memory: &MemoryFile, yaml: &str, from: &str, now: i64, after: &str) -> String {
    let settings = crate::settings::load(memory);
    let shown = preview(yaml, &settings).unwrap();
    let keys: Vec<String> = exits_of(&settings, from);
    assert_eq!(
        shown.workflow_not_taken, None,
        "{from} after {after}: {keys:#?}"
    );
    let (app, keep) = (FakeApp::with(&settings), KeyConflictChoice::Keep);
    let result = import_stored(&app, yaml, None, keep, &shown.needs_consent, now).unwrap();
    let id = result.profile.unwrap().id;
    crate::settings::update(memory, |settings| {
        *settings = app.settings();
        Ok(())
    })
    .unwrap();
    id
}

/// Every exit with its keys and the keys its steps hand on, for a failure.
fn exits_of(settings: &AppSettings, id: &str) -> Vec<String> {
    let workflow = values_of(settings, &scope_of(id))
        .unwrap()
        .workflow
        .unwrap();
    let exits = workflow["exits"].as_array().unwrap().iter();
    exits
        .map(|exit| {
            let steps = exit["steps"].as_array().unwrap().iter();
            let passed: Vec<&Value> = steps
                .filter(|step| step["do"] == json!("pass_key"))
                .map(|step| &step["key"])
                .collect();
            format!("{} {} hands on {passed:?}", exit["on"], exit["keys"])
        })
        .collect()
}

/// What of `rest` a profile holds as its own, by name.
fn own_of(rest: &Value) -> BTreeSet<String> {
    let mut own: BTreeSet<String> = serde_json::from_value(rest["own"].clone()).unwrap();
    for (list, entries) in rest["own_entries"].as_object().into_iter().flatten() {
        for how in ["own", "off"] {
            for id in entries[how].as_array().into_iter().flatten() {
                own.insert(format!("{list}/{how}/{}", id.as_str().unwrap()));
            }
        }
    }
    own
}

/// What sets the import `twin` apart from `from`, right after the import.
fn apart(all: &AllHeld, from: &str, twin: &str) -> Vec<String> {
    let (was, is) = (&all[from], &all[twin]);
    let mut found = Vec::new();
    for (field, value) in was.rest["values"].as_object().unwrap() {
        if is.rest["values"][field] != *value {
            found.push(format!("value {field}"));
        }
    }
    if !same(&was.workflow, &is.workflow) {
        found.push("workflow".to_string());
    }
    let (theirs, own) = (own_of(&was.rest), own_of(&is.rest));
    for more in own.difference(&theirs) {
        found.push(format!("own only in the import: {more}"));
    }
    for less in theirs.difference(&own) {
        found.push(format!("own only in the original: {less}"));
    }
    found
}

/// What the import `twin` does otherwise than `from`.
pub(super) fn does_otherwise(all: &AllHeld, from: &str, twin: &str) -> Vec<String> {
    let mut found = apart(all, from, twin);
    found.retain(|one| !one.starts_with("own only"));
    found
}

/// One change of each kind in the defaults, each with the profile it can
/// reach otherwise than its import. Templates, which set the choice and the
/// names' check too: the test below.
fn changes_of_the_defaults(
    memory: &MemoryFile,
) -> Vec<(&'static str, &'static str, PlannedChange)> {
    let end = end_in(memory, &Scope::Defaults);
    let edit = |edit: Value| PlannedChange::EditWorkflow {
        scope: Scope::Defaults,
        edit,
    };
    let steps = steps_with_key(&end.steps, true);
    let box_changed = json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps });
    vec![
        // It follows the defaults' workflow, and so does its import.
        ("a box changed", PROFILE, edit(box_changed)),
        // It has the defaults' boxes beside an end of its own.
        (
            "a box gone",
            OTHER,
            edit(json!({ "op": "remove_exit", "exit": end.id })),
        ),
        // Its own end is on the very keys the defaults' comes onto.
        ("an end on its own keys", OTHER, an_end("end_new", "f7")),
    ]
}

/// A new end of the defaults.
fn an_end(id: &str, keys: &str) -> PlannedChange {
    let end = crate::end_keys::EndKey {
        id: id.to_string(),
        shortcut: keys.to_string(),
        ..Default::default()
    };
    PlannedChange::SetEntry {
        scope: Scope::Defaults,
        field: "end_keys".to_string(),
        entry_id: id.to_string(),
        entry: json!(end),
    }
}

/// An import made after a change of the defaults, and an import of that one,
/// hold what the original holds and nothing else as their own; they don't
/// keep the change from being undone, which leaves everybody else as they
/// were; and they do what the original does after it, after the next change
/// of the defaults and once the state before that is brought back.
#[test]
fn a_profile_imported_before_the_defaults_change_is_undone_goes_on_as_the_original() {
    let start = three_profiles();
    let mut found = Vec::new();
    for (what, from, change) in changes_of_the_defaults(&start) {
        let memory = copy_of(&start);
        let before = held(&memory);
        let undo = made(&memory, change).unwrap_or_else(|code| panic!("{what}: {code}"));
        let undo = undo.unwrap_or_else(|| panic!("{what}: no undo"));
        let first = imported(&memory, from, BASE, what);
        let second = imported(&memory, &first, BASE + 1, "the import");
        let twins = [&first, &second];
        let with_them = held(&memory);
        let mut tell = |when: &str, told: Vec<String>| {
            found.extend(
                told.iter()
                    .map(|one| format!("{when} {what}, {from}: {one}")),
            );
        };
        for twin in twins {
            tell("imported after", apart(&with_them, from, twin));
        }
        if let Err(code) = undone(&memory, &Scope::Defaults, &undo) {
            tell("undo of", vec![code]);
            continue;
        }
        let mut now = held(&memory);
        for twin in twins {
            tell("after the undo of", does_otherwise(&now, from, twin));
            now.remove(twin);
        }
        tell("past the undo of", difference(&before, &now));
        made(&memory, an_end("end_next", "f11")).unwrap_or_else(|code| panic!("{what}: {code}"));
        let next = held(&memory);
        brought_back(&memory, &Scope::Defaults).unwrap();
        let back = held(&memory);
        for twin in twins {
            tell("a new end after", does_otherwise(&next, from, twin));
            tell("the state before after", does_otherwise(&back, from, twin));
        }
    }
    assert!(found.is_empty(), "{} found: {found:#?}", found.len());
}

/// Each template in the defaults, an import of each profile since, then the
/// template undone: where the lists make the original's own workflow, since
/// only its switch of the names' check is its own, they make the import's
/// too, and nothing keeps the template from being undone.
#[test]
fn an_import_since_a_template_is_by_the_lists_as_the_original_and_leaves_the_undo() {
    let mut found = Vec::new();
    let mut by_the_lists = 0;
    for template in Template::ALL {
        for from in [PROFILE, OTHER, THIRD] {
            let memory = three_profiles();
            let change = PlannedChange::ApplyTemplate {
                scope: Scope::Defaults,
                template,
            };
            let undo = made(&memory, change).unwrap().expect("an undo");
            let twin = imported(&memory, from, BASE, "the template");
            let mut told = |when: &str, all: &AllHeld| {
                let (was, is) = (all[from].lossless, all[&twin].lossless);
                if was != is {
                    found.push(format!("{when} {template:?}, {from} {was:?}: {is:?}"));
                }
                for one in does_otherwise(all, from, &twin) {
                    found.push(format!("{when} {template:?}, {from}: {one}"));
                }
            };
            let all = held(&memory);
            by_the_lists += usize::from(all[from].lossless == Some(true));
            told("after", &all);
            match undone(&memory, &Scope::Defaults, &undo) {
                Ok(()) => told("after the undo of", &held(&memory)),
                Err(code) => found.push(format!("{template:?} beside {from}'s import: {code}")),
            }
        }
    }
    assert!(found.is_empty(), "{} found: {found:#?}", found.len());
    assert!(by_the_lists > 3, "{by_the_lists}");
}

fn checks_the_names(memory: &MemoryFile, id: &str) -> bool {
    let settings = crate::settings::load(memory);
    let values = values_of(&settings, &scope_of(id)).unwrap();
    values.word_list_llm_check
}

const SWITCH: &str = "word_list_llm_check";

/// Makes the defaults' workflow from a template, whose switch of the names'
/// check goes off with it, and says what undoes that.
fn from_a_template(memory: &MemoryFile) -> Value {
    let change = PlannedChange::ApplyTemplate {
        scope: Scope::Defaults,
        template: Template::SeparateKeys,
    };
    let undo = made(memory, change).unwrap().expect("an undo");
    assert!(!checks_the_names(memory, "default"));
    assert!(checks_the_names(memory, OTHER), "it kept its own");
    undo
}

fn switched(memory: &MemoryFile, id: &str, on: bool) {
    let change = PlannedChange::SetValue {
        scope: scope_of(id),
        field: SWITCH.to_string(),
        value: json!(on),
    };
    made(memory, change).unwrap();
}

/// What the undo takes back in the original it takes back in its import and
/// in the import's import: nothing goes to a language model there that
/// doesn't in the original.
#[test]
fn an_import_of_an_import_follows_the_defaults_again_after_the_undo_as_the_original_does() {
    let memory = three_profiles();
    let undo = from_a_template(&memory);
    let first = imported(&memory, OTHER, BASE, "the template");
    let second = imported(&memory, &first, BASE + 1, "the import");
    // Also where the one between is gone.
    crate::settings::update(&memory, |settings| {
        settings.profiles.retain(|profile| profile.id != first);
        Ok(())
    })
    .unwrap();
    undone(&memory, &Scope::Defaults, &undo).unwrap();
    for on in [true, false] {
        switched(&memory, "default", on);
        assert_eq!(checks_the_names(&memory, OTHER), on);
        assert_eq!(checks_the_names(&memory, &second), on);
    }
}

/// An import that was there before the change has its own say.
#[test]
fn what_a_person_set_in_an_import_before_the_change_stays_after_the_undo() {
    let memory = three_profiles();
    let twin = imported(&memory, OTHER, BASE, "nothing");
    switched(&memory, &twin, true);
    let undo = from_a_template(&memory);
    undone(&memory, &Scope::Defaults, &undo).unwrap();
    switched(&memory, "default", false);
    assert!(!checks_the_names(&memory, OTHER));
    assert!(checks_the_names(&memory, &twin));
}

fn end_on(memory: &MemoryFile, id: &str, entry_id: &str, keys: &str) {
    let end = crate::end_keys::EndKey {
        id: entry_id.to_string(),
        shortcut: keys.to_string(),
        ..Default::default()
    };
    let change = PlannedChange::SetEntry {
        scope: scope_of(id),
        field: "end_keys".to_string(),
        entry_id: entry_id.to_string(),
        entry: json!(end),
    };
    made(memory, change).unwrap();
}

/// The ends of profile `id`: their ids and keys.
fn ends(memory: &MemoryFile, id: &str) -> Vec<(String, String)> {
    let values = values_of(&crate::settings::load(memory), &scope_of(id)).unwrap();
    let ends = values.end_keys.into_iter();
    ends.map(|end| (end.id, end.shortcut)).collect()
}

/// A profile's own end covers one of the defaults' on the same key, which
/// the profile never switched off: its import has that one again as the
/// original does, once it goes to another key. Where the file's profile knew
/// no such end, or the defaults here have it on another key, the import
/// doesn't get what the file doesn't have.
#[test]
fn an_import_has_an_end_of_the_defaults_its_own_covered_again_as_the_original_does() {
    let theirs = |keys: &str| ("end_theirs".to_string(), keys.to_string());
    let export = |memory: &MemoryFile, from: &str| {
        build_export(&crate::settings::load(memory), from, "Default", None).unwrap()
    };
    for from in [PROFILE, OTHER, THIRD] {
        let memory = three_profiles_by_the_lists();
        end_on(&memory, from, "end_own", "f8");
        let unknown_there = export(&memory, from);
        end_on(&memory, "default", "end_theirs", "f8");
        let covered_there = export(&memory, from);
        assert!(!ends(&memory, from).contains(&theirs("f8")), "{from}");
        let unknown = brought_in(&memory, &unknown_there, from, BASE, "the end of its own");
        let twin = brought_in(&memory, &covered_there, from, BASE + 1, "the defaults' end");
        assert_eq!(ends(&memory, &twin), ends(&memory, from), "{from}");
        end_on(&memory, "default", "end_theirs", "f9");
        assert!(ends(&memory, from).contains(&theirs("f9")), "{from}");
        assert_eq!(ends(&memory, &twin), ends(&memory, from), "{from}");
        assert!(!ends(&memory, &unknown).contains(&theirs("f9")), "{from}");
        let later = brought_in(
            &memory,
            &covered_there,
            from,
            BASE + 2,
            "the defaults' other key",
        );
        assert!(!ends(&memory, &later).contains(&theirs("f9")), "{from}");
    }
}

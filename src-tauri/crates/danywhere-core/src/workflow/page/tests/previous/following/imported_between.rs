//! A profile exported and imported while a change of the defaults can still
//! be undone: the import holds as its own what the original does and nothing
//! else, the undo leaves the others what they held, and the import does what
//! the original does after it, and after the next change of the defaults.

use std::collections::BTreeSet;

use super::sequences::Random;
use super::undone_in_defaults::{
    any_change, difference, held, made, scope_of, three_profiles, turned_down, undone,
    would_take_from, AllHeld, Held, OTHER, THIRD,
};
use super::*;
use crate::fake_app::FakeApp;
use crate::profile_transfer::{build_export, import_stored, preview, KeyConflictChoice};
use crate::settings::AppSettings;

const BASE: i64 = 1_795_300_100_000;

/// Exports profile `from` and imports the file, all it asks for allowed.
fn imported(memory: &MemoryFile, from: &str, now: i64, after: &str) -> String {
    let settings = crate::settings::load(memory);
    let yaml = build_export(&settings, from, "Default", None).unwrap();
    let shown = preview(&yaml, &settings).unwrap();
    let keys: Vec<String> = exits_of(&settings, from);
    assert_eq!(
        shown.workflow_not_taken, None,
        "{from} after {after}: {keys:#?}"
    );
    let (app, keep) = (FakeApp::with(&settings), KeyConflictChoice::Keep);
    let result = import_stored(&app, &yaml, None, keep, &shown.needs_consent, now).unwrap();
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
fn does_otherwise(all: &AllHeld, from: &str, twin: &str) -> Vec<String> {
    let mut found = apart(all, from, twin);
    found.retain(|one| !one.starts_with("own only"));
    found
}

/// One sequence; the imports, the changes undone after one, the undos turned
/// down for what an import holds, and the imports compared with the original
/// after the undo.
fn sequence(seed: u64, steps: usize, found: &mut Vec<String>) -> [usize; 4] {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    // For the change on trial after the undo.
    let mut beside = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x2F);
    let mut memory = three_profiles();
    let (mut imports, mut undos, mut refused, mut compared) = (0, 0, 0, 0);
    let mut log = Vec::new();
    for nr in 0..steps {
        let settings = crate::settings::load(&memory);
        let change = any_change(&mut random, &settings, "default", nr);
        let what = format!("{change:?}");
        let before = held(&memory);
        if let Ok(Some(undo)) = made(&copy_of(&memory), change.clone()) {
            made(&memory, change).unwrap();
            let from = random.of(&[PROFILE, OTHER, THIRD]);
            let twin = imported(
                &memory,
                from,
                BASE + nr as i64,
                &format!("{what}\n{log:#?}"),
            );
            imports += 1;
            let with_it = held(&memory);
            for one in apart(&with_it, from, &twin) {
                found.push(format!("{from} imported after {what}: {one}\n{log:#?}"));
            }
            // Another change and its undo leave the import what it held.
            let settings = crate::settings::load(&memory);
            let second = any_change(&mut random, &settings, "default", 500 + nr);
            if let Ok(Some(undo)) = made(&copy_of(&memory), second.clone()) {
                let what = format!("{second:?}");
                made(&memory, second).unwrap();
                undone(&memory, &Scope::Defaults, &undo).unwrap();
                undos += 1;
                for one in difference(&with_it, &held(&memory)) {
                    found.push(format!("undo of {what} after the import: {one}\n{log:#?}"));
                }
            }
            // The import came since: an undo that would take its changed
            // workflow is turned down, and goes in once the import is gone.
            if would_take_from(&memory, &undo, &twin) {
                let without = copy_of(&memory);
                crate::settings::update(&without, |settings| {
                    settings.profiles.retain(|profile| profile.id != twin);
                    Ok(())
                })
                .unwrap();
                turned_down(&memory, &undo, &what);
                refused += 1;
                undone(&without, &Scope::Defaults, &undo)
                    .unwrap_or_else(|code| panic!("{what}: {code}"));
                for one in difference(&before, &held(&without)) {
                    found.push(format!("undo of {what}, no import: {one}\n{log:#?}"));
                }
                memory = without;
                continue;
            }
            undone(&memory, &Scope::Defaults, &undo)
                .unwrap_or_else(|code| panic!("{what}: {code}"));
            undos += 1;
            let mut now = held(&memory);
            // The change replaced a workflow a person had changed in the
            // original, and its undo brings that back there: the file,
            // written in between, has the one the original had then.
            let mut undone_layers = undo.as_array().into_iter().flatten();
            let its_own = undone_layers.any(|undo| undo["layer"] == json!(from));
            compared += usize::from(!its_own);
            for one in does_otherwise(&now, from, &twin) {
                if its_own {
                    break;
                }
                found.push(format!(
                    "{from} and its import after the undo of {what}: {one}\n{log:#?}"
                ));
            }
            // And after the next change of the defaults.
            let next = copy_of(&memory);
            let settings = crate::settings::load(&next);
            let third = any_change(&mut beside, &settings, "default", 700 + nr);
            if !its_own && made(&next, third.clone()).is_ok() {
                for one in does_otherwise(&held(&next), from, &twin) {
                    found.push(format!(
                        "{from} and its import after the undo of {what} and {third:?}: {one}\n{log:#?}"
                    ));
                }
            }
            let left = now.remove(&twin).unwrap();
            for one in difference(&before, &now) {
                found.push(format!("undo of {what} past the import: {one}\n{log:#?}"));
            }
            let came = &with_it[&twin];
            let own = own_of(&came.rest).contains("workflow");
            // The import's own workflow stays wherever the original's does.
            let stays = |was: &Held, is: &Held| {
                own_of(&is.rest).contains("workflow") && same(&was.workflow, &is.workflow)
            };
            let held_there = stays(&with_it[from], &now[from]);
            if own && held_there && !stays(came, &left) {
                found.push(format!("undo of {what}: the import's workflow\n{log:#?}"));
            }
            crate::settings::update(&memory, |settings| {
                settings.profiles.retain(|profile| profile.id != twin);
                Ok(())
            })
            .unwrap();
        }
        let id = random.of(&["default", PROFILE, OTHER, THIRD]);
        let settings = crate::settings::load(&memory);
        let change = any_change(&mut random, &settings, id, 1000 + nr);
        log.push(format!("{change:?} in {:?}", scope_of(id)));
        if made(&memory, change).is_err() {
            log.pop();
        }
    }
    [imports, undos, refused, compared]
}

#[test]
fn a_profile_imported_before_the_defaults_change_is_undone_holds_what_the_original_did() {
    let mut found = Vec::new();
    let mut done = [0; 4];
    std::thread::scope(|scope| {
        let part = |first: u64| {
            let seeds = (1..=25).skip(first as usize).step_by(4);
            scope.spawn(move || {
                let mut found = Vec::new();
                let done: Vec<_> = seeds.map(|seed| sequence(seed, 8, &mut found)).collect();
                (done, found)
            })
        };
        for part in [0, 1, 2, 3].map(part) {
            let (counts, what) = part.join().unwrap();
            for more in counts {
                (0..4).for_each(|nr| done[nr] += more[nr]);
            }
            found.extend(what);
        }
    });
    found.sort_by_key(String::len);
    let shown = &found[..found.len().min(6)];
    assert!(
        found.is_empty(),
        "{} found of {done:?}: {shown:#?}",
        found.len()
    );
    let [imports, undos, refused, compared] = done;
    assert!(
        imports > 100 && undos > 150 && refused > 0 && compared > 80,
        "{done:?}"
    );
}

fn checks_the_names(memory: &MemoryFile, id: &str) -> bool {
    let settings = crate::settings::load(memory);
    let values = values_of(&settings, &scope_of(id)).unwrap();
    values.word_list_llm_check
}

const SWITCH: &str = "word_list_llm_check";

/// Takes the second end from the defaults, whose switch of the names' check
/// goes off with it, and says what undoes that.
fn without_the_second_end(memory: &MemoryFile) -> Value {
    let change = PlannedChange::RemoveEntry {
        scope: Scope::Defaults,
        field: "end_keys".to_string(),
        entry_id: SECOND_END.to_string(),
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
    let undo = without_the_second_end(&memory);
    let first = imported(&memory, OTHER, BASE, "the removal");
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
    let undo = without_the_second_end(&memory);
    undone(&memory, &Scope::Defaults, &undo).unwrap();
    switched(&memory, "default", false);
    assert!(!checks_the_names(&memory, OTHER));
    assert!(checks_the_names(&memory, &twin));
}

//! The setting "Forward Typed Keys" of the versions before the settings'
//! schema 6, moved into the workflows once: on is the step `append_typed` at
//! every end, off at none.

use super::*;
use crate::settings::load;
use crate::workflow::edit::Edit;
use crate::workflow::ends::ends_a_recording;
use crate::workflow::On;

/// A profile with an end shortcut of its own: its lists make its workflow.
const LISTS: &str = "profile_1795300000001";
/// A profile whose workflow a person changed.
const DRAWN: &str = "profile_1795300000002";
const FOLLOWS: &str = "profile_1795300000003";
const EVERY: [&str; 4] = [DEFAULT_PROFILE_ID, LISTS, DRAWN, FOLLOWS];

/// Takes the step out of every workflow in `value`.
fn without_the_step(value: &mut Value) {
    match value {
        Value::Array(all) => {
            all.retain(|one| one["do"] != "append_typed");
            all.iter_mut().for_each(without_the_step);
        }
        Value::Object(map) => map.values_mut().for_each(without_the_step),
        _ => {}
    }
}

/// The file of a version that knew the setting and not the step: `schema`,
/// the setting as `forwarded` says (null: missing), the defaults' workflow
/// changed by a person where `drawn`, else made by the lists.
fn file_before(drawn: bool, schema: u32, forwarded: Value) -> MemoryFile {
    let platform = crate::settings::system_platform();
    let mut settings = three_profiles();
    let changed = [(DEFAULT_PROFILE_ID, drawn), (DRAWN, true)];
    for (id, _) in changed.into_iter().filter(|(_, changed)| *changed) {
        let workflow = workflow_of(&layer(&settings, id));
        let mut ends = workflow.exits.into_iter().filter(ends_a_recording);
        let end = ends.find(|exit| exit.on == On::Press).unwrap();
        let mut steps = end.steps;
        steps.push(Step::with_key(Action::SendKey, "Tab"));
        let edit = Edit::SetSteps {
            exit: end.id,
            steps,
        };
        change_layer(&mut settings, id, &edit, platform).unwrap();
    }
    settle(&mut settings, platform, None);
    let mut stored = serde_json::to_value(&settings).unwrap();
    without_the_step(&mut stored);
    stored["settings_schema_version"] = schema.into();
    let map = stored.as_object_mut().unwrap();
    map.insert("forward_typed_keys".to_string(), forwarded);
    map.retain(|name, value| name != "forward_typed_keys" || !value.is_null());
    MemoryFile::holding(stored)
}

/// Whether layer `id`'s ends append what was typed, each as its last step:
/// all of them, or no exit at all. Its stored workflow is the one that runs.
fn appends(settings: &AppSettings, id: &str) -> bool {
    let values = layer(settings, id);
    let (made, source) = runs(
        &values,
        settings.hold_threshold_ms,
        crate::settings::system_platform(),
        settings.keyboard_implementation,
    );
    assert_eq!(source, Source::Stored, "{id}");
    let ends = made.workflow.exits.iter().filter(|e| ends_a_recording(e));
    let last = |exit: &&crate::workflow::Exit| {
        exit.steps.last().map(|step| &step.action) == Some(&Action::AppendTyped)
    };
    let (all, last) = (ends.clone().count(), ends.filter(last).count());
    let any = made.workflow.exits.iter().filter(|e| e.appends_typed());
    assert_eq!(any.count(), last, "{id}: only at an end, only as the last");
    assert!(all > 1 && (last == 0 || last == all), "{id}: {last}/{all}");
    last > 0
}

/// Which layers' workflows the lists make; the follower holds none.
fn made_by_lists(settings: &AppSettings) -> [bool; 3] {
    let follows = settings.profiles.iter().find(|p| p.id == FOLLOWS).unwrap();
    assert!(!follows.own.contains(FIELD) && follows.values.workflow.is_none());
    [DEFAULT_PROFILE_ID, LISTS, DRAWN]
        .map(|id| lossless(layer(settings, id).workflow.as_ref().unwrap()))
}

/// The workflow of layer `id` without the step and the notes beside it.
fn does(settings: &AppSettings, id: &str) -> Workflow {
    let mut stored = layer(settings, id).workflow.unwrap();
    without_the_step(&mut stored);
    crate::workflow::edit::bare(&Workflow::from_json(&stored).unwrap())
}

#[test]
fn typed_keys_forwarded_before_are_appended_at_every_end_once() {
    for drawn in [true, false] {
        let file = file_before(drawn, 5, json!(true));
        let before: AppSettings = serde_json::from_value(file.stored().unwrap()).unwrap();
        let settings = load(&file);
        for id in EVERY {
            assert!(appends(&settings, id), "{id}");
            assert_eq!(does(&settings, id), does(&before, id), "{id}");
        }
        assert_eq!(made_by_lists(&settings), [!drawn, true, false]);

        // The next start changes nothing, and gives nothing back a person
        // took away since.
        let (mut stored, writes) = (file.stored().unwrap(), file.writes());
        load(&file);
        assert_eq!(
            (file.stored().unwrap(), file.writes()),
            (stored.clone(), writes)
        );
        without_the_step(&mut stored["profiles"][1]["values"]["workflow"]);
        let later = load(&MemoryFile::holding(stored));
        assert!(!appends(&later, DRAWN));
        assert!(appends(&later, LISTS));
    }
}

/// The lists make every end with the step, so a workflow they made is the
/// person's own from then on, or the next start would switch it on again.
#[test]
fn typed_keys_not_forwarded_before_are_appended_nowhere_and_stay_so() {
    for drawn in [false, true] {
        let file = file_before(drawn, 5, json!(false));
        let before: AppSettings = serde_json::from_value(file.stored().unwrap()).unwrap();
        let first = load(&file);
        let (stored, writes) = (file.stored().unwrap(), file.writes());
        let second = load(&file);
        assert_eq!((file.stored().unwrap(), file.writes()), (stored, writes));
        for settings in [&first, &second] {
            for id in EVERY {
                assert!(!appends(settings, id), "{id}");
                assert_eq!(does(settings, id), does(&before, id), "{id}");
            }
            assert_eq!(made_by_lists(settings), [false; 3]);
        }
    }
}

/// The setting counts as the versions that had it read it: missing at schema
/// 5 it is off, before that it was switched on once, whatever it said.
#[test]
fn what_the_setting_said_is_read_as_the_versions_before_read_it() {
    for (schema, forwarded, on) in [
        (5, json!(true), true),
        (5, json!(false), false),
        (5, Value::Null, false),
        (5, json!("yes"), true),
        (4, json!(false), true),
        (4, Value::Null, true),
    ] {
        let case = format!("schema {schema}: {forwarded}");
        let file = file_before(true, schema, forwarded);
        let settings = load(&file);
        let stored = file.stored().unwrap();
        assert!(stored.get("forward_typed_keys").is_none(), "{case}");
        for id in EVERY {
            assert_eq!(appends(&settings, id), on, "{case}, {id}");
        }
    }
}

/// An end shortcut changed or added on the page of the shortcuts does as the
/// workflow's other ends: one end alone with the step would have every other
/// throw away what is typed.
#[test]
fn an_end_changed_or_added_in_the_lists_appends_only_where_the_others_do() {
    for on in [false, true] {
        let file = file_before(on, 5, json!(on));
        load(&file);
        let change = |change: &dyn Fn(&mut Vec<crate::end_keys::EndKey>)| {
            let ends = |settings: &AppSettings| {
                let exits = workflow_of(&layer(settings, DEFAULT_PROFILE_ID)).exits;
                exits.iter().filter(|exit| ends_a_recording(exit)).count()
            };
            let (before, after) = crate::settings::update(&file, |settings| {
                change(&mut settings.default_values.as_mut().unwrap().end_keys);
                Ok(())
            })
            .unwrap();
            assert!(!lossless(
                after
                    .default_values
                    .as_ref()
                    .unwrap()
                    .workflow
                    .as_ref()
                    .unwrap()
            ));
            (
                appends(&load(&file), DEFAULT_PROFILE_ID),
                ends(&after) - ends(&before),
            )
        };
        if !on {
            let changed = change(&|ends| ends[0].append_text = "{Enter}".to_string());
            assert_eq!(changed, (false, 0));
        }
        let (appended, new) = change(&|ends| {
            ends.push(crate::end_keys::EndKey {
                id: "end_1797000000002".to_string(),
                shortcut: "f9".to_string(),
                ..Default::default()
            })
        });
        assert_eq!(appended, on);
        assert!(new > 0);
    }
}

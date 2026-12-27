//! A workflow of an older file, whose exits lead to rest with a key down:
//! complete wherever it is read, in the file as it was until a person
//! changes it.

use super::*;
use crate::workflow::complete::{testing::switched_on, COMPLETE};
use crate::workflow::edit::Target;
use crate::workflow::{make, Exit, On, REST};

/// The systems a template can be applied for here: it takes the keys the
/// system it runs on takes.
fn systems_changed_here() -> Vec<KeyPlatform> {
    match crate::settings::system_platform() {
        KeyPlatform::Linux => vec![KeyPlatform::Linux],
        _ => SYSTEMS.to_vec(),
    }
}

const LIBRARY: KeyboardImplementation = KeyboardImplementation::HandyKeys;

/// The settings as the last build wrote them, the defaults' workflow the
/// lists', or changed by a person where `changed`.
fn older(platform: KeyPlatform, changed: bool) -> AppSettings {
    let mut settings = crate::settings::loaded_for(&facts(platform), json!({}));
    settings.keyboard_implementation = LIBRARY;
    let values = settings.default_values.clone().unwrap();
    let hold_ms = settings.hold_threshold_ms;
    let mut made = from_lists(&values, hold_ms, platform, LIBRARY);
    let stored = if changed {
        made.workflow.circle_names.insert(1, "Runs on".to_string());
        let workflow = with_origins(&made.workflow, &made);
        let sha256 = changed_checksum(&values, hold_ms, platform, LIBRARY);
        changed_form(&workflow, &sha256, &values)
    } else {
        let sha256 = checksum(&values, hold_ms, platform, LIBRARY);
        stored_form(&made.workflow, &sha256, true)
    };
    settings.default_values.as_mut().unwrap().workflow = Some(stored.clone());
    settings.workflow = Some(stored);
    settings
}

fn stored_in(settings: &AppSettings) -> Value {
    of_layer(settings, DEFAULT_PROFILE_ID).unwrap().clone()
}

fn exits(stored: &Value) -> Vec<Exit> {
    Workflow::from_json(stored).unwrap().exits
}

/// F7 ends the recording that runs on as the start key does.
fn one_more_end(settings: &AppSettings) -> Edit {
    let end = exits(&stored_in(settings))
        .into_iter()
        .find(|exit| exit.from == 1 && exit.on == On::Press && !exit.steps.is_empty())
        .unwrap();
    Edit::AddExit {
        from: Target::Circle(1),
        on: On::Press,
        keys: Some("ctrl+f7".to_string()),
        ms: None,
        to: Target::Circle(REST),
        steps: end.steps,
        like: Some(end.id),
    }
}

#[test]
fn a_read_leaves_the_older_workflow_in_the_file_and_everybody_has_it_complete() {
    switched_on(|| {
        for platform in SYSTEMS {
            for changed in [false, true] {
                let mut settings = older(platform, changed);
                let before = settings.clone();
                settle(&mut settings, platform, None);
                assert_eq!(stored_in(&settings), stored_in(&before), "{platform:?}");
                assert_eq!(settings.workflow, before.workflow, "{platform:?}");
                assert!(!crate::profile_layers::propagate(&mut settings));
                let values = settings.default_values.clone().unwrap();
                let complete = followed(&settings, values.clone()).workflow.unwrap();
                assert!(complete.get(COMPLETE).is_some());
                let hold_ms = settings.hold_threshold_ms;
                let (made, source) = runs(&values, hold_ms, platform, LIBRARY);
                assert_eq!(source, Source::Stored, "{platform:?}, {changed}");
                assert_eq!(made.workflow.exits, exits(&complete));
                assert!(made.workflow.exits.len() > exits(&stored_in(&before)).len());
                assert!(make(&values, hold_ms, platform, LIBRARY).runs);
            }
        }
    });
}

#[test]
fn a_change_stores_it_complete_and_undo_brings_the_older_one_back() {
    switched_on(|| {
        for platform in SYSTEMS {
            let mut settings = older(platform, true);
            settle(&mut settings, platform, None);
            let before = stored_in(&settings);
            let edit = one_more_end(&settings);
            let done = edit_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform).unwrap();
            settle_after_change(&mut settings, platform, None);
            let after = stored_in(&settings);
            assert!(after.get(COMPLETE).is_some());
            assert!(exits(&after).len() > exits(&before).len() + 1);
            let undo = done.undo.unwrap();
            edit_layer(&mut settings, DEFAULT_PROFILE_ID, &undo, platform).unwrap();
            settle_after_change(&mut settings, platform, None);
            assert_eq!(stored_in(&settings), before, "{platform:?}");
        }
    });
}

#[test]
fn a_new_installation_and_a_template_store_a_complete_workflow() {
    switched_on(|| {
        use crate::workflow::templates::Template;
        for platform in systems_changed_here() {
            for template in Template::ALL {
                let mut settings = crate::settings::loaded_for(&facts(platform), json!({}));
                settle(&mut settings, platform, None);
                assert!(stored_in(&settings).get(COMPLETE).is_some());
                apply_template(&mut settings, DEFAULT_PROFILE_ID, template, platform).unwrap();
                settle_after_change(&mut settings, platform, None);
                let stored = Workflow::from_json(&stored_in(&settings)).unwrap();
                let again = crate::workflow::complete::complete(&stored);
                assert_eq!(again, stored, "{template:?} on {platform:?}");
            }
        }
    });
}

#[test]
fn with_the_switch_off_an_older_workflow_is_used_as_the_file_has_it() {
    for platform in SYSTEMS {
        for changed in [false, true] {
            let mut settings = older(platform, changed);
            settle(&mut settings, platform, None);
            let stored = stored_in(&settings);
            let values = settings.default_values.clone().unwrap();
            assert_eq!(
                followed(&settings, values.clone()).workflow,
                Some(stored.clone())
            );
            let kept = make(&values, settings.hold_threshold_ms, platform, LIBRARY);
            assert!(kept.runs && !kept.has_states());
            assert_eq!(kept.made.workflow.exits, exits(&stored));
        }
    }
}

#[test]
fn a_workflow_with_a_release_drawn_at_rest_runs_as_theirs_once_complete() {
    switched_on(|| {
        for platform in SYSTEMS {
            let settings = older(platform, true);
            let mut stored = stored_in(&settings);
            let key = exits(&stored).into_iter().find(|exit| exit.on == On::Press);
            let drawn = json!({"id": "d0", "from": 0, "on": "release", "keys": key.unwrap().keys, "to": 1, "steps": []});
            stored["exits"].as_array_mut().unwrap().push(drawn);
            let mut values = settings.default_values.clone().unwrap();
            values.workflow = Some(stored);
            let hold_ms = settings.hold_threshold_ms;
            let (_, source) = runs(&values, hold_ms, platform, LIBRARY);
            assert_eq!(source, Source::Stored, "{platform:?}");
        }
    });
}

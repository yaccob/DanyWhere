//! A workflow of an older file, whose exits lead to rest with a key down:
//! complete wherever it is read, in the file as it was until a person
//! changes it.

use super::*;
use crate::workflow::complete::{testing, testing::switched_off, testing::switched_on, COMPLETE};
use crate::workflow::edit::Target;
use crate::workflow::stored::runs::why_not;
use crate::workflow::templates::Template;
use crate::workflow::tests::{ending, exit};
use crate::workflow::{make, Exit, On, REST};

mod built;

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
    let settings = crate::settings::loaded_for(&facts(platform), json!({}));
    older_of(settings, platform, changed)
}

/// The circle of the recording that runs on: a command from outside starts it.
fn runs_on(exits: &[Exit]) -> u32 {
    let mut exits = exits.iter();
    let starts = exits.find(|exit| exit.from == REST && exit.on == On::Command);
    starts.unwrap().to
}

/// `settings` with the workflow of their defaults as the last build wrote it.
fn older_of(settings: AppSettings, platform: KeyPlatform, changed: bool) -> AppSettings {
    let name = |made: &mut Made| {
        let circle = runs_on(&made.workflow.exits);
        let name = "Runs on".to_string();
        made.workflow.circle_names.insert(circle, name);
    };
    older_with(settings, platform, changed.then_some(name))
}

/// [`older_of`] with what a person changed in it.
fn older_with(
    mut settings: AppSettings,
    platform: KeyPlatform,
    change: Option<impl FnOnce(&mut Made)>,
) -> AppSettings {
    settings.keyboard_implementation = LIBRARY;
    let values = settings.default_values.clone().unwrap();
    let hold_ms = settings.hold_threshold_ms;
    let mut made = from_lists(&values, hold_ms, platform, LIBRARY);
    let stored = if let Some(change) = change {
        change(&mut made);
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

/// The settings of a new installation with the keys of the first template.
fn first_template(platform: KeyPlatform) -> AppSettings {
    let mut settings = crate::settings::loaded_for(&facts(platform), json!({}));
    let lists = Template::OneKeyTapPostProcesses.lists(platform);
    let values = settings.default_values.as_mut().unwrap();
    values.start_keys = lists.start_keys;
    values.hold_keys = lists.hold_keys;
    values.end_keys = lists.end_keys;
    values.instruction_keys = lists.instruction_keys;
    settings
}

fn stored_in(settings: &AppSettings) -> Value {
    of_layer(settings, DEFAULT_PROFILE_ID).unwrap().clone()
}

fn exits(stored: &Value) -> Vec<Exit> {
    Workflow::from_json(stored).unwrap().exits
}

/// Whoever decides the dictations (`DecidedBy`), the page, the checks and the
/// picture have the workflow that one runs: the complete one where the rules
/// decide, else the one the file has.
#[test]
fn the_page_the_checks_and_the_picture_have_what_the_one_who_decides_runs() {
    use crate::profile_layers::Scope;
    use crate::transcription_coordinator::DecidedBy;
    use crate::workflow::{complete::complete, diagram::diagram, page, view};
    for platform in SYSTEMS {
        for changed in [false, true] {
            let mut settings = older(platform, changed);
            settle(&mut settings, platform, None);
            let as_stored = Workflow::from_json(&stored_in(&settings)).unwrap();
            let whole = complete(&as_stored);
            assert!(whole.exits.len() > as_stored.exits.len());
            for (who, runs) in [
                (DecidedBy::Coordinator, &as_stored),
                (DecidedBy::CoordinatorBesideRules, &as_stored),
                (DecidedBy::Rules, &whole),
            ] {
                let what = format!("{platform:?}, changed: {changed}, {who:?}");
                who.while_it_decides(|| {
                    let page = page::editing(&settings, &Scope::Defaults, platform).unwrap();
                    let boxes: Vec<&String> = page.exits.iter().map(|exit| &exit.id).collect();
                    let ids: Vec<&String> = runs.exits.iter().map(|exit| &exit.id).collect();
                    assert_eq!(boxes, ids, "the page, {what}");
                    let view = view::view(&settings, &Scope::Defaults, platform, false).unwrap();
                    assert!(view.diagram == diagram(runs), "the picture, {what}");
                    let values = settings.default_values.clone().unwrap();
                    let kept = make(&values, settings.hold_threshold_ms, platform, LIBRARY);
                    assert!(kept.runs, "{what}");
                    assert_eq!(kept.made.workflow.exits, runs.exits, "the checks, {what}");
                });
            }
        }
    }
}

/// F7 ends the recording that runs on as the start key does.
fn one_more_end(settings: &AppSettings) -> Edit {
    let exits = exits(&stored_in(settings));
    let circle = runs_on(&exits);
    let ends = |exit: &&Exit| {
        exit.from == circle
            && exit.on == On::Press
            && !exit.steps.is_empty()
            && testing::rests(&exits, exit.to)
    };
    let end = exits.iter().find(ends).unwrap().clone();
    Edit::AddExit {
        from: Target::Circle(circle),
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
    switched_off(|| {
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
    });
}

/// Letting go of the start key at rest starts a recording that runs on, drawn
/// on the page while nothing was completed yet.
#[test]
fn a_workflow_with_a_release_drawn_at_rest_is_still_the_one_that_runs() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows] {
        let mut settings = older_of(first_template(platform), platform, true);
        switched_off(|| settle(&mut settings, platform, None));
        let exits = exits(&stored_in(&settings));
        let from_rest = |on: On| {
            let mut exits = exits.iter();
            let found = exits.find(|exit| exit.from == REST && exit.on == on);
            found.unwrap().clone()
        };
        let (start, runs_on) = (from_rest(On::Press), from_rest(On::Command));
        let drawn = Edit::AddExit {
            from: Target::Circle(REST),
            on: On::Release,
            keys: start.keys,
            ms: None,
            to: Target::Circle(runs_on.to),
            steps: runs_on.steps,
            like: Some(start.id),
        };
        // Today rest is come to with no key down, and nothing there could be let
        // go of: such a box is turned down, and no state that waits gets it.
        let mut now = settings.clone();
        let refused = switched_on(|| {
            settle(&mut now, platform, None);
            edit_layer(&mut now, DEFAULT_PROFILE_ID, &drawn, platform).err()
        });
        let refused = refused.map(|refused| refused.code);
        assert_eq!(refused.as_deref(), Some("breaks:release-without-press"));
        switched_off(|| {
            edit_layer(&mut settings, DEFAULT_PROFILE_ID, &drawn, platform).unwrap();
            settle_after_change(&mut settings, platform, None);
        });
        let values = settings.default_values.clone().unwrap();
        let hold_ms = settings.hold_threshold_ms;
        let runs_now = || {
            let (_, source) = runs(&values, hold_ms, platform, LIBRARY);
            (source, why_not(&values, hold_ms, platform, LIBRARY))
        };
        switched_off(|| assert_eq!(runs_now(), (Source::Stored, None), "{platform:?}, before"));
        switched_on(|| assert_eq!(runs_now(), (Source::Stored, None), "{platform:?}, after"));
    }
}

/// Workflows completing would take something from, by why each stays as it
/// was: beside the first template's, what a person drew.
fn ones_that_stay() -> [(&'static str, Vec<Exit>); 3] {
    let start = || vec![Step::of(Action::StartRecording)];
    let press = |id, from, keys, to, steps| exit(id, from, On::Press, Some(keys), to, steps);
    let release = |from, keys, to, steps| exit("d0", from, On::Release, Some(keys), to, steps);
    // Ctrl+F9 to a circle of its own and back, in which T starts and ends.
    let with_f9 = |drawn| {
        vec![
            press("u1", REST, "ctrl+f9", 12, Vec::new()),
            press("u2", 12, "ctrl+f9", REST, Vec::new()),
            press("u3", 12, "t", 13, start()),
            press("u4", 13, "t", 12, ending()),
            drawn,
        ]
    };
    [
        // Ctrl+F9 pressed during a recording does nothing, and its release
        // after the end starts one: no press the check knows leads to it.
        (
            "Brings(\"release-without-press\")",
            with_f9(release(REST, "ctrl+f9", 1, start())),
        ),
        // The key that ended the recording is still down as a command from
        // outside starts the next.
        (
            "Loses(\"d0\")",
            vec![release(1, "ctrl+space", REST, ending())],
        ),
        // The same into the recording T starts: every way back to rest would
        // start again as the key goes up.
        (
            "Brings(\"release-without-press\")",
            with_f9(release(REST, "ctrl+f9", 13, start())),
        ),
    ]
}

#[test]
fn a_workflow_that_stays_as_it_was_runs_with_the_switch_on_as_with_it_off() {
    let platform = KeyPlatform::Macos;
    for (why, drawn) in ones_that_stay() {
        // Each does what the first of the lists' exits that starts or ends
        // does, and stands for its entry.
        let draw = |made: &mut Made| {
            for mut drawn in drawn {
                if let Some(first) = drawn.steps.first().cloned() {
                    let mut exits = made.workflow.exits.iter();
                    let like = exits.find(|exit| exit.steps.first() == Some(&first));
                    let like = like.unwrap();
                    drawn.steps = like.steps.clone();
                    let origin = made.origins[&like.id].clone();
                    made.origins.insert(drawn.id.clone(), origin);
                }
                made.workflow.exits.push(drawn);
            }
        };
        let mut settings = older_with(first_template(platform), platform, Some(draw));
        settle(&mut settings, platform, None);
        let hold_ms = settings.hold_threshold_ms;
        // What runs, what the page shows, and what one more change stores.
        let now = || {
            let mut settings = settings.clone();
            settle(&mut settings, platform, None);
            let values = settings.default_values.clone().unwrap();
            let refused = why_not(&values, hold_ms, platform, LIBRARY);
            assert_eq!(refused, None, "{why}");
            let kept = make(&values, hold_ms, platform, LIBRARY);
            assert!(kept.runs, "{why}");
            let shown = followed(&settings, values).workflow;
            let edit = one_more_end(&settings);
            edit_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform).unwrap();
            settle_after_change(&mut settings, platform, None);
            (kept, shown, stored_in(&settings))
        };
        let (off, shown_off, stored_off) = now();
        let stays = testing::stays(&off.made.workflow);
        assert_eq!(stays.as_deref(), Some(why));
        switched_on(|| {
            let (on, shown_on, stored_on) = now();
            assert_eq!(on.made.workflow, off.made.workflow, "{why}");
            assert_eq!(on.made.origins, off.made.origins, "{why}");
            assert_eq!(on.roles, off.roles, "{why}");
            assert_eq!((&on.idle, &on.heard), (&off.idle, &off.heard), "{why}");
            assert_eq!(shown_on, shown_off, "{why}");
            assert_eq!(stored_on, stored_off, "{why}");
        });
    }
}

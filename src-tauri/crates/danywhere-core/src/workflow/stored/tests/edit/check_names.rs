//! The check of the word lists' names as a step of its own
//! (`Action::CheckNames`): the lists' workflow has it in every end without
//! post-processing where the layer's switch is on, a person adds and takes
//! it away per end, and a switch or a recognizing step's own value from
//! before becomes the step once, at the read.

use super::*;
use crate::workflow::Exit;

pub(super) fn post_processes(exit: &Exit) -> bool {
    exit.steps.iter().any(|step| {
        matches!(
            step.action,
            Action::PostProcess | Action::PostProcessWithInstruction
        )
    })
}

fn recognized_at(exit: &Exit) -> Option<usize> {
    exit.steps
        .iter()
        .position(|step| step.action == Action::Recognize)
}

pub(super) fn checks(exit: &Exit) -> bool {
    exit.steps
        .iter()
        .any(|step| step.action == Action::CheckNames)
}

/// How many exits of `workflow` check the names, each of them an end
/// without post-processing with the check right after its recognition.
pub(super) fn checking_ends(workflow: &Workflow) -> usize {
    let mut count = 0;
    for exit in &workflow.exits {
        if !checks(exit) {
            continue;
        }
        count += 1;
        assert!(!post_processes(exit), "{exit:?}");
        let at = recognized_at(exit).expect("a check without a recognition");
        assert_eq!(exit.steps[at + 1].action, Action::CheckNames, "{exit:?}");
        assert_eq!(
            exit.steps
                .iter()
                .filter(|step| step.action == Action::CheckNames)
                .count(),
            1
        );
    }
    count
}

/// How many exits of `workflow` end a recording after recognizing it
/// without post-processing (a cut to the spoken instruction recognizes
/// too, and ends nothing).
pub(super) fn ends_without_post_processing(workflow: &Workflow) -> usize {
    workflow
        .exits
        .iter()
        .filter(|exit| {
            recognized_at(exit).is_some()
                && !post_processes(exit)
                && !exit
                    .steps
                    .iter()
                    .any(|step| step.action == Action::StartInstruction)
        })
        .count()
}

/// The two ends the tests of the check tell apart
/// (`end_keys::with_two_ends`) each have an exit on every system, and a
/// read of the settings keeps both.
#[test]
fn both_ends_the_tests_tell_apart_have_an_exit_on_every_system() {
    for platform in SYSTEMS {
        let factory = crate::settings::loaded_for(&facts(platform), json!({}));
        let mut settings = crate::end_keys::with_two_ends_on(factory, platform);
        settings.default_values = Some(ProfileValues::from_settings(&settings));
        let stored = serde_json::to_value(&settings).unwrap();
        let read = crate::settings::loaded_for(&facts(platform), stored);
        let values = layer(&read, DEFAULT_PROFILE_ID);
        assert_eq!(values.end_keys, settings.end_keys, "{platform:?}");
        assert_eq!(
            values.instruction_keys, settings.instruction_keys,
            "{platform:?}"
        );
        let made = from_lists(
            &values,
            read.hold_threshold_ms,
            platform,
            read.keyboard_implementation,
        );
        for end in &values.end_keys {
            let exit = Origin::Ends(crate::end_keys::EndChoice::Key(end.id.clone()));
            assert!(
                made.origins.values().any(|origin| *origin == exit),
                "{platform:?} {}",
                end.id
            );
        }
    }
}

/// `workflow` without the check and without its note of what it was made
/// from, whose checksum follows the switch.
fn without_checks(workflow: &Workflow) -> Workflow {
    let mut workflow = workflow.clone();
    workflow.extra.remove(FROM_LISTS);
    for exit in &mut workflow.exits {
        exit.steps.retain(|step| step.action != Action::CheckNames);
    }
    workflow
}

#[test]
fn the_lists_put_the_check_into_every_end_without_post_processing_where_the_switch_is_on() {
    use crate::settings::PostProcessMode;
    let settings = three_profiles();
    let defaults = layer(&settings, DEFAULT_PROFILE_ID);
    let mut checked = 0;
    for platform in SYSTEMS {
        for library in LIBRARIES {
            for mode in [
                PostProcessMode::WithInstructionKey,
                PostProcessMode::Always,
                PostProcessMode::Never,
            ] {
                let mut values = defaults.clone();
                values.post_process_mode = mode;
                values.word_list_llm_check = false;
                let off = from_lists(&values, 300, platform, library).workflow;
                values.word_list_llm_check = true;
                let on = from_lists(&values, 300, platform, library).workflow;
                assert_eq!(checking_ends(&off), 0);
                let count = checking_ends(&on);
                assert_eq!(count, ends_without_post_processing(&on), "{mode:?}");
                checked += count;
                // Nothing else differs.
                assert_eq!(without_checks(&on), off);
                let context = CheckContext::new(platform, library);
                assert_eq!(errors(&check(&on, &context)), Vec::<&Problem>::new());
            }
        }
    }
    assert!(checked > 0);
}

#[test]
fn the_switch_counts_in_the_checksum_only_where_it_is_on() {
    let settings = three_profiles();
    let mut values = layer(&settings, DEFAULT_PROFILE_ID);
    values.word_list_llm_check = false;
    let library = settings.keyboard_implementation;
    let off = checksum(&values, 300, platform(), library);
    // As before the step: a switch that is off changes no workflow's note.
    let before = serde_json::json!({
        "start_keys": values.start_keys,
        "hold_keys": values.hold_keys,
        "end_keys": values.end_keys,
        "instruction_keys": values.instruction_keys,
        "post_process_mode": values.post_process_mode,
        "hold_ms": 300,
        "system": format!("{:?}", platform()),
        "keyboard": library,
    });
    let digest = <sha2::Sha256 as sha2::Digest>::digest(before.to_string().as_bytes());
    let before: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(off, before);
    values.word_list_llm_check = true;
    assert_ne!(checksum(&values, 300, platform(), library), off);
}

#[test]
fn the_switch_turned_on_makes_the_lists_workflow_anew_with_the_check() {
    let mut settings = three_profiles();
    assert_eq!(
        checking_ends(&workflow_of(&layer(&settings, DEFAULT_PROFILE_ID))),
        0
    );
    settings
        .default_values
        .as_mut()
        .unwrap()
        .word_list_llm_check = true;
    settle_after_change(&mut settings, platform(), None);
    let workflow = workflow_of(&layer(&settings, DEFAULT_PROFILE_ID));
    assert!(note(&settings, DEFAULT_PROFILE_ID).lossless);
    assert!(checking_ends(&workflow) > 0);
    let (made, source) = what_runs(&settings, DEFAULT_PROFILE_ID);
    assert_eq!(source, Source::Stored);
    assert_eq!(checking_ends(&made.workflow), checking_ends(&workflow));
}

#[test]
fn a_profile_whose_own_switch_differs_holds_its_own_workflow() {
    let mut settings = three_profiles();
    let follows = settings
        .profiles
        .iter_mut()
        .find(|profile| profile.id == FOLLOWS)
        .unwrap();
    follows.values.word_list_llm_check = true;
    follows.own.insert("word_list_llm_check".to_string());
    settle_after_change(&mut settings, platform(), None);
    let own = layer(&settings, FOLLOWS);
    assert!(own.workflow.is_some());
    assert!(checking_ends(&workflow_of(&own)) > 0);
    assert_eq!(
        checking_ends(&workflow_of(&layer(&settings, DEFAULT_PROFILE_ID))),
        0
    );
}

/// An end without post-processing of the defaults' lists' workflow.
fn end_without_post_processing(settings: &AppSettings) -> Exit {
    from_lists(
        &layer(settings, DEFAULT_PROFILE_ID),
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    )
    .workflow
    .exits
    .into_iter()
    .find(|exit| {
        recognized_at(exit).is_some()
            && !post_processes(exit)
            && exit.steps.iter().any(|step| step.action == Action::Insert)
    })
    .expect("an end without post-processing")
}

fn with_check_at(exit: &Exit, after: Action) -> Vec<Step> {
    let mut steps = exit.steps.clone();
    let at = steps.iter().position(|step| step.action == after).unwrap();
    steps.insert(at + 1, Step::of(Action::CheckNames));
    steps
}

#[test]
fn the_check_added_to_an_end_runs_and_elsewhere_stops_it() {
    let mut settings = three_profiles();
    let exit = end_without_post_processing(&settings);
    // Right after the recognition: stored, and the dictation that ends
    // there checks the names, the switch off.
    let steps = with_check_at(&exit, Action::Recognize);
    let edit = alike(&settings, DEFAULT_PROFILE_ID, platform(), &exit.id, &steps);
    edit_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform()).unwrap();
    let (made, source) = what_runs(&settings, DEFAULT_PROFILE_ID);
    assert_eq!(source, Source::Stored);
    let now = made
        .workflow
        .exits
        .iter()
        .find(|e| e.id == exit.id)
        .unwrap();
    assert_eq!(now.steps, steps);
    assert!(crate::end_steps::checks_names(&now.steps));
    // One end's step says nothing of the others: the layer's switch stays.
    settle(&mut settings, platform(), None);
    assert!(!layer(&settings, DEFAULT_PROFILE_ID).word_list_llm_check);

    let mut settings = three_profiles();
    // After History: kept as drawn, and that end doesn't run.
    let late = with_check_at(&exit, Action::History);
    edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::SetSteps {
            exit: exit.id.clone(),
            steps: late.clone(),
        },
        platform(),
    )
    .unwrap();
    let (made, source) = what_runs(&settings, DEFAULT_PROFILE_ID);
    let mut exits = made.workflow.exits.iter();
    let kept = exits.find(|one| one.id == exit.id).unwrap();
    assert_eq!((&kept.steps, source), (&late, Source::Stored));
    assert!(!runnable(&made, None).runs_somewhere(kept.triggers().next().unwrap()));

    let mut settings = three_profiles();
    // Beside a post-processing step: kept, and that end doesn't run.
    let mut beside = with_check_at(&exit, Action::Recognize);
    beside.insert(3, Step::of(Action::PostProcess));
    edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::SetSteps {
            exit: exit.id.clone(),
            steps: beside,
        },
        platform(),
    )
    .unwrap();
    let (made, source) = what_runs(&settings, DEFAULT_PROFILE_ID);
    assert_eq!(source, Source::Stored);
    let runnable = runnable(&made, None);
    let mut told = runnable.not_running().iter();
    let told = told.find(|one| one.id == exit.id).unwrap();
    let (code, exit) = ("check-names-beside-post-process".to_string(), exit.id);
    assert_eq!(told.lacks, [Lacks::Fault { exit, code }]);
}

/// The defaults' workflow a person changed before there was the step.
fn changed_before_the_step() -> AppSettings {
    let (mut settings, _) = edited_defaults();
    let stored = settings.default_values.as_mut().unwrap().workflow.as_mut();
    let note = stored.unwrap()[FROM_LISTS].as_object_mut().unwrap();
    note.remove("names_check");
    settings
}

#[test]
fn a_changed_workflow_takes_the_switch_once_as_the_check() {
    let mut settings = changed_before_the_step();
    let before = without_checks(&workflow_of(&layer(&settings, DEFAULT_PROFILE_ID)));
    assert_eq!(checking_ends(&before), 0);
    settings
        .default_values
        .as_mut()
        .unwrap()
        .word_list_llm_check = true;
    settle(&mut settings, platform(), None);
    let after = workflow_of(&layer(&settings, DEFAULT_PROFILE_ID));
    assert!(!note(&settings, DEFAULT_PROFILE_ID).lossless);
    assert_eq!(checking_ends(&after), ends_without_post_processing(&after));
    assert!(checking_ends(&after) > 0);
    assert_eq!(without_checks(&after), before);
    let (_, source) = what_runs(&settings, DEFAULT_PROFILE_ID);
    assert_eq!(source, Source::Stored);
    // Once: a second read changes nothing.
    let settled = settings.clone();
    settle(&mut settings, platform(), None);
    assert_eq!(
        serde_json::to_value(&settings).unwrap(),
        serde_json::to_value(&settled).unwrap()
    );
    // Once taken, the steps alone decide: the switch turned off beside them
    // takes none away and is not written back.
    settings
        .default_values
        .as_mut()
        .unwrap()
        .word_list_llm_check = false;
    settle(&mut settings, platform(), None);
    assert_eq!(
        body(&workflow_of(&layer(&settings, DEFAULT_PROFILE_ID))),
        body(&after)
    );
    assert!(!layer(&settings, DEFAULT_PROFILE_ID).word_list_llm_check);
}

/// The defaults' changed workflow with `value` as the recognizing step's
/// own switch in every end without post-processing, as the page stored it
/// before the step.
fn with_own_switch(settings: &mut AppSettings, value: bool) {
    let defaults = settings.default_values.as_mut().unwrap();
    let stored = defaults.workflow.as_mut().unwrap();
    for exit in stored["exits"].as_array_mut().unwrap() {
        let steps = exit["steps"].as_array_mut().unwrap();
        let post_processes = steps.iter().any(|step| {
            step["do"]
                .as_str()
                .is_some_and(|name| name.starts_with("post_process"))
        });
        if post_processes {
            continue;
        }
        for step in steps.iter_mut() {
            if step["do"] == "recognize" {
                step["values"] = serde_json::json!({ "word_list_llm_check": value });
            }
        }
    }
}

#[test]
fn a_recognizing_step_s_own_switch_becomes_the_check_at_the_read() {
    for (layer_switch, own) in [(false, true), (true, false)] {
        let mut settings = changed_before_the_step();
        let before = without_checks(&workflow_of(&layer(&settings, DEFAULT_PROFILE_ID)));
        settings
            .default_values
            .as_mut()
            .unwrap()
            .word_list_llm_check = layer_switch;
        with_own_switch(&mut settings, own);
        settle(&mut settings, platform(), None);
        let after = workflow_of(&layer(&settings, DEFAULT_PROFILE_ID));
        // The value is gone from every step, and the check is where it was on.
        assert!(after
            .exits
            .iter()
            .flat_map(|exit| &exit.steps)
            .all(|step| step.values.is_empty()));
        let expected = if own {
            ends_without_post_processing(&after)
        } else {
            0
        };
        assert_eq!(checking_ends(&after), expected, "{layer_switch} {own}");
        assert_eq!(without_checks(&after), before);
        assert_eq!(
            layer(&settings, DEFAULT_PROFILE_ID).word_list_llm_check,
            layer_switch
        );
        let (_, source) = what_runs(&settings, DEFAULT_PROFILE_ID);
        assert_eq!(source, Source::Stored);
    }
}

//! The check of the word lists' names over the life of a layer: after the
//! update, after the step was taken away or added and undone, after the
//! lists make the workflow anew, and in a profile whose own switch differs
//! from the defaults'. Measure of all: no text goes to a language model
//! that didn't before without the person asking for it, and where the step
//! was taken away nothing checks any more.

use super::check_names::{checking_ends, checks, ends_without_post_processing, post_processes};
use super::*;
use crate::settings::PostProcessMode;

const SWITCH: &str = "word_list_llm_check";

/// `value` as a version before the step wrote it: no workflow notes that
/// its steps say who checks.
fn from_before(mut value: Value) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(map) => {
                map.remove("names_check");
                map.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut value);
    value
}

/// The file of a version before the step: the defaults' workflow changed on
/// the page (its press end on F5) where `changed`, the switch of the
/// defaults, and `own`, that of the profile that follows them.
fn file_before(changed: bool, defaults: bool, own: Option<bool>) -> MemoryFile {
    let mut settings = if changed {
        edited_defaults().0
    } else {
        three_profiles()
    };
    settings
        .default_values
        .as_mut()
        .unwrap()
        .word_list_llm_check = defaults;
    for profile in settings.profiles.iter_mut() {
        profile.values.word_list_llm_check = defaults;
        if let (FOLLOWS, Some(own)) = (profile.id.as_str(), own) {
            profile.values.word_list_llm_check = own;
            profile.own.insert(SWITCH.to_string());
        }
    }
    settings.word_list_llm_check = defaults;
    MemoryFile::holding(from_before(serde_json::to_value(settings).unwrap()))
}

fn read(memory: &MemoryFile) -> AppSettings {
    crate::settings::load(memory)
}

/// Layer `id`'s workflow, which has to be the one that runs.
fn running(memory: &MemoryFile, id: &str) -> Workflow {
    let settings = read(memory);
    let (made, source) = what_runs(&settings, id);
    assert_eq!(source, Source::Stored, "{id}");
    assert_eq!(made.workflow, body(&workflow_of(&layer(&settings, id))));
    made.workflow
}

fn change(memory: &MemoryFile, id: &str, edit: &Edit) -> Done {
    let mut done = None;
    crate::settings::update(memory, |settings| {
        done = Some(edit_layer(settings, id, edit, platform()).map_err(|refused| refused.code)?);
        Ok(())
    })
    .unwrap();
    done.unwrap()
}

/// The steps of an exit with the check right after its recognition, or
/// without it.
fn steps_with(exit: &crate::workflow::Exit, check: bool) -> Vec<Step> {
    let mut steps = exit.steps.clone();
    steps.retain(|step| step.action != Action::CheckNames);
    if check {
        let at = steps
            .iter()
            .position(|step| step.action == Action::Recognize)
            .unwrap();
        steps.insert(at + 1, Step::of(Action::CheckNames));
    }
    steps
}

/// Gives every box of the end `exit` of layer `id` is, a command's too, the
/// steps `steps` says, in one change: they stay one end.
fn change_end(
    memory: &MemoryFile,
    id: &str,
    exit: &crate::workflow::Exit,
    steps: impl Fn(&crate::workflow::Exit) -> Vec<Step>,
) -> Done {
    let (made, _) = what_runs(&read(memory), id);
    let groups = crate::workflow::edit::of_end::end_groups(&made.workflow, &made);
    let its = groups.get(&exit.id).expect("an end");
    let exits = made.workflow.exits.iter();
    let edits = exits
        .filter(|other| groups.get(&other.id) == Some(its))
        .map(|other| Edit::SetSteps {
            exit: other.id.clone(),
            steps: steps(other),
        })
        .collect();
    change(memory, id, &Edit::Several { edits })
}

/// The exits of a key of layer `id` that end without post-processing, by id.
fn plain_ends(memory: &MemoryFile, id: &str) -> Vec<crate::workflow::Exit> {
    running(memory, id)
        .exits
        .into_iter()
        .filter(|exit| {
            exit.on != On::Command
                && !post_processes(exit)
                && exit.steps.iter().any(|step| step.action == Action::Insert)
                && exit
                    .steps
                    .iter()
                    .any(|step| step.action == Action::Recognize)
        })
        .collect()
}

/// Takes the check away from every end of layer `id`, one after the other.
fn take_away_everywhere(memory: &MemoryFile, id: &str) {
    for _ in 0..50 {
        let Some(exit) = running(memory, id).exits.into_iter().find(checks) else {
            return;
        };
        change_end(memory, id, &exit, |exit| steps_with(exit, false));
    }
    panic!("the check comes back each time it is taken away");
}

fn set_mode(memory: &MemoryFile, mode: PostProcessMode) {
    crate::settings::update(memory, |settings| {
        crate::profile_layers::set_value(
            settings,
            &Scope::Defaults,
            "post_process_mode",
            serde_json::to_value(mode).unwrap(),
        )
    })
    .unwrap();
}

/// The starting picture of layer `id`.
fn start_anew(memory: &MemoryFile, id: &str) {
    let factory = crate::workflow::page::factory_values();
    crate::settings::update(memory, |settings| {
        start_over(settings, id, &factory, platform()).map_err(|refused| refused.code)
    })
    .unwrap();
}

/// Reading the file again and again changes nothing.
fn settled(memory: &MemoryFile) {
    let once = read(memory);
    crate::settings::update(memory, |_| Ok(())).unwrap();
    let again = read(memory);
    assert_eq!(
        serde_json::to_value(&once).unwrap(),
        serde_json::to_value(&again).unwrap()
    );
    let mut settings = again.clone();
    let kept = kept_of(memory);
    let done = settle(&mut settings, platform(), Some(&kept));
    assert!(!done.changed);
    assert_eq!(done.kept, kept);
}

#[test]
fn the_last_check_taken_away_stays_away() {
    for changed in [false, true] {
        let memory = file_before(changed, true, None);
        assert!(checking_ends(&running(&memory, DEFAULT_PROFILE_ID)) > 0);
        take_away_everywhere(&memory, DEFAULT_PROFILE_ID);
        settled(&memory);
        for id in [DEFAULT_PROFILE_ID, FOLLOWS] {
            assert_eq!(checking_ends(&running(&memory, id)), 0, "{changed} {id}");
        }
    }
}

#[test]
fn a_check_added_and_undone_leaves_none() {
    for changed in [false, true] {
        let memory = file_before(changed, false, None);
        let before = running(&memory, DEFAULT_PROFILE_ID);
        let exit = plain_ends(&memory, DEFAULT_PROFILE_ID).remove(0);
        let done = change(
            &memory,
            DEFAULT_PROFILE_ID,
            &Edit::SetStepsOfEnd {
                exit: exit.id.clone(),
                steps: steps_with(&exit, true),
            },
        );
        settled(&memory);
        let added = running(&memory, DEFAULT_PROFILE_ID);
        assert!(checking_ends(&added) > 0);
        assert!(!read(&memory).default_values.unwrap().word_list_llm_check);
        change(&memory, DEFAULT_PROFILE_ID, &done.undo.unwrap());
        settled(&memory);
        assert_eq!(bare(&running(&memory, DEFAULT_PROFILE_ID)), bare(&before));
        // And the other way: taken away and undone.
        let memory = file_before(changed, true, None);
        let before = running(&memory, DEFAULT_PROFILE_ID);
        let mut exits = before.exits.iter();
        let exit = exits.find(|exit| exit.on != On::Command && checks(exit));
        let exit = exit.unwrap();
        let done = change(
            &memory,
            DEFAULT_PROFILE_ID,
            &Edit::SetStepsOfEnd {
                exit: exit.id.clone(),
                steps: steps_with(exit, false),
            },
        );
        change(&memory, DEFAULT_PROFILE_ID, &done.undo.unwrap());
        settled(&memory);
        assert_eq!(bare(&running(&memory, DEFAULT_PROFILE_ID)), bare(&before));
        assert!(read(&memory).default_values.unwrap().word_list_llm_check);
    }
}

/// The defaults' switch and one end's check set otherwise: added to one end
/// where the switch is off, taken from one where it is on.
fn one_end_otherwise(switch: bool) -> MemoryFile {
    let memory = file_before(false, switch, None);
    let ends = plain_ends(&memory, DEFAULT_PROFILE_ID);
    change(
        &memory,
        DEFAULT_PROFILE_ID,
        &Edit::SetStepsOfEnd {
            exit: ends[0].id.clone(),
            steps: steps_with(&ends[0], !switch),
        },
    );
    let now = running(&memory, DEFAULT_PROFILE_ID);
    let checking = checking_ends(&now);
    assert!(checking > 0, "{switch}");
    assert!(checking < ends_without_post_processing(&now), "{switch}");
    settled(&memory);
    memory
}

#[test]
fn one_end_s_check_never_switches_the_others_on_by_another_mode_or_a_workflow_made_anew() {
    for switch in [false, true] {
        // Another mode, which goes into what is drawn, and back.
        let memory = one_end_otherwise(switch);
        let drawn = running(&memory, DEFAULT_PROFILE_ID);
        let then = layer(&read(&memory), DEFAULT_PROFILE_ID).post_process_mode;
        for mode in [PostProcessMode::Always, then] {
            set_mode(&memory, mode);
            settled(&memory);
            for id in [DEFAULT_PROFILE_ID, FOLLOWS] {
                let now = running(&memory, id);
                assert!(!note(&read(&memory), id).lossless);
                assert!(
                    checking_ends(&now) <= checking_ends(&drawn),
                    "{switch} {id}"
                );
            }
        }
        assert_eq!(bare(&running(&memory, DEFAULT_PROFILE_ID)), bare(&drawn));
        // The starting picture, after that and at once.
        start_anew(&memory, DEFAULT_PROFILE_ID);
        assert_eq!(checking_ends(&running(&memory, DEFAULT_PROFILE_ID)), 0);
        let memory = one_end_otherwise(switch);
        start_anew(&memory, DEFAULT_PROFILE_ID);
        settled(&memory);
        for id in [DEFAULT_PROFILE_ID, FOLLOWS] {
            assert_eq!(checking_ends(&running(&memory, id)), 0, "{switch} {id}");
        }
        // Other keys: one more that starts and ends without post-processing
        // (on Linux a start shortcut needs an end on its keys,
        // `start_keys::still_starts`).
        let memory = one_end_otherwise(switch);
        let before = running(&memory, DEFAULT_PROFILE_ID);
        let refused = crate::settings::update(&memory, |settings| {
            let defaults = settings.default_values.as_ref().unwrap();
            let mut starts = defaults.start_keys.clone();
            let mut start = starts[0].clone();
            start.id = "start_1795307930099".to_string();
            start.shortcut = "f9".to_string();
            starts.push(start);
            let mut ends = defaults.end_keys.clone();
            let mut end = ends[0].clone();
            end.id = "end_1795307930099".to_string();
            end.shortcut = "f9".to_string();
            end.post_processes = false;
            ends.push(end);
            crate::profile_layers::set_default_values(
                settings,
                &[
                    ("start_keys", serde_json::to_value(starts).unwrap()),
                    ("end_keys", serde_json::to_value(ends).unwrap()),
                ],
            )
        })
        .unwrap_err();
        // Where that start leads only the drawing says.
        assert!(refused.starts_with(STAYS), "{refused}");
        settled(&memory);
        assert_eq!(running(&memory, DEFAULT_PROFILE_ID), before);
        // A template.
        let memory = one_end_otherwise(switch);
        let before = running(&memory, DEFAULT_PROFILE_ID);
        let mut undo = None;
        crate::settings::update(&memory, |settings| {
            undo = Some(
                apply_template(
                    settings,
                    DEFAULT_PROFILE_ID,
                    crate::workflow::templates::Template::ALL[0],
                    platform(),
                )
                .map_err(|refused| refused.code)?,
            );
            Ok(())
        })
        .unwrap();
        settled(&memory);
        assert_eq!(checking_ends(&running(&memory, DEFAULT_PROFILE_ID)), 0);
        // Taken back, it is what it was.
        crate::settings::update(&memory, |settings| {
            undo_template(settings, undo.as_ref().unwrap()).map_err(|refused| refused.code)
        })
        .unwrap();
        settled(&memory);
        assert_eq!(running(&memory, DEFAULT_PROFILE_ID), before);
        assert_eq!(
            read(&memory).default_values.unwrap().word_list_llm_check,
            switch
        );
    }
}

#[test]
fn a_profile_that_kept_its_own_lists_checks_on_when_the_defaults_are_made_anew() {
    // The defaults' one end without the check says nothing of a profile
    // with an end shortcut of its own, which checks in every end.
    let memory = one_end_otherwise(true);
    assert!(checking_ends(&running(&memory, WORK)) > 0);
    start_anew(&memory, DEFAULT_PROFILE_ID);
    settled(&memory);
    assert_eq!(checking_ends(&running(&memory, DEFAULT_PROFILE_ID)), 0);
    let work = running(&memory, WORK);
    assert!(checking_ends(&work) > 0);
    assert_eq!(checking_ends(&work), ends_without_post_processing(&work));
}

#[test]
fn a_profile_s_own_switch_over_the_defaults_changed_workflow_checks_as_before_the_update() {
    for (defaults, own) in [(false, true), (true, false)] {
        let memory = file_before(true, defaults, Some(own));
        for _ in 0..2 {
            for (id, switch) in [(DEFAULT_PROFILE_ID, defaults), (FOLLOWS, own)] {
                let workflow = running(&memory, id);
                // The keys and the hold time a person set still go.
                assert_eq!(workflow.hold_ms, 700, "{id}");
                assert!(workflow
                    .exits
                    .iter()
                    .any(|exit| exit.keys.as_deref() == Some("f5")));
                let expected = if switch {
                    ends_without_post_processing(&workflow)
                } else {
                    0
                };
                assert_eq!(checking_ends(&workflow), expected, "{id} {defaults} {own}");
                assert_eq!(switch, checking_ends(&workflow) > 0);
            }
            settled(&memory);
        }
        // Afterwards: a change of the defaults' steps leaves the profile's.
        let exit = plain_ends(&memory, DEFAULT_PROFILE_ID).remove(0);
        let profile = running(&memory, FOLLOWS);
        change(
            &memory,
            DEFAULT_PROFILE_ID,
            &Edit::SetStepsOfEnd {
                exit: exit.id.clone(),
                steps: steps_with(&exit, !defaults),
            },
        );
        settled(&memory);
        assert_eq!(running(&memory, FOLLOWS), profile);
        // And the profile's own step goes for good.
        take_away_everywhere(&memory, FOLLOWS);
        settled(&memory);
        assert_eq!(checking_ends(&running(&memory, FOLLOWS)), 0);
        // Its starting picture is the defaults' workflow.
        start_anew(&memory, FOLLOWS);
        settled(&memory);
        assert_eq!(
            running(&memory, FOLLOWS),
            running(&memory, DEFAULT_PROFILE_ID)
        );
    }
}

#[test]
fn a_post_processing_taken_away_never_comes_back_in_a_profile_with_a_switch_of_its_own() {
    // The defaults post-process in one end less than their lists say; a
    // profile that follows them has another switch.
    for (defaults, own) in [(false, true), (true, false)] {
        let memory = file_before(false, false, None);
        set_mode(&memory, PostProcessMode::Always);
        let exit = running(&memory, DEFAULT_PROFILE_ID)
            .exits
            .into_iter()
            .find(|exit| {
                let mut steps = exit.steps.iter();
                exit.on != On::Command && steps.any(|step| step.action == Action::PostProcess)
            })
            .expect("an end that post-processes");
        let mut steps = exit.steps.clone();
        steps.retain(|step| step.action != Action::PostProcess);
        change(
            &memory,
            DEFAULT_PROFILE_ID,
            &Edit::SetStepsOfEnd {
                exit: exit.id.clone(),
                steps,
            },
        );
        let mut settings = read(&memory);
        settings
            .default_values
            .as_mut()
            .unwrap()
            .word_list_llm_check = defaults;
        for profile in settings.profiles.iter_mut() {
            profile.values.word_list_llm_check = defaults;
            if profile.id == FOLLOWS {
                profile.values.word_list_llm_check = own;
                profile.own.insert(SWITCH.to_string());
            }
        }
        let memory = MemoryFile::holding(from_before(serde_json::to_value(settings).unwrap()));
        let now = running(&memory, FOLLOWS);
        let now = now.exits.iter().find(|other| other.id == exit.id).unwrap();
        assert!(!post_processes(now), "{defaults} {own}");
        assert_eq!(checks(now), own);
    }
}

#[test]
fn a_second_read_changes_nothing_whatever_the_switches() {
    for changed in [false, true] {
        for defaults in [false, true] {
            for own in [None, Some(false), Some(true)] {
                let memory = file_before(changed, defaults, own);
                settled(&memory);
                settled(&memory);
            }
        }
    }
}

/// `memory` after an older app, which knows no workflow, started and the
/// person set the switch of the defaults there to `switch`.
fn through_an_older_app(memory: &MemoryFile, switch: Option<bool>) -> MemoryFile {
    let mut stored = without_workflows(memory.stored().unwrap());
    if let Some(switch) = switch {
        stored[SWITCH] = json!(switch);
        stored["default_values"][SWITCH] = json!(switch);
        for profile in stored["profiles"].as_array_mut().unwrap() {
            let own = profile["own"]
                .as_array()
                .is_some_and(|own| own.iter().any(|field| field == SWITCH));
            if !own {
                profile["values"][SWITCH] = json!(switch);
            }
        }
    }
    MemoryFile::holding(stored).with_kept(memory.kept().unwrap())
}

#[test]
fn an_older_app_in_between_leaves_the_steps_unless_the_person_set_its_switch() {
    for switch in [false, true] {
        let memory = one_end_otherwise(switch);
        let before = running(&memory, DEFAULT_PROFILE_ID);
        let same = through_an_older_app(&memory, None);
        assert_eq!(running(&same, DEFAULT_PROFILE_ID), before);
        settled(&same);
        // Switched off there: nothing checks any more, whatever a step said.
        let memory = one_end_otherwise(true);
        let off = through_an_older_app(&memory, Some(false));
        assert_eq!(checking_ends(&running(&off, DEFAULT_PROFILE_ID)), 0);
        settled(&off);
        // Switched on there: every end without post-processing.
        let memory = one_end_otherwise(false);
        let on = through_an_older_app(&memory, Some(true));
        let now = running(&on, DEFAULT_PROFILE_ID);
        assert_eq!(checking_ends(&now), ends_without_post_processing(&now));
        settled(&on);
    }
}

#[test]
fn the_setup_s_switch_puts_the_check_into_a_changed_workflow_that_has_none() {
    let memory = file_before(true, false, None);
    let switch_on = || {
        crate::settings::update(&memory, |settings| {
            crate::word_list_check::switch_on(settings);
            Ok(())
        })
        .unwrap()
    };
    // In the profile in use; it has lists of its own here, so the defaults'
    // workflow is changed with that profile's by the switch they share.
    crate::settings::update(&memory, |settings| {
        crate::profiles::switch_to(settings, DEFAULT_PROFILE_ID, false).map(|_| ())
    })
    .unwrap();
    switch_on();
    settled(&memory);
    let now = running(&memory, DEFAULT_PROFILE_ID);
    assert_eq!(checking_ends(&now), ends_without_post_processing(&now));
    assert_eq!(now.hold_ms, 700);
    // One end without it stays so when the setup saves a name again.
    let mut exits = now.exits.iter();
    let exit = exits.find(|exit| exit.on != On::Command && checks(exit));
    let exit = exit.unwrap();
    change(
        &memory,
        DEFAULT_PROFILE_ID,
        &Edit::SetStepsOfEnd {
            exit: exit.id.clone(),
            steps: steps_with(exit, false),
        },
    );
    let before = running(&memory, DEFAULT_PROFILE_ID);
    switch_on();
    assert_eq!(running(&memory, DEFAULT_PROFILE_ID), before);
}

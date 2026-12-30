//! The templates as values: their lists per system, the factory's left as
//! it is, and each a workflow the checks let run, on every system with
//! both keyboard libraries.

use super::*;
use crate::settings::KeyboardImplementation;
use crate::workflow::change::apply;
use crate::workflow::edit::EditContext;
use crate::workflow::ends::ends_a_recording;
use crate::workflow::{check, errors, from_lists, CheckContext, Problem, REST};

const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];
const LIBRARIES: [KeyboardImplementation; 2] = [
    KeyboardImplementation::HandyKeys,
    KeyboardImplementation::Tauri,
];

/// The factory's values on `platform` with `template`'s lists.
pub(in crate::workflow) fn values_of(
    template: Template,
    platform: KeyPlatform,
) -> crate::profiles::ProfileValues {
    let facts = crate::settings::SystemFacts {
        platform: Some(platform),
        ..Default::default()
    };
    let settings = crate::settings::loaded_for(&facts, serde_json::json!({}));
    let mut values = settings.default_values.clone().unwrap();
    let lists = template.lists(platform);
    values.start_keys = lists.start_keys;
    values.hold_keys = lists.hold_keys;
    values.end_keys = lists.end_keys;
    values.instruction_keys = lists.instruction_keys;
    values.post_process_mode = crate::settings::PostProcessMode::default();
    values.workflow = None;
    values
}

#[test]
fn the_factory_s_combinations_stay_as_they_are_on_every_system() {
    assert_eq!(
        factory_combinations_on(KeyPlatform::Macos),
        ("ctrl+space", "ctrl+shift+space")
    );
    assert_eq!(
        factory_combinations_on(KeyPlatform::Windows),
        ("ctrl+space", "ctrl+shift+space")
    );
    assert_eq!(
        factory_combinations_on(KeyPlatform::Linux),
        ("ctrl+alt+space", "ctrl+alt+shift+space")
    );
}

#[test]
fn the_template_a_new_installation_has_is_the_factory_s_lists_bit_for_bit() {
    // A new installation's settings are made for the system the build is
    // for; the other systems' factory lists are the functions themselves.
    {
        let platform = crate::settings::system_platform();
        let factory = crate::settings::get_default_settings();
        let lists = Template::OneKeyTapPostProcesses.lists(platform);
        let json = |value: &dyn erased::Json| value.json();
        assert_eq!(
            json(&lists.start_keys),
            json(&factory.start_keys),
            "{platform:?}"
        );
        assert_eq!(
            json(&lists.hold_keys),
            json(&factory.hold_keys),
            "{platform:?}"
        );
        assert_eq!(
            json(&lists.end_keys),
            json(&factory.end_keys),
            "{platform:?}"
        );
        assert_eq!(
            json(&lists.instruction_keys),
            json(&factory.instruction_keys),
            "{platform:?}"
        );
    }
}

mod erased {
    /// A value as JSON, to compare lists of different item types alike.
    pub trait Json {
        fn json(&self) -> serde_json::Value;
    }
    impl<T: serde::Serialize> Json for T {
        fn json(&self) -> serde_json::Value {
            serde_json::to_value(self).unwrap()
        }
    }
}

#[test]
fn one_key_as_spoken_post_processes_only_after_an_instruction() {
    for platform in SYSTEMS {
        let lists = Template::OneKeyAsSpoken.lists(platform);
        let factory = Template::OneKeyTapPostProcesses.lists(platform);
        assert!(lists.end_keys.iter().all(|end| !end.post_processes));
        assert!(lists.hold_keys.iter().all(|hold| !hold.post_processes));
        assert_eq!(lists.start_keys, factory.start_keys);
        assert_eq!(lists.hold_keys, factory.hold_keys);
        assert_eq!(lists.instruction_keys, factory.instruction_keys);
        assert_eq!(
            lists
                .end_keys
                .iter()
                .map(|e| &e.shortcut)
                .collect::<Vec<_>>(),
            factory
                .end_keys
                .iter()
                .map(|e| &e.shortcut)
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn separate_keys_taps_the_first_combination_and_holds_the_second() {
    for platform in SYSTEMS {
        let (first, second) = factory_combinations_on(platform);
        let lists = Template::SeparateKeys.lists(platform);
        assert_eq!(
            lists
                .start_keys
                .iter()
                .map(|s| s.shortcut.as_str())
                .collect::<Vec<_>>(),
            vec![first]
        );
        assert_eq!(
            lists
                .hold_keys
                .iter()
                .map(|h| h.shortcut.as_str())
                .collect::<Vec<_>>(),
            vec![second],
            "{platform:?}"
        );
        assert!(lists.end_keys.iter().all(|end| !end.post_processes));
        assert_eq!(
            lists
                .end_keys
                .iter()
                .map(|e| e.shortcut.as_str())
                .collect::<Vec<_>>(),
            vec![first]
        );
    }
}

#[test]
fn every_template_is_a_workflow_that_runs_on_every_system_and_library() {
    for template in Template::ALL {
        for platform in SYSTEMS {
            for library in LIBRARIES {
                let values = values_of(template, platform);
                let made = from_lists(&values, 300, platform, library);
                assert!(
                    made.left_out.is_empty(),
                    "{template:?} {platform:?} {library:?}: {:?}",
                    made.left_out
                );
                let edit = template.extra(&made).unwrap_or_else(|| {
                    panic!("{template:?} {platform:?} {library:?}: no instruction to send by")
                });
                let context = EditContext {
                    checks: CheckContext::new(platform, library),
                    lists: &made,
                };
                let edited = apply(&made.workflow, &edit, &context).unwrap_or_else(|refused| {
                    panic!("{template:?} {platform:?} {library:?}: {refused}")
                });
                let problems = check(&edited.workflow, &CheckContext::new(platform, library));
                assert_eq!(
                    errors(&problems),
                    Vec::<&Problem>::new(),
                    "{template:?} {platform:?} {library:?}"
                );
                // ⌃⇧I starts the spoken instruction at rest.
                let starts = edited
                    .workflow
                    .exits
                    .iter()
                    .find(|exit| {
                        exit.from == REST
                            && exit.keys.as_deref() == Some(INSTRUCTION_FROM_REST)
                            && exit.on == On::Press
                    })
                    .expect("an exit of ⌃⇧I at rest");
                assert_eq!(
                    starts.steps.first().map(|step| &step.action),
                    Some(&Action::StartInstruction)
                );
            }
        }
    }
}

/// Every end the lists make, in the factory's lists and in every template's,
/// appends what was typed meanwhile, as its last step; its delivery stays the
/// one part it was without it, so an ordinary dictation inserts at once.
#[test]
fn every_end_appends_what_was_typed_last_and_stays_one_part() {
    let last = Some(Action::AppendTyped);
    for template in Template::ALL {
        for platform in SYSTEMS {
            let values = values_of(template, platform);
            let library = KeyboardImplementation::HandyKeys;
            let made = from_lists(&values, 300, platform, library);
            let context = EditContext {
                checks: CheckContext::new(platform, library),
                lists: &made,
            };
            let extra = template.extra(&made).unwrap();
            let whole = apply(&made.workflow, &extra, &context).unwrap().workflow;
            let ends = whole.exits.iter().filter(|exit| ends_a_recording(exit));
            let mut count = 0;
            for exit in ends {
                count += 1;
                let at = format!("{template:?} {platform:?} {}", exit.id);
                let (step, before) = exit.steps.split_last().unwrap();
                assert_eq!(Some(step.action.clone()), last, "{at}");
                assert!(before
                    .iter()
                    .all(|step| Some(&step.action) != last.as_ref()));
                let plan = crate::end_run::plan(&exit.steps).unwrap();
                assert!(plan.one_part().is_some(), "{at}");
                assert_eq!(crate::end_run::plan(before).unwrap(), plan, "{at}");
            }
            assert!(count > 3, "{template:?} {platform:?}: {count} ends");
            let others = whole.exits.iter().filter(|exit| !ends_a_recording(exit));
            let steps = others.flat_map(|exit| &exit.steps);
            assert_eq!(
                steps
                    .filter(|step| Some(&step.action) == last.as_ref())
                    .count(),
                0
            );
        }
    }
}

#[test]
fn an_instruction_from_rest_is_sent_as_the_instruction_shortcut_sends_one() {
    let platform = KeyPlatform::Macos;
    let values = values_of(Template::OneKeyAsSpoken, platform);
    let made = from_lists(&values, 300, platform, KeyboardImplementation::HandyKeys);
    let Some(Edit::Several { edits }) = Template::OneKeyAsSpoken.extra(&made) else {
        panic!("several edits");
    };
    let sends: Vec<&Vec<Step>> = edits
        .iter()
        .filter_map(|edit| match edit {
            Edit::AddExit { to, steps, .. } if *to == Target::Circle(REST) => Some(steps),
            _ => None,
        })
        .collect();
    assert_eq!(sends.len(), 2);
    for steps in sends {
        assert!(steps
            .iter()
            .any(|step| step.action == Action::PostProcessWithInstruction));
    }
}

/// "On Request", which `stored::apply_template` sets with every template,
/// is part of what the template's workflow is made of (`from_lists` makes
/// it from the four lists and the mode) and fits all three: a recording
/// of the text post-processes only where the template's end says so (none
/// in the two "as spoken", the tapped end in the factory's), and the
/// spoken instruction, ⌃⇧I's among it, post-processes. "Never" would make
/// no instruction to send ⌃⇧I's by, "Always" would post-process ends the
/// template inserts as spoken.
#[test]
fn on_request_is_the_mode_each_template_s_workflow_is_made_with() {
    use crate::settings::PostProcessMode;
    let post_processing_text_ends = |values: &crate::profiles::ProfileValues, platform| {
        let made = from_lists(values, 300, platform, KeyboardImplementation::HandyKeys);
        let phases = phases_of(&made.workflow);
        // The ends by a key; the commands from outside, whose
        // `toggle_post_process` post-processes in every template, aside.
        let ends: Vec<bool> = made
            .workflow
            .exits
            .iter()
            .filter(|exit| {
                crate::workflow::complete::testing::rests(&made.workflow.exits, exit.to)
                    && exit.on != On::Command
                    && phases.get(&exit.from) == Some(&Phase::Text)
            })
            .map(|exit| {
                exit.steps.iter().any(|step| {
                    matches!(
                        step.action,
                        Action::PostProcess | Action::PostProcessWithInstruction
                    )
                })
            })
            .collect();
        (made, ends)
    };
    for template in Template::ALL {
        for platform in SYSTEMS {
            let values = values_of(template, platform);
            assert_eq!(
                values.post_process_mode,
                PostProcessMode::WithInstructionKey
            );
            let (made, ends) = post_processing_text_ends(&values, platform);
            assert!(!ends.is_empty(), "{template:?} {platform:?}");
            match template {
                Template::OneKeyTapPostProcesses => assert!(
                    ends.contains(&true) && ends.contains(&false),
                    "{template:?} {platform:?}: {ends:?}"
                ),
                _ => assert!(!ends.contains(&true), "{template:?} {platform:?}: {ends:?}"),
            }
            let instruction = template
                .extra(&made)
                .expect("⌃⇧I sends as the instruction shortcut");
            let Edit::Several { edits } = instruction else {
                panic!("several edits");
            };
            assert!(edits.iter().any(|edit| matches!(
                edit,
                Edit::AddExit { steps, .. }
                    if steps.iter().any(|step| step.action == Action::PostProcessWithInstruction)
            )));

            // The other two modes don't fit.
            let never = crate::profiles::ProfileValues {
                post_process_mode: PostProcessMode::Never,
                ..values.clone()
            };
            let (made, _) = post_processing_text_ends(&never, platform);
            assert!(template.extra(&made).is_none(), "{template:?} {platform:?}");
            let always = crate::profiles::ProfileValues {
                post_process_mode: PostProcessMode::Always,
                ..values.clone()
            };
            let (_, always_ends) = post_processing_text_ends(&always, platform);
            let count = |ends: &[bool]| {
                ends.iter()
                    .filter(|post_processes| **post_processes)
                    .count()
            };
            assert!(
                count(&always_ends) > count(&ends),
                "{template:?} {platform:?}: {always_ends:?} against {ends:?}"
            );
        }
    }
}

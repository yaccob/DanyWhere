//! A dictation's start and end run with the values of their steps: a
//! step's own value wins over the profile's, and without one the profile's
//! runs (`workflow::step_values`), for each of the 43 values and the two
//! that lived at an end key.

use serde_json::Value;

use super::*;
use crate::app_profiles::{DictationProfile, StartChoice};
use crate::dictation_start::ProfileStart;
use crate::end_steps::ExitSteps;
use crate::profiles::ensure_profiles;
use crate::settings::PostProcessMode;
use crate::workflow::tests::step_values::{other_than, value_of};
use crate::workflow::{Action, PiecesOverride, RuleOverride, Step, PARAMETERS};

/// The factory start shortcut as registered (`start_keys`).
const START: &str = "start_key:start";
const PROFILE: &str = "profile_1797000000003";

/// A new installation's settings, post-processing always, with a profile
/// "Mail" whose values are the defaults'.
fn stored() -> AppSettings {
    let mut settings = AppSettings {
        post_process_mode: PostProcessMode::Always,
        ..crate::settings::get_default_settings()
    };
    ensure_profiles(&mut settings);
    let mail = crate::profiles::profile_for_test(&settings, PROFILE, "Mail", |_| {});
    settings.profiles.push(mail);
    settings
}

/// A dictation that ends as the start shortcut's press, in the profile in
/// use, or in "Mail" with `own`, with its end's steps `exit` (`None`:
/// those its end makes).
fn snapshot(
    stored: &AppSettings,
    own: Option<ProfileValues>,
    exit: Option<ExitSteps>,
) -> DictationSnapshot {
    build_with(
        SnapshotInputs {
            stored,
            own_profile: own.map(|values| DictationProfile {
                id: PROFILE.to_string(),
                values,
            }),
            end: &EndChoice::Start(crate::start_keys::FACTORY_START_ID.to_string()),
            binding_id: START,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &crate::context_collection::NoCollection,
            recording_began_ms: 0,
        },
        exit,
    )
}

/// The steps the end of [`snapshot`] makes, with `change` made.
fn end_exit(stored: &AppSettings, change: impl FnOnce(&mut ExitSteps)) -> ExitSteps {
    let values = ProfileValues::from_settings(stored);
    let end = crate::end_keys::resolve(
        &values,
        &EndChoice::Start(crate::start_keys::FACTORY_START_ID.to_string()),
        START,
    );
    let mut exit = ExitSteps::of_end(&end, values.post_process_mode);
    change(&mut exit);
    exit
}

/// The step of `exit` of one of `actions`, the first.
fn step_of<'a>(exit: &'a mut ExitSteps, actions: &[Action]) -> &'a mut Step {
    exit.steps
        .iter_mut()
        .find(|step| actions.contains(&step.action))
        .expect("the end has the step")
}

/// The actions of a start, which run before the recording's end.
const STARTING: &[Action] = &[
    Action::StartRecording,
    Action::StartSecret,
    Action::RevealRecording,
];

/// Whether a value of `actions` is a recording's, which its start runs
/// with.
fn at_start(actions: &[Action]) -> bool {
    actions.contains(&Action::StartRecording)
}

/// The value `name` the settings hold in their profile fields.
fn in_settings(settings: &AppSettings, name: &str) -> Value {
    value_of(&ProfileValues::from_settings(settings), name)
}

#[test]
fn the_end_runs_with_a_steps_own_value_and_else_with_the_profiles() {
    let stored = stored();
    let layer = ProfileValues::from_settings(&stored);
    let mail = crate::profiles::values_of(&stored, PROFILE).unwrap();
    let mut checked = 0;
    for parameter in PARAMETERS {
        // The end's steps that run with it: all but those of a start.
        let actions: Vec<Action> = parameter
            .actions
            .iter()
            .filter(|action| !STARTING.contains(action))
            .cloned()
            .collect();
        if actions.is_empty() {
            continue;
        }
        checked += 1;
        let name = parameter.name;
        for own_profile in [None, Some(mail.clone())] {
            let base = own_profile.clone().unwrap_or_else(|| layer.clone());
            let own = other_than(&base, name);
            let exit = end_exit(&stored, |exit| {
                step_of(exit, &actions)
                    .values
                    .insert(name.to_string(), own.clone());
            });
            let taken = snapshot(&stored, own_profile.clone(), Some(exit));
            assert_eq!(value_of(&taken.values, name), own, "{name}");
            assert_eq!(in_settings(&taken.settings, name), own, "{name}");
            assert_eq!(taken.made_with(1).values, taken.values, "{name}");

            let plain = snapshot(&stored, own_profile.clone(), None);
            assert_eq!(
                value_of(&plain.values, name),
                value_of(&base, name),
                "{name}"
            );
            assert_eq!(
                in_settings(&plain.settings, name),
                value_of(&base, name),
                "{name}"
            );
        }
    }
    // Every value but the 10 only a recording's start runs with.
    assert_eq!(checked, 43 - 10);
}

#[test]
fn the_start_runs_with_a_steps_own_value_and_else_with_the_profiles() {
    let stored = stored();
    let layer = ProfileValues::from_settings(&stored);
    let mail = crate::profiles::values_of(&stored, PROFILE).unwrap();
    let mut checked = 0;
    for parameter in PARAMETERS.iter().filter(|p| at_start(p.actions)) {
        checked += 1;
        let name = parameter.name;
        for own_profile in [None, Some(mail.clone())] {
            let base = own_profile.clone().unwrap_or_else(|| layer.clone());
            let choice = || StartChoice {
                own: own_profile.clone().map(|values| DictationProfile {
                    id: PROFILE.to_string(),
                    values,
                }),
                shown: None,
            };
            let own = other_than(&base, name);
            let mut start = ExitSteps::of_start();
            start.steps[0].values.insert(name.to_string(), own.clone());
            let begun = ProfileStart::with_steps(&stored, choice(), &start);
            assert_eq!(value_of(&begun.values, name), own, "{name}");
            assert_eq!(in_settings(&begun.settings, name), own, "{name}");
            // The recording takes its microphone and its switches from
            // the values of its own.
            assert_eq!(
                begun
                    .own_values
                    .as_ref()
                    .map(|values| value_of(values, name)),
                Some(own),
                "{name}"
            );

            let plain = ProfileStart::new(&stored, choice());
            assert_eq!(
                value_of(&plain.values, name),
                value_of(&base, name),
                "{name}"
            );
            assert_eq!(
                in_settings(&plain.settings, name),
                value_of(&base, name),
                "{name}"
            );
            assert_eq!(plain.own_values, own_profile, "{name}");
        }
    }
    assert_eq!(checked, 14);
}

#[test]
fn earlier_dictations_go_along_as_the_post_processing_step_says() {
    let stored = stored();
    // The factory's end, which sends them on some systems and not on
    // others: its step says the other.
    let plain = snapshot(&stored, None, None);
    assert!(plain.post_process);
    let differs = !plain.with_context;
    let own = end_exit(&stored, |exit| {
        step_of(
            exit,
            &[Action::PostProcess, Action::PostProcessWithInstruction],
        )
        .earlier_dictations = Some(differs);
    });
    let taken = snapshot(&stored, None, Some(own.clone()));
    assert_eq!(taken.with_context, differs);
    assert_eq!(taken.taken.earlier_dictations, differs);
    // And after a spoken instruction too.
    assert_eq!(taken.with_spoken_instruction(false).with_context, differs);

    // Without post-processing nothing goes along, whatever the step says.
    let mut never = stored.clone();
    never.post_process_mode = PostProcessMode::Never;
    let sending = end_exit(&stored, |exit| {
        step_of(
            exit,
            &[Action::PostProcess, Action::PostProcessWithInstruction],
        )
        .earlier_dictations = Some(true);
    });
    assert!(!snapshot(&never, None, Some(sending)).with_context);
}

#[test]
fn the_collected_context_goes_along_as_the_end_exit_says() {
    let stored = stored();
    let plain = snapshot(&stored, None, None);
    assert!(plain.post_process);
    let differs = !plain.pieces_go();
    let own = end_exit(&stored, |exit| {
        exit.pieces = Some(PiecesOverride {
            context: Some(RuleOverride {
                along: Some(differs),
                ..RuleOverride::default()
            }),
            ..PiecesOverride::default()
        });
    });
    let taken = snapshot(&stored, None, Some(own));
    assert!(taken.post_process);
    assert_eq!(taken.pieces_go(), differs);
}

#[test]
fn the_prompt_is_the_post_processing_steps_and_history_keeps_it() {
    let stored = stored();
    assert_eq!(snapshot(&stored, None, None).recorded_end().prompt_id, "");
    let with_prompt = end_exit(&stored, |exit| {
        step_of(
            exit,
            &[Action::PostProcess, Action::PostProcessWithInstruction],
        )
        .prompt_id = Some("prompt_1797000000001".to_string());
    });
    let taken = snapshot(&stored, None, Some(with_prompt));
    assert_eq!(
        taken.taken.prompt_id.as_deref(),
        Some("prompt_1797000000001")
    );
    assert_eq!(taken.recorded_end().prompt_id, "prompt_1797000000001");
    assert_eq!(taken.recorded_end().id, taken.end.id);
}

#[test]
fn the_end_reads_as_before_where_no_step_has_a_value_of_its_own() {
    // Every end of a profile, each way of its box and its two switches:
    // the steps its end makes give what the end's fields gave.
    let stored = stored();
    let values = ProfileValues::from_settings(&stored);
    for mode in [
        PostProcessMode::Never,
        PostProcessMode::WithInstructionKey,
        PostProcessMode::Always,
    ] {
        for post_processes in [false, true] {
            for send_context in [false, true] {
                for send_collected_context in [false, true] {
                    let end = EndKey {
                        id: "end_1797000000002".to_string(),
                        name: String::new(),
                        shortcut: "ctrl+option+e".to_string(),
                        append_text: String::new(),
                        send_context,
                        post_processes,
                        prompt_id: " prompt_1797000000001 ".to_string(),
                        send_collected_context,
                    };
                    let taken = ExitSteps::of_end(&end, mode)
                        .values_in(&values, &crate::workflow::Defaults::factory());
                    let case = format!(
                        "{mode:?} {post_processes} {send_context} {send_collected_context}"
                    );
                    assert!(!taken.own, "{case}");
                    assert_eq!(taken.values, values, "{case}");
                    assert_eq!(taken.earlier_dictations, send_context, "{case}");
                    assert_eq!(taken.collected_context, send_collected_context, "{case}");
                    assert_eq!(
                        taken.prompt_id.unwrap_or_default(),
                        crate::end_steps::recorded_prompt_id(&end),
                        "{case}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_recognizing_step_with_its_own_model_transcribes_the_recording_again() {
    let stored = stored();
    assert!(!snapshot(&stored, None, None).transcribed_with_end_values);
    let layer = ProfileValues::from_settings(&stored);
    for (action, name, again) in [
        (Action::Recognize, "selected_model", true),
        (Action::Recognize, "selected_language", true),
        (
            Action::PostProcessWithInstruction,
            "post_process_timeout_secs",
            false,
        ),
        (Action::Insert, "paste_method", false),
    ] {
        let own = other_than(&layer, name);
        let exit = end_exit(&stored, |exit| {
            step_of(exit, std::slice::from_ref(&action))
                .values
                .insert(name.to_string(), own);
        });
        let taken = snapshot(&stored, None, Some(exit));
        assert_eq!(taken.transcribed_with_end_values, again, "{name}");
    }
}

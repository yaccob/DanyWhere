//! The values a step runs with (`step_values`): the layer's, a step's own
//! over them, for each of the 44 and the two that lived at an end key.

use serde_json::{json, Value};

use super::super::step_values::{parameter, wrong, Wrong};
use super::*;
use crate::profiles::ProfileValues;

/// For each of the 44, two values of its kind, so that one of them differs
/// from any layer's value.
pub(crate) fn two_values(name: &str) -> [Value; 2] {
    let pair = match name {
        "selected_microphone" => json!(["Desk Mic", "Other Mic"]),
        "selected_channel" => json!([1, 2]),
        "clamshell_microphone" => json!(["Lid Mic", "Other Mic"]),
        "audio_feedback_volume" => json!([0.25, 0.75]),
        "sound_theme" => json!(["pop", "marimba"]),
        "selected_output_device" => json!(["Speakers", "Phones"]),
        "overlay_style" => json!(["minimal", "none"]),
        "overlay_position" => json!(["top", "bottom"]),
        "selected_model" => json!(["parakeet-ultra", "whisper-large-v3-turbo"]),
        "selected_language" => json!(["de", "fr"]),
        "spoken_languages" => json!([["de", "en"], ["fr"]]),
        "language_detection" => json!(["always", "when_needed"]),
        "language_detection_window_secs" => json!([7, 9]),
        "chinese_script" => json!(["simplified", "traditional_hk"]),
        "profile_words" => json!([["Stemberger"], ["Klagenfurt"]]),
        "word_lists" => json!([
            [{ "id": "list_1797000000001", "name": "Namen", "words": ["Stemberger"] }],
            []
        ]),
        "active_word_list_id" => json!(["list_1797000000001", null]),
        "custom_words" => json!([["DanyWhere"], ["Sharplight"]]),
        "custom_filler_words" => json!([["äh"], null]),
        "post_process_provider_id" => json!(["anthropic", "openai"]),
        "post_process_models" => json!([{ "anthropic": "claude-sonnet-5-5" }, {}]),
        "post_process_efforts" => json!([{ "openai": "low" }, {}]),
        "post_process_prompt_order" => json!([[{ "id": "diktat_de", "active": true }], []]),
        "post_process_timeout_secs" => json!([17, 19]),
        "context_age_limit_minutes" => json!([7, 9]),
        "context_max_entries" => json!([2, 3]),
        "context_char_budget" => json!([1234, 999]),
        "context_scope" => json!(["app", "window"]),
        "paste_method" => json!(["direct", "ctrl_v"]),
        "typing_tool" => json!(["wtype", "auto"]),
        "external_script_path" => json!(["/usr/local/bin/insert-text", null]),
        "clipboard_handling" => json!(["copy_to_clipboard", "dont_modify"]),
        "clipboard_notice_ms" => json!([1234, 999]),
        // The switches.
        _ => json!([true, false]),
    };
    [pair[0].clone(), pair[1].clone()]
}

/// The value named `name` of `values`, as the file writes it.
pub(crate) fn value_of(values: &ProfileValues, name: &str) -> Value {
    crate::profiles::testing::value_of(values, name)
}

/// A value of `name` that differs from `layer`'s.
pub(crate) fn other_than(layer: &ProfileValues, name: &str) -> Value {
    let now = value_of(layer, name);
    two_values(name)
        .into_iter()
        .find(|value| *value != now)
        .expect("one of two differs")
}

/// A step of `action` with `name` of its own.
pub(crate) fn step_with(action: Action, name: &str, value: Value) -> Step {
    let mut step = Step::of(action);
    step.values.insert(name.to_string(), value);
    step
}

/// The values of the layers of a new installation's settings.
fn layer() -> ProfileValues {
    ProfileValues::from_settings(&crate::settings::get_default_settings())
}

fn of(steps: &[Step], layer: &ProfileValues) -> ExitValues {
    ExitValues::of(steps, None, &Defaults::factory(), layer)
}

/// Each layer value that isn't one of the 43, with why (plan of the
/// workflows, 1d): the workflow itself, or a value outside it.
const NOT_A_PARAMETER: &[&str] = &[
    "start_keys",
    "hold_keys",
    "end_keys",
    "instruction_keys",
    "post_process_mode",
    "bindings",
    "post_process_providers",
    "post_process_api_keys",
    "context_excluded_apps",
    "always_on_microphone",
    "workflow",
    // The check of the word lists' names is a step of its own
    // (`Action::CheckNames`), which the lists show by this switch.
    "word_list_llm_check",
];

#[test]
fn the_parameters_are_the_layers_values_but_the_workflow_and_those_outside_it() {
    let mut expected: Vec<String> = crate::profile_layers::field_names()
        .into_iter()
        .filter(|name| !NOT_A_PARAMETER.contains(&name.as_str()))
        .collect();
    expected.sort();
    let mut names: Vec<String> = PARAMETERS.iter().map(|p| p.name.to_string()).collect();
    names.sort();
    assert_eq!(names, expected);
    assert_eq!(PARAMETERS.len(), 43);
}

#[test]
fn a_steps_own_value_wins_over_the_layers_and_without_it_the_layers_runs() {
    let layer = layer();
    for parameter in PARAMETERS {
        for action in parameter.actions {
            let own = other_than(&layer, parameter.name);
            let taken = of(
                &[step_with(action.clone(), parameter.name, own.clone())],
                &layer,
            );
            assert_eq!(
                value_of(&taken.values, parameter.name),
                own,
                "{} on {}",
                parameter.name,
                action.name()
            );
            assert!(taken.own, "{}", parameter.name);
            // Every other value stays the layer's.
            for other in PARAMETERS.iter().filter(|p| p.name != parameter.name) {
                assert_eq!(
                    value_of(&taken.values, other.name),
                    value_of(&layer, other.name),
                    "{} beside {}",
                    other.name,
                    parameter.name
                );
            }

            let without = of(&[Step::of(action.clone())], &layer);
            assert_eq!(without.values, layer, "{}", parameter.name);
            assert!(!without.own, "{}", parameter.name);
        }
    }
}

#[test]
fn a_profiles_value_runs_where_the_step_has_none() {
    // The layer of a profile that differs from the factory in every value.
    let mut fields = serde_json::to_value(layer()).unwrap();
    for parameter in PARAMETERS {
        fields[parameter.name] = other_than(&layer(), parameter.name);
    }
    let profile: ProfileValues = serde_json::from_value(fields).unwrap();
    let steps: Vec<Step> = [
        Action::StopRecording,
        Action::Recognize,
        Action::PostProcess,
        Action::History,
        Action::Insert,
    ]
    .into_iter()
    .map(Step::of)
    .collect();
    let taken = of(&steps, &profile);
    for parameter in PARAMETERS {
        assert_eq!(
            value_of(&taken.values, parameter.name),
            value_of(&profile, parameter.name),
            "{}",
            parameter.name
        );
    }
}

#[test]
fn a_value_of_another_action_unknown_or_of_the_wrong_kind_doesnt_run() {
    let layer = layer();
    let actions = [
        Action::StartRecording,
        Action::StopRecording,
        Action::Recognize,
        Action::PostProcess,
        Action::Insert,
        Action::Clipboard,
        Action::History,
        Action::SendKey,
    ];
    for parameter in PARAMETERS {
        for action in &actions {
            let own = other_than(&layer, parameter.name);
            let expected = (!parameter.actions.contains(action)).then_some(Wrong::NotOfAction);
            assert_eq!(
                wrong(action, parameter.name, &own),
                expected,
                "{} on {}",
                parameter.name,
                action.name()
            );
            if expected.is_some() {
                let taken = of(&[step_with(action.clone(), parameter.name, own)], &layer);
                assert_eq!(taken.values, layer, "{}", parameter.name);
            }
        }
        let action = parameter.actions[0].clone();
        let odd = json!([true]);
        assert_eq!(
            wrong(&action, parameter.name, &odd),
            Some(Wrong::Kind),
            "{}",
            parameter.name
        );
        let taken = of(&[step_with(action, parameter.name, odd)], &layer);
        assert_eq!(taken.values, layer, "{}", parameter.name);
    }
    for name in NOT_A_PARAMETER
        .iter()
        .chain(&["selected_modell", "hold_ms"])
    {
        assert!(parameter(name).is_none(), "{name}");
        assert_eq!(
            wrong(&Action::Recognize, name, &json!(true)),
            Some(Wrong::Unknown),
            "{name}"
        );
    }
}

#[test]
fn of_two_steps_with_the_same_value_the_later_ones_counts() {
    let layer = layer();
    let taken = of(
        &[
            step_with(Action::StopRecording, "audio_feedback", json!(true)),
            step_with(Action::StartRecording, "audio_feedback", json!(false)),
        ],
        &layer,
    );
    assert!(!taken.values.audio_feedback);
}

#[test]
fn earlier_dictations_go_along_as_the_step_says_else_as_the_defaults_say() {
    let layer = layer();
    let mut defaults = Defaults::factory();
    for (default, own, expected) in [
        (false, None, false),
        (true, None, true),
        (false, Some(true), true),
        (true, Some(false), false),
    ] {
        defaults.earlier_dictations = default;
        let step = Step {
            earlier_dictations: own,
            ..Step::of(Action::PostProcess)
        };
        let taken = ExitValues::of(&[step], None, &defaults, &layer);
        assert_eq!(taken.earlier_dictations, expected, "{default} {own:?}");
    }
    // Out of the box no.
    assert!(!of(&[Step::of(Action::PostProcess)], &layer).earlier_dictations);
    // Only a step that post-processes says it.
    let elsewhere = Step {
        earlier_dictations: Some(true),
        ..Step::of(Action::Insert)
    };
    assert!(!of(&[elsewhere], &layer).earlier_dictations);
}

#[test]
fn the_collected_context_goes_along_as_the_exit_says_else_as_the_defaults_say() {
    let layer = layer();
    let rule = |along: bool| PiecesOverride {
        context: Some(RuleOverride {
            along: Some(along),
            ..RuleOverride::default()
        }),
        ..PiecesOverride::default()
    };
    let steps = [Step::of(Action::PostProcess)];
    for (default, own, expected) in [
        (None, None, true),
        (Some(false), None, false),
        (None, Some(false), false),
        (Some(false), Some(true), true),
    ] {
        let mut defaults = Defaults::factory();
        if let Some(along) = default {
            defaults.pieces = rule(along);
        }
        let exit = own.map(rule);
        let taken = ExitValues::of(&steps, exit.as_ref(), &defaults, &layer);
        assert_eq!(taken.collected_context, expected, "{default:?} {own:?}");
    }
}

#[test]
fn the_prompt_is_the_post_processing_steps() {
    let layer = layer();
    let with = |prompt: Option<&str>| Step {
        prompt_id: prompt.map(str::to_string),
        ..Step::of(Action::PostProcessWithInstruction)
    };
    assert_eq!(
        of(&[with(Some(" prompt_1797000000001 "))], &layer)
            .prompt_id
            .as_deref(),
        Some("prompt_1797000000001")
    );
    assert_eq!(of(&[with(Some("  "))], &layer).prompt_id, None);
    assert_eq!(of(&[with(None)], &layer).prompt_id, None);
}

#[test]
fn a_steps_own_values_survive_the_file_form() {
    let mut workflow = Workflow::new(300);
    workflow.exits.push(exit(
        "e",
        1,
        On::Press,
        Some("Space"),
        0,
        vec![
            Step::of(Action::StopRecording),
            step_with(Action::Recognize, "selected_model", json!("parakeet-ultra")),
            step_with(Action::Insert, "paste_method", json!("direct")),
        ],
    ));
    let read = Workflow::from_json(&workflow.to_json()).unwrap();
    assert_eq!(read, workflow);
    assert_eq!(
        workflow.to_json()["exits"][0]["steps"][1]["values"],
        json!({ "selected_model": "parakeet-ultra" })
    );
    // A step without values of its own writes none.
    assert!(workflow.to_json()["exits"][0]["steps"][0]
        .get("values")
        .is_none());
}

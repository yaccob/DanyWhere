//! What a box can do where, as the page offers it and as the checks take it:
//! one table of cases (`box_actions_cases.json`), which the window's test
//! (`src/components/settings/workflow/boxActions.test.ts`) reads too, so that
//! neither side has a rule of its own.

use serde::Deserialize;

use super::*;
use crate::workflow::model::Step;

#[derive(Deserialize)]
struct Case {
    phase: String,
    steps: String,
    stands: bool,
}

/// The step named `name`, with what it can't be without.
fn step(name: &str) -> Step {
    let value = match name {
        "type_text" => serde_json::json!({ "do": name, "text": " " }),
        "send_key" => serde_json::json!({ "do": name, "key": "Enter" }),
        "pass_key" => serde_json::json!({ "do": name, "key": "f8" }),
        _ => serde_json::json!({ "do": name }),
    };
    serde_json::from_value(value).expect("a step")
}

#[test]
fn the_checks_take_what_the_page_offers_and_nothing_else_of_the_table() {
    let cases: Vec<Case> =
        serde_json::from_str(include_str!("../box_actions_cases.json")).expect("the cases");
    let context = CheckContext::new(KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let phase = match case.phase.as_str() {
                "idle" => Phase::Idle,
                "secret" => Phase::Secret,
                "text" => Phase::Text,
                _ => Phase::Instruction,
            };
            let exit = Exit {
                id: "x".to_string(),
                from: 1,
                on: On::Press,
                keys: Some("f8".to_string()),
                ms: None,
                to: 2,
                steps: case.steps.split(' ').map(step).collect(),
                pieces: None,
                extra: Default::default(),
            };
            let (_, lacks) = simulate(&exit, phase, &context);
            (lacks.is_empty() != case.stands).then(|| {
                format!(
                    "{}: {} is {} on the page: {lacks:?}",
                    case.phase, case.steps, case.stands
                )
            })
        })
        .collect();
    assert!(cases.len() > 500);
    assert!(
        wrong.is_empty(),
        "{} of {}:\n{}",
        wrong.len(),
        cases.len(),
        wrong.join("\n")
    );
}

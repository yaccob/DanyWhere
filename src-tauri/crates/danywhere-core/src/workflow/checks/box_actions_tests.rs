//! What a box can do where, as the page offers it and as the checks take it:
//! one table of cases (`box_actions_cases.json`), which the window's test
//! (`src/components/settings/workflow/boxActions.test.ts`) reads too, so that
//! neither side has a rule of its own. The second half of the table is of an
//! action a box has: the workflow once it is gone, or applies at another moment
//! of its key, as the page makes it, and what it would be where the page says
//! that something in between doesn't fit it. The last rows say which steps end
//! a recording.

use serde::Deserialize;
use serde_json::Value;

use super::*;
use crate::workflow::ends::ends_a_recording;
use crate::workflow::model::Step;

#[derive(Deserialize)]
struct Case {
    phase: String,
    steps: String,
    stands: bool,
    /// What runs once the steps did, where they can.
    runs: Option<String>,
}

/// An action of the box `of` that goes or applies at another moment (`to`).
#[derive(Deserialize)]
struct Moved {
    ways: Vec<String>,
    of: String,
    to: String,
    stands: bool,
    /// Left out where the page has a reason of its own, such as a box that
    /// does something already.
    then: Option<Vec<String>>,
}

/// Whether a transition that does `steps` ends a recording.
#[derive(Deserialize)]
struct Ends {
    steps: String,
    ends: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Row {
    Has(Case),
    Moved(Moved),
    Ends(Ends),
}

fn rows() -> Vec<Row> {
    serde_json::from_str(include_str!("../box_actions_cases.json")).expect("the cases")
}

fn context() -> CheckContext {
    CheckContext::new(KeyPlatform::Macos, KeyboardImplementation::HandyKeys)
}

/// The workflow of `ways`, each a box as `0 press f9 1: start_recording`.
fn workflow(ways: &[String]) -> Workflow {
    let exits: Vec<Value> = ways
        .iter()
        .enumerate()
        .map(|(at, way)| {
            let (exit, does) = way.split_once(':').expect("a box");
            let parts: Vec<&str> = exit.split(' ').collect();
            let steps: Vec<Step> = does.split_whitespace().map(step).collect();
            serde_json::json!({
                "id": format!("w{at}"),
                "from": parts[0].parse::<u32>().expect("a state"),
                "on": parts[1],
                "keys": parts[2],
                "to": parts[3].parse::<u32>().expect("a state"),
                "steps": steps,
            })
        })
        .collect();
    serde_json::from_value(serde_json::json!({ "format": 1, "hold_ms": 300, "exits": exits }))
        .expect("a workflow")
}

#[test]
fn an_action_goes_or_moves_where_the_page_says_so_and_nowhere_else() {
    let rows = rows();
    let moved: Vec<&Moved> = rows
        .iter()
        .filter_map(|row| match row {
            Row::Moved(moved) => Some(moved),
            Row::Has(_) | Row::Ends(_) => None,
        })
        .collect();
    let wrong = |ways: &[String]| -> Vec<Problem> {
        check(&workflow(ways), &context())
            .into_iter()
            // The table says nothing of the pieces.
            .filter(|problem| !matches!(problem, Problem::PiecesInPart))
            .collect()
    };
    // A state two ways lead into with different recordings: the page moves no
    // action that makes one.
    let parts = |ways: &[String]| {
        let workflow = workflow(ways);
        let phases = phases_of(&workflow);
        let mut states = workflow.circle_numbers().into_iter();
        states.any(|state| phases.of(state).len() > 1)
    };
    for case in &moved {
        let name = format!("{:?}: {} {}", case.ways, case.of, case.to);
        assert_eq!(wrong(&case.ways), [], "{name}: before");
        let Some(then) = &case.then else {
            assert!(!case.stands, "{name}: without what it is then");
            continue;
        };
        let after = wrong(then);
        let stands = after.is_empty() && !parts(then);
        assert_eq!(stands, case.stands, "{name}: {after:?}");
    }
    assert!(moved.len() > 20);
}

/// What is recorded, as the table names it.
fn phase(name: &str) -> Phase {
    match name {
        "idle" => Phase::Idle,
        "secret" => Phase::Secret,
        "text" => Phase::Text,
        "instruction" => Phase::Instruction,
        _ => panic!("{name}"),
    }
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

/// A transition that does `steps`.
fn exit(steps: &str) -> Exit {
    Exit {
        id: "x".to_string(),
        from: 1,
        on: On::Press,
        keys: Some("f8".to_string()),
        ms: None,
        to: 2,
        steps: steps.split(' ').map(step).collect(),
        pieces: None,
        extra: Default::default(),
    }
}

#[test]
fn what_ends_a_recording_is_the_same_on_the_page() {
    let mut read = 0;
    for row in rows() {
        let Row::Ends(Ends { steps, ends }) = row else {
            continue;
        };
        read += 1;
        assert_eq!(ends_a_recording(&exit(&steps)), ends, "{steps}");
    }
    assert!(read > 10);
}

#[test]
fn the_checks_take_what_the_page_offers_and_nothing_else_of_the_table() {
    let cases: Vec<Case> = rows()
        .into_iter()
        .filter_map(|row| match row {
            Row::Has(case) => Some(case),
            Row::Moved(_) | Row::Ends(_) => None,
        })
        .collect();
    let context = context();
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let phase = phase(&case.phase);
            let exit = exit(&case.steps);
            let (runs, lacks) = simulate(&exit, phase, &context);
            let there = case
                .stands
                .then(|| self::phase(case.runs.as_deref().expect("what runs then")));
            (lacks.is_empty().then_some(runs) != there).then(|| {
                format!(
                    "{}: {} is {}, then {:?} on the page: {lacks:?}, {runs:?}",
                    case.phase, case.steps, case.stands, case.runs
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

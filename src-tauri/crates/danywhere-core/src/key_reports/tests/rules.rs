//! The rules' own cases (`workflow/tests/rules_cases.json`, `reports`): what
//! is reported of the keys, and what the workflow hears of it, in the state
//! each case names. The workflow itself doesn't run here: its states come
//! from the case.

use serde_json::Value;

use super::*;

fn rules() -> Value {
    serde_json::from_str(include_str!("../../workflow/workflow-rules.json")).unwrap()
}

fn rule(rules: &Value, id: &str) -> Value {
    let keys = rules["keys"].as_array().unwrap();
    keys.iter().find(|rule| rule["id"] == id).unwrap().clone()
}

/// What a lost release means while `recording` is recorded, by the rules.
fn lost_release(rules: &Value, recording: &str) -> LostRelease {
    let lost = &rule(rules, "repeat")["lost_release"];
    let recorded = lost["where"]["recording"].as_array().unwrap();
    let then = if recorded.iter().any(|one| one == recording) {
        &lost["then"]
    } else {
        &lost["otherwise"]
    };
    match then.as_str().unwrap() {
        "still_held" => LostRelease::StillHeld,
        "release_first" => LostRelease::ReleaseFirst,
        other => panic!("{other}"),
    }
}

/// The exits of the workflow `name`: the factory's, or those of the case of
/// that name.
fn exits_of(cases: &Value, name: &str) -> Vec<Value> {
    if name == "factory-macos" {
        let factory: Value =
            serde_json::from_str(include_str!("../../workflow/factory-macos.json")).unwrap();
        return factory["exits"].as_array().unwrap().clone();
    }
    let with_exits = cases["cases"].as_array().unwrap().iter();
    with_exits
        .filter(|case| case["workflow"] == name)
        .find_map(|case| case["exits"].as_array().cloned())
        .unwrap_or_else(|| panic!("no exits of {name}"))
}

#[test]
fn the_times_are_those_of_the_rules() {
    let bounce = rule(&rules(), "bounce");
    assert_eq!(bounce["press_quiet_ms"], BOUNCE_MS);
    assert_eq!(bounce["release_waits_ms"], SHORT_GRACE_MS);
    assert_eq!(bounce["another_combination_after_ms"], AT_ONCE_MS);
    assert_eq!(bounce["release_that_ends_or_cuts_waits_ms"], GRACE_MS);
    assert_eq!(bounce["release_of_the_instruction_key_waits_ms"], 0);
    assert_eq!(
        bounce["release_at_once_on"],
        serde_json::json!(["press_of_another_key"])
    );
}

#[test]
fn the_workflow_hears_what_the_cases_of_the_rules_say() {
    let rules = rules();
    let cases: Value =
        serde_json::from_str(include_str!("../../workflow/tests/rules_cases.json")).unwrap();
    let mut heard = 0;
    for case in cases["reports"].as_array().unwrap() {
        let exits = exits_of(&cases, case["workflow"].as_str().unwrap());
        let mut state = Value::from(0);
        let mut reports = KeyReports::new(lost_release(&rules, "none"));
        for step in case["way"].as_array().unwrap() {
            let now = step["at_ms"].as_u64().unwrap();
            let waits = |keys: &str| {
                let waits = exits.iter().any(|exit| {
                    exit["from"] == state && exit["on"] == "time" && exit["keys"] == keys
                });
                waits.then_some(HOLD)
            };
            // Nothing happens before the moment the case names.
            assert_eq!(reports.next(now.saturating_sub(1), waits), None, "{step}");
            let keys = step["keys"].as_str().unwrap_or_default();
            match step["report"].as_str() {
                Some("down") if step["repeat"] == "no" => reports.report(fresh(now, keys)),
                Some("down") => reports.report(down(now, keys)),
                Some("up") => reports.report(up(now, keys)),
                Some("cancel") => {}
                Some(other) => panic!("{other}"),
                None => assert_eq!(reports.next_due(waits), Some(now), "{step}"),
            }
            let events: Vec<&str> = std::iter::from_fn(|| reports.next(now, waits))
                .map(|event| match event.on {
                    KeyOn::Press => "press",
                    KeyOn::Hold => "time",
                    KeyOn::Release => "release",
                    KeyOn::Gone | KeyOn::Again => unreachable!("said by nobody here"),
                })
                .collect();
            let hears: Vec<&str> = step["hears"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_str)
                .filter(|event| *event != "cancel")
                .collect();
            assert_eq!(events, hears, "{} at {now}", case["why"]);
            heard += hears.len();
            for keys in step["lets_go"].as_array().into_iter().flatten() {
                reports.let_go(keys.as_str().unwrap());
            }
            state = step["state"].clone();
            let recording = step["recording"].as_str().unwrap();
            reports.set_lost_release(lost_release(&rules, recording));
        }
    }
    assert!(heard >= 25, "the cases say something: {heard}");
}

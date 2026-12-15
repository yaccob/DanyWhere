//! The cases the window's copy of what History offers is checked against
//! too (`src/components/settings/history/versions.test.ts`): `backend` is
//! what [`save_version`], [`move_version`] and [`delete_version`] accept.

use super::*;

/// A stack of `count` versions, the transcription at the bottom.
fn stack(count: usize) -> Vec<HistoryVersion> {
    (0..count)
        .map(|n| {
            let by = if n == 0 {
                VersionAuthor::Transcription
            } else {
                VersionAuthor::Ai
            };
            test_version(&format!("version {n}"), by)
        })
        .collect()
}

/// The ways an edit of version `at` can be saved.
fn save_modes(versions: &[HistoryVersion], at: u32) -> Vec<&'static str> {
    [
        (SaveVersionMode::Replace, "replace"),
        (SaveVersionMode::New, "new"),
    ]
    .into_iter()
    .filter(|&(mode, _)| matches!(save_version(versions, at, "an edit", mode, 0), Ok(Some(_))))
    .map(|(_, name)| name)
    .collect()
}

/// What version `at`'s menu can do, in the menu's order.
fn actions(versions: &[HistoryVersion], at: u32) -> Vec<&'static str> {
    let moves = |to: Option<u32>| {
        to.is_some_and(|to| matches!(move_version(versions, at, to), Ok(Some(_))))
    };
    let top = (versions.len() as u32).checked_sub(1);
    let mut offered = Vec::new();
    if moves(top) {
        offered.push("to_top");
    }
    if moves(at.checked_add(1)) {
        offered.push("up");
    }
    if moves(at.checked_sub(1)) {
        offered.push("down");
    }
    if delete_version(versions, at).is_ok() {
        offered.push("delete");
    }
    offered
}

#[test]
fn every_shared_case_offers_what_the_table_says() {
    let table: serde_json::Value =
        serde_json::from_str(include_str!("offer_cases.json")).expect("the table");
    let cases = table["cases"].as_array().expect("its cases");
    assert!(cases.len() >= 10, "too few cases: {}", cases.len());
    let names = |value: &serde_json::Value| -> Vec<String> {
        value
            .as_array()
            .expect("a list")
            .iter()
            .map(|name| name.as_str().expect("a name").to_string())
            .collect()
    };
    for case in cases {
        let versions = stack(case["versions"].as_u64().expect("versions") as usize);
        let at = case["at"].as_u64().expect("at") as u32;
        assert_eq!(
            save_modes(&versions, at),
            names(&case["backend"]["save"]),
            "{case}"
        );
        assert_eq!(
            actions(&versions, at),
            names(&case["backend"]["actions"]),
            "{case}"
        );
    }
}

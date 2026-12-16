//! DanyWhere: the cases for the rule of the section `known_terms`
//! (`llm_request/known_terms_cases.json`), which the measurement
//! (`danywhere-llm`'s example `known_terms_rule`) asks a model with: each
//! readable without the code, and each about what it says it is about.

use serde::Deserialize;

#[derive(Deserialize)]
struct File {
    about: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Watch {
    heard: String,
    term: String,
}

#[derive(Deserialize)]
struct Case {
    id: String,
    kind: String,
    language: String,
    text: String,
    terms: Vec<String>,
    expect: String,
    watch: Option<Watch>,
    why: String,
}

fn file() -> File {
    serde_json::from_str(include_str!("../known_terms_cases.json")).expect("the cases read")
}

fn count(cases: &[Case], kind: &str) -> usize {
    cases.iter().filter(|case| case.kind == kind).count()
}

#[test]
fn there_are_enough_cases_of_each_kind_in_both_languages() {
    let file = file();
    assert!(!file.about.trim().is_empty());
    let cases = &file.cases;
    assert!(count(cases, "keep") >= 16, "keep: {}", count(cases, "keep"));
    assert!(count(cases, "mend") >= 15, "mend: {}", count(cases, "mend"));
    assert!(count(cases, "neither") >= 2);
    assert_eq!(
        count(cases, "keep") + count(cases, "mend") + count(cases, "neither"),
        cases.len(),
        "every case is of one of the three kinds"
    );
    for kind in ["keep", "mend"] {
        for language in ["de", "en"] {
            assert!(
                cases
                    .iter()
                    .any(|case| case.kind == kind && case.language == language),
                "{kind} in {language}"
            );
        }
        assert!(
            cases
                .iter()
                .any(|case| case.kind == kind && case.terms.len() > 1),
            "{kind} with several entries"
        );
    }
    // The case the report was about.
    assert!(cases.iter().any(|case| case.kind == "keep"
        && case.text.contains("Best Sign")
        && case.terms.iter().any(|term| term == "BeThLi")));
}

#[test]
fn each_case_says_why_and_is_about_what_its_kind_says() {
    let file = file();
    let mut ids = std::collections::HashSet::new();
    for case in &file.cases {
        let id = &case.id;
        assert!(ids.insert(id.clone()), "{id} twice");
        assert!(id.starts_with(&format!("{}-", case.kind)), "{id}");
        assert!(case.why.split_whitespace().count() >= 5, "{id}: why");
        assert!(!case.terms.is_empty(), "{id}: a list");
        assert!(!case.text.contains('<'), "{id}: no markup");
        match (case.kind.as_str(), &case.watch) {
            ("keep", Some(watch)) => {
                assert!(case.terms.contains(&watch.term), "{id}");
                assert!(case.text.contains(&watch.heard), "{id}");
                assert_eq!(case.text, case.expect, "{id}: stays as dictated");
            }
            ("mend", Some(watch)) => {
                assert!(case.terms.contains(&watch.term), "{id}");
                assert!(case.text.contains(&watch.heard), "{id}");
                assert!(!case.text.contains(&watch.term), "{id}");
                assert_eq!(
                    case.text.replacen(&watch.heard, &watch.term, 1),
                    case.expect,
                    "{id}: only the misheard words change"
                );
            }
            ("neither", None) => assert_eq!(case.text, case.expect, "{id}"),
            _ => panic!("{id}: watch doesn't fit the kind"),
        }
    }
}

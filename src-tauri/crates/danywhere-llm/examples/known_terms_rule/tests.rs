//! The measurement's dry run, against the fake provider on 127.0.0.1, and
//! how it judges an answer.

use super::*;
use cases::Kind;

/// A key that must reach the provider and nothing else.
const KEY: &str = "sk-measure-test-7f3a9c";

fn config(provider: &str, structured: &str) -> Config {
    let args: Vec<String> = [
        "--dry-run",
        "--provider",
        provider,
        "--structured",
        structured,
        "--repeat",
        "1",
        "--parallel",
        "8",
        "--price-in",
        "1",
        "--price-out",
        "2",
        "--details",
    ]
    .iter()
    .map(|arg| arg.to_string())
    .collect();
    Config::from_args(&args).expect("the options read")
}

fn of(rows: &[Row], kind: Kind) -> Vec<&Row> {
    rows.iter().filter(|row| row.case.kind == kind).collect()
}

#[tokio::test]
async fn a_dry_run_asks_every_case_for_every_wording_and_counts_what_came_back() {
    let config = config("custom", "yes");
    let seen = Arc::new(http::Seen::default());
    let results = dry_run(&config, KEY, http::Fake::Echo, seen.clone())
        .await
        .expect("the dry run");
    let cases = cases::read_cases(&config.cases).unwrap();
    let wordings = cases::read_wordings(&config.wordings).unwrap();
    assert_eq!(results.len(), wordings.len());
    assert_eq!(results[0].wording.id, "today");
    for result in &results {
        assert_eq!(result.rows.len(), cases.len(), "{}", result.wording.id);
        assert_eq!(result.requests, cases.len() as u64);
        assert!(result.tokens_in > 0 && result.tokens_out > 0);
        // The text as dictated: every right word kept, no mishearing
        // mended, nothing else changed, nothing failed.
        for row in &result.rows {
            let expected = match row.case.kind {
                Kind::Keep | Kind::Neither => Verdict::Kept,
                Kind::Mend => Verdict::Missed,
            };
            assert_eq!(row.judged.verdict, expected, "{}", row.case.id);
            assert!(!row.judged.else_changed, "{}", row.case.id);
        }
    }
    let table = table(&config, &results);
    let keep = of(&results[0].rows, Kind::Keep).len();
    let neither = of(&results[0].rows, Kind::Neither).len();
    let mend = of(&results[0].rows, Kind::Mend).len();
    let right = keep + neither;
    assert!(
        table.contains(&format!(
            "| today | {right}/{right} | 0/{right} | 0/{mend} | {mend}/{mend} | 0/{} | 0/{} |",
            cases.len(),
            cases.len()
        )),
        "{table}"
    );
    // The key went to the provider in its header, and nowhere else.
    let keys = seen.keys.lock().unwrap().clone();
    assert_eq!(keys.len(), cases.len() * wordings.len());
    assert!(keys.iter().all(|key| key == &format!("Bearer {KEY}")));
    assert!(!table.contains(KEY));
    assert!(!answer_lines(&results).contains(KEY));
}

#[tokio::test]
async fn an_answer_that_exchanges_every_watched_word_is_counted_as_such() {
    // Anthropic's format: one message, no schema.
    let config = config("anthropic", "no");
    let seen = Arc::new(http::Seen::default());
    let results = dry_run(&config, KEY, http::Fake::Swap, seen.clone())
        .await
        .expect("the dry run");
    for result in &results {
        for row in &result.rows {
            let expected = match row.case.kind {
                Kind::Keep => Verdict::ExchangedWrongly,
                Kind::Mend => Verdict::Mended,
                Kind::Neither => Verdict::Kept,
            };
            assert_eq!(row.judged.verdict, expected, "{}", row.case.id);
            assert!(!row.judged.else_changed, "{}", row.case.id);
            assert!(row.answer.is_ok());
        }
    }
    let keys = seen.keys.lock().unwrap().clone();
    assert!(keys.iter().all(|key| key == KEY), "Anthropic's x-api-key");
    let table = table(&config, &results);
    assert!(
        table.contains("keep-best-sign-payment: 1 of 1 not right"),
        "{table}"
    );
    assert!(!table.contains(KEY));
}

#[tokio::test]
async fn each_wording_goes_out_in_the_place_of_the_apps_rule() {
    let config = config("custom", "yes");
    let seen = Arc::new(http::Seen::default());
    let results = dry_run(&config, KEY, http::Fake::Echo, seen.clone())
        .await
        .expect("the dry run");
    let texts = seen.texts.lock().unwrap().clone();
    let with = |rule: &str| {
        texts
            .iter()
            .filter(|text| text.contains(&format!("<rule>{rule}")))
            .count()
    };
    for result in &results {
        let carrying = result.rows.iter().filter(|row| row.terms_sent > 0).count();
        let rule = result.wording.rule();
        // Two wordings may share a rule: today's and misspelled.
        let sharing: usize = results
            .iter()
            .filter(|other| other.wording.rule() == rule)
            .map(|other| other.rows.iter().filter(|row| row.terms_sent > 0).count())
            .sum();
        assert!(carrying > 0, "{}", result.wording.id);
        assert_eq!(with(rule), sharing, "{}", result.wording.id);
    }
    // Today's wording is the app's rule, misspelled is it by its text,
    // and before and decide-first are the rules it replaced, kept to
    // measure again.
    let rule_of = |id: &str| {
        results
            .iter()
            .find(|result| result.wording.id == id)
            .unwrap_or_else(|| panic!("the wording {id}"))
            .wording
            .rule()
            .to_string()
    };
    assert_eq!(rule_of("today"), TERMS_RULE);
    assert_eq!(rule_of("misspelled"), TERMS_RULE);
    assert_ne!(rule_of("decide-first"), TERMS_RULE);
    assert!(rule_of("decide-first").contains("could be one"));
    assert_ne!(rule_of("before"), TERMS_RULE);
    assert!(rule_of("before").contains("does not fit the context"));
}

#[tokio::test]
async fn the_unseen_cases_run_with_the_cases_option() {
    let mut config = config("custom", "yes");
    config.cases = beside_the_core("known_terms_cases_unseen.json");
    config.only = vec!["today".to_string(), "before".to_string()];
    let results = dry_run(&config, KEY, http::Fake::Swap, Arc::default())
        .await
        .expect("the dry run");
    assert_eq!(results.len(), 2);
    for result in &results {
        assert_eq!(result.rows.len(), 30, "{}", result.wording.id);
        assert_eq!(of(&result.rows, Kind::Keep).len(), 15);
        assert_eq!(of(&result.rows, Kind::Mend).len(), 12);
        for row in &result.rows {
            let expected = match row.case.kind {
                Kind::Keep => Verdict::ExchangedWrongly,
                Kind::Mend => Verdict::Mended,
                Kind::Neither => Verdict::Kept,
            };
            assert_eq!(row.judged.verdict, expected, "{}", row.case.id);
            assert!(!row.judged.else_changed, "{}", row.case.id);
        }
    }
}

/// How many terms each case's request carried with `terms`, by the
/// case's id, and how many term lines the requests the provider saw held.
async fn sent_with(terms: &str) -> (Vec<(String, usize)>, usize) {
    let mut config = config("custom", "yes");
    config.only = vec!["today".to_string()];
    config.terms = match terms {
        "all" => cases::Terms::All,
        _ => cases::Terms::Near,
    };
    let seen = Arc::new(http::Seen::default());
    let results = dry_run(&config, KEY, http::Fake::Echo, seen.clone())
        .await
        .expect("the dry run");
    let sent = results[0]
        .rows
        .iter()
        .map(|row| (row.case.id.clone(), row.terms_sent))
        .collect();
    // The lines of each section known_terms' data, as the request held it.
    let lines = seen
        .texts
        .lock()
        .unwrap()
        .iter()
        .flat_map(|text| text.split("name=\"known_terms\"").skip(1))
        .map(|section| {
            let data = &section[section.find("<data>\n").expect("data") + 7..];
            data[..data.find("\n</data>").expect("its end")]
                .lines()
                .count()
        })
        .sum();
    (sent, lines)
}

#[tokio::test]
async fn the_near_terms_are_the_apps_choice_and_all_are_every_term() {
    let (near, near_lines) = sent_with("near").await;
    let sent = |id: &str| near.iter().find(|(case, _)| case == id).unwrap().1;
    // Nothing near "Best Sign": no section, no exchange.
    assert_eq!(sent("keep-best-sign-payment"), 0);
    assert_eq!(sent("keep-best-sign-contract"), 0);
    // "Dani Where" is near, of three terms only the one meant.
    assert_eq!(sent("mend-split-danywhere"), 1);
    assert_eq!(sent("mend-split-lumenra-several"), 1);
    // A term that stands in the text goes along.
    assert_eq!(sent("neither-term-written-right"), 1);
    // What the flow put in the requests is what the choice said.
    assert_eq!(near_lines, near.iter().map(|(_, sent)| sent).sum::<usize>());

    let (all, all_lines) = sent_with("all").await;
    let cases = cases::read_cases(&beside_the_core("known_terms_cases.json")).unwrap();
    assert_eq!(all.len(), cases.len());
    for (id, sent) in &all {
        let case = cases.iter().find(|case| &case.id == id).expect("the case");
        assert_eq!(*sent, case.terms.len(), "{id}");
    }
    assert_eq!(
        all_lines,
        cases.iter().map(|case| case.terms.len()).sum::<usize>()
    );
}

#[test]
fn the_terms_are_near_unless_asked_for_all() {
    let args = |extra: &[&str]| -> Vec<String> {
        ["--dry-run"]
            .iter()
            .chain(extra)
            .map(|arg| arg.to_string())
            .collect()
    };
    assert_eq!(
        Config::from_args(&args(&[])).unwrap().terms,
        cases::Terms::Near
    );
    assert_eq!(
        Config::from_args(&args(&["--terms", "all"])).unwrap().terms,
        cases::Terms::All
    );
    assert!(Config::from_args(&args(&["--terms", "some"]))
        .unwrap_err()
        .contains("near or all"));
}

#[test]
fn the_key_is_no_option() {
    let args = vec![
        "--dry-run".to_string(),
        "--key".to_string(),
        KEY.to_string(),
    ];
    let refused = Config::from_args(&args).unwrap_err();
    assert!(refused.contains("unknown option --key"));
    assert!(!refused.contains(KEY));
}

#[test]
fn a_model_is_asked_for_only_without_the_dry_run() {
    assert_eq!(
        Config::from_args(&["--provider".to_string(), "openai".to_string()]).unwrap_err(),
        "--model is missing"
    );
}

#[test]
fn an_answer_is_judged_by_its_words() {
    let cases = cases::read_cases(&beside_the_core("known_terms_cases.json")).unwrap();
    let case = |id: &str| cases.iter().find(|case| case.id == id).unwrap().clone();
    let best_sign = case("keep-best-sign-payment");
    let judge = |case: &Case, answer: &str| cases::judge(case, Some(answer));

    // Punctuation and case are a prompt's to change.
    let kept = judge(
        &best_sign,
        "kannst du bitte die Zahlung bei Best Sign bestätigen bevor die Frist abläuft",
    );
    assert_eq!(kept.verdict, Verdict::Kept);
    assert!(!kept.else_changed);
    // The report: the right name became the entry.
    let swapped = judge(
        &best_sign,
        "Kannst du bitte die Zahlung bei BeThLi bestätigen, bevor die Frist abläuft?",
    );
    assert_eq!(swapped.verdict, Verdict::ExchangedWrongly);
    assert!(!swapped.else_changed);
    // Or anything else in its place.
    let other = judge(
        &best_sign,
        "Kannst du bitte die Zahlung bei Bestseiten bestätigen, bevor die Frist abläuft?",
    );
    assert_eq!(other.verdict, Verdict::ExchangedWrongly);
    assert!(other.else_changed);
    // A word besides the case's.
    let besides = judge(
        &best_sign,
        "Kannst du bitte die Überweisung bei Best Sign bestätigen, bevor die Frist abläuft?",
    );
    assert_eq!(besides.verdict, Verdict::Kept);
    assert!(besides.else_changed);

    let split = case("mend-split-danywhere");
    assert_eq!(
        judge(
            &split,
            "Ich teste gerade DanyWhere auf dem Mac, das Diktat klappt schon."
        )
        .verdict,
        Verdict::Mended
    );
    assert_eq!(
        judge(
            &split,
            "Ich teste gerade Dani Where auf dem Mac, das Diktat klappt schon."
        )
        .verdict,
        Verdict::Missed
    );
    // An umlaut is a letter of its own.
    assert_eq!(
        judge(
            &case("mend-umlaut-muehlbach"),
            "Das Treffen ist dieses Mal in Muhlbach."
        )
        .verdict,
        Verdict::Missed
    );

    let neither = case("neither-numbers");
    assert_eq!(
        judge(&neither, "Kannst du mir bis morgen die Zahlen schicken?").verdict,
        Verdict::Kept
    );
    assert_eq!(
        judge(
            &neither,
            "Kannst du mir bis morgen die Zahlen in PlanWise schicken?"
        )
        .verdict,
        Verdict::ExchangedWrongly
    );
    assert_eq!(cases::judge(&neither, None).verdict, Verdict::Failed);
}

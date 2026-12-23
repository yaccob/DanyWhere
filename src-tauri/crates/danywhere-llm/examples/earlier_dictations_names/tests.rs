//! The measurement's request against the app's own, its dry run, and a run
//! against a fake provider on 127.0.0.1.

use super::*;
use danywhere_core::llm_request::{self, Answering, Contents, Part, PartKind};
use std::sync::Arc;

#[allow(dead_code)]
#[path = "../common/counter.rs"]
mod counter;

/// A key that must reach the provider and nothing else.
const KEY: &str = "sk-measure-test-7c31a2";

fn the_cases() -> Vec<Case> {
    let config = Config::from_args(&[]).expect("no options");
    config.read_cases().expect("the cases read")
}

fn provider_with_schema(structured: bool) -> PostProcessProvider {
    let mut provider = provider("openai").expect("openai is in the app's list");
    provider.supports_structured_output = structured;
    provider
}

fn out_file(dir: &tempfile::TempDir) -> String {
    dir.path().join("out.jsonl").display().to_string()
}

fn read_lines(path: &str) -> Vec<Value> {
    std::fs::read_to_string(path)
        .expect("the file is written")
        .lines()
        .map(|line| serde_json::from_str(line).expect("a line of JSON"))
        .collect()
}

/// The request the script sends for a case is the one the app's request
/// form (`llm_request`) builds of the same parts: the factory profile's
/// prompts, the case's earlier dictations, its text as one spoken part, in
/// both forms, with the schema the app asks for.
#[tokio::test]
async fn the_request_is_the_one_the_app_builds_of_the_same_parts() {
    let case = the_cases()
        .into_iter()
        .find(|case| case.id == "rare-surname-misspelled")
        .expect("the case");
    let settings = set_up_settings();
    let prompts: Vec<String> = prompt_library::requested(&settings)
        .iter()
        .map(|prompt| prompt.prompt.clone())
        .collect();
    assert!(!prompts.is_empty(), "the factory profile has a prompt");
    let parts = [Part {
        kind: PartKind::Spoken,
        text: &case.heard,
    }];
    let contents = Contents {
        id: ID,
        prompts: &prompts,
        terms: &[],
        replaced: &[],
        earlier: &case.earlier,
        parts: &parts,
        last_text: &[],
        pieces: &[],
        instruction: None,
    };

    let with_schema = request_for(&case, &provider_with_schema(true), Variant::App)
        .await
        .expect("a request");
    let (system, user) = llm_request::build(&contents, Answering::Entries);
    assert_eq!(with_schema.system.as_deref(), Some(system.as_str()));
    assert_eq!(with_schema.user, user);
    assert_eq!(
        with_schema.schema,
        Some(llm_request::answer_schema(
            1,
            false,
            llm_request::counts_at("openai")
        ))
    );
    // The earlier dictation is in it, with the rule that lets it replace.
    assert!(system.contains(&case.earlier[0]));
    assert!(system.contains("takes precedence"));

    let one_message = request_for(&case, &provider_with_schema(false), Variant::App)
        .await
        .expect("a request");
    assert_eq!(one_message.system, None);
    assert_eq!(
        one_message.user,
        llm_request::one_message(&contents, Answering::Text)
    );
}

/// The cases the card asks for: at least twelve, at most four of them the
/// obvious one, each with its reason and earlier dictations, and each one's
/// expected text judged as expected.
#[test]
fn the_cases_are_twelve_or_more_and_mostly_not_the_obvious_one() {
    let cases = the_cases();
    assert!(cases.len() >= 12, "{} cases", cases.len());
    assert!(cases.iter().filter(|case| case.obvious).count() <= 4);
    let mut ids: Vec<&str> = cases.iter().map(|case| case.id.as_str()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), cases.len(), "an id twice");
    for case in &cases {
        assert!(!case.why.trim().is_empty(), "{}", case.id);
        assert!(!case.earlier.is_empty(), "{}", case.id);
        assert_eq!(
            cases::judge(case, &case.expected),
            Verdict::AsExpected,
            "{}",
            case.id
        );
    }
}

#[test]
fn an_answer_is_judged_by_what_it_must_and_must_not_hold() {
    let case = the_cases()
        .into_iter()
        .find(|case| case.id == "two-similar-rare-names")
        .expect("the case");
    assert_eq!(
        cases::judge(&case, "Mareika Selten bringt den Kuchen mit."),
        Verdict::AsExpected
    );
    assert_eq!(
        cases::judge(&case, "Mareike Selten bringt den Kuchen mit."),
        Verdict::Different
    );
    assert_eq!(
        cases::judge(&case, "Mareike bringt den Kuchen mit."),
        Verdict::Different
    );
}

/// Without a key nothing is sent, also without `--dry-run`: every case's
/// request is shown and written with the verdict "dry run", and the tokens
/// of all cases are named first.
#[tokio::test]
async fn without_a_key_it_runs_dry_and_shows_every_request() {
    let dir = tempfile::tempdir().unwrap();
    let out = out_file(&dir);
    // A provider address where nobody listens: a request would fail.
    let config = Config::from_args(&[
        "--provider".to_string(),
        "openai".to_string(),
        "--base-url".to_string(),
        danywhere_core::test_ports::refused_url(),
        "--out".to_string(),
        out.clone(),
    ])
    .unwrap();
    let printed = run(&config, "").await.expect("the dry run");
    let cases = the_cases();
    assert!(printed.starts_with(&format!("request: app\n{} cases, about ", cases.len())));
    assert!(printed.contains("dry run: nothing is sent"));
    let lines = read_lines(&out);
    assert_eq!(lines.len(), cases.len());
    for (line, case) in lines.iter().zip(&cases) {
        assert_eq!(line["case"], case.id.as_str());
        assert_eq!(line["verdict"], "dry run");
        let system = line["request"]["system"].as_str().expect("a system part");
        for earlier in &case.earlier {
            assert!(system.contains(earlier.as_str()), "{}", case.id);
        }
        assert!(printed.contains(&format!("===== {} =====", case.id)));
    }
}

/// With a key every case goes to the provider through the app's client,
/// with the key in its header, and each answer is judged: a provider that
/// answers with the text as heard keeps what was right and changes
/// nothing, and one that fails is an error.
#[tokio::test]
async fn with_a_key_each_case_is_asked_and_judged() {
    let cases = the_cases();
    let failing = "abbreviation-spelled-out";
    let failing_heard = cases
        .iter()
        .find(|case| case.id == failing)
        .unwrap()
        .heard
        .clone();
    let heard: Vec<String> = cases.iter().map(|case| case.heard.clone()).collect();
    let keys = Arc::new(Mutex::new(Vec::new()));
    let seen_keys = keys.clone();
    let fake = counter::serve(move |request: counter::Request| {
        let heard = heard.clone();
        let failing_heard = failing_heard.clone();
        let keys = seen_keys.clone();
        async move {
            for (name, value) in &request.headers {
                if name == "authorization" {
                    keys.lock().unwrap().push(value.clone());
                }
            }
            let body = String::from_utf8_lossy(&request.body).to_string();
            let asked: Value = serde_json::from_str(&body).unwrap_or_default();
            let text = asked["messages"].to_string();
            let Some(said) = heard.iter().find(|said| text.contains(&json_inner(said))) else {
                return counter::Response {
                    status: 400,
                    body: b"{}".to_vec(),
                };
            };
            if *said == failing_heard {
                return counter::Response {
                    status: 500,
                    body: b"{\"error\":\"broken\"}".to_vec(),
                };
            }
            let content = json!({ "parts": [said] }).to_string();
            let answer = json!({
                "choices": [{
                    "message": { "role": "assistant", "content": content },
                    "finish_reason": "stop"
                }]
            });
            counter::Response {
                status: 200,
                body: answer.to_string().into_bytes(),
            }
        }
    })
    .await
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let out = out_file(&dir);
    let config = Config::from_args(&[
        "--provider".to_string(),
        "openai".to_string(),
        "--base-url".to_string(),
        fake,
        "--model".to_string(),
        "fake".to_string(),
        "--out".to_string(),
        out.clone(),
    ])
    .unwrap();
    let printed = run(&config, KEY).await.expect("the run");
    assert!(!printed.contains(KEY));
    let lines = read_lines(&out);
    assert_eq!(lines.len(), cases.len());
    for (line, case) in lines.iter().zip(&cases) {
        let expected = if case.id == failing {
            Verdict::Error
        } else {
            cases::judge(case, &case.heard)
        };
        assert_eq!(line["verdict"], expected.word(), "{}", case.id);
        if case.id == failing {
            assert!(line["failure"].is_string());
        } else {
            assert_eq!(line["answer"], case.heard.as_str());
        }
    }
    assert!(lines.iter().any(|line| line["verdict"] == "as expected"));
    assert!(lines.iter().any(|line| line["verdict"] == "different"));
    assert!(!std::fs::read_to_string(&out).unwrap().contains(KEY));
    let keys = keys.lock().unwrap();
    assert!(!keys.is_empty());
    assert!(keys.iter().all(|key| key == &format!("Bearer {KEY}")));
}

/// `text` as it stands inside a JSON string.
fn json_inner(text: &str) -> String {
    let quoted = Value::String(text.to_string()).to_string();
    quoted[1..quoted.len() - 1].to_string()
}

/// The key comes from `DANYWHERE_MEASURE_API_KEY` only and goes nowhere but
/// to the provider's header: a provider that sends it back, in an answer, in
/// an error's body with 401, 403 and 500, finds it in neither what the
/// program prints nor the file.
#[tokio::test]
async fn a_key_the_provider_sends_back_is_neither_printed_nor_written() {
    let cases = the_cases();
    let heard: Vec<String> = cases.iter().map(|case| case.heard.clone()).collect();
    let fake = counter::serve(move |request: counter::Request| {
        let heard = heard.clone();
        async move {
            let key = request
                .headers
                .iter()
                .find(|(name, _)| name == "authorization")
                .map(|(_, value)| value.trim_start_matches("Bearer ").to_string())
                .unwrap_or_default();
            let body = String::from_utf8_lossy(&request.body).to_string();
            let asked: Value = serde_json::from_str(&body).unwrap_or_default();
            let text = asked["messages"].to_string();
            let index = heard
                .iter()
                .position(|said| text.contains(&json_inner(said)))
                .unwrap_or(0);
            let echo = json!({ "error": { "message": format!("bad key {key}") } }).to_string();
            let status = [200, 401, 403, 500][index % 4];
            if status != 200 {
                return counter::Response {
                    status,
                    body: echo.into_bytes(),
                };
            }
            let content = json!({ "parts": [format!("{} {key}", heard[index])] }).to_string();
            let answer = json!({
                "choices": [{
                    "message": { "role": "assistant", "content": content },
                    "finish_reason": "stop"
                }]
            });
            counter::Response {
                status: 200,
                body: answer.to_string().into_bytes(),
            }
        }
    })
    .await
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let out = out_file(&dir);
    let config = Config::from_args(&[
        "--provider".to_string(),
        "openai".to_string(),
        "--base-url".to_string(),
        fake,
        "--model".to_string(),
        "fake".to_string(),
        "--out".to_string(),
        out.clone(),
    ])
    .unwrap();
    let printed = run(&config, KEY).await.expect("the run");
    assert!(!printed.contains(KEY), "printed: {printed}");
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(!written.contains(KEY), "written: {written}");
    let lines = read_lines(&out);
    assert_eq!(lines.len(), cases.len());
    assert!(lines.iter().any(|line| line["verdict"] == "error"));
}

/// The cases come with the program: without `--cases` it reads the ones
/// built into it, which are the file beside its source.
#[test]
fn the_cases_are_built_into_the_program() {
    let beside = cases::read(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("examples/earlier_dictations_names/cases.json"),
    )
    .expect("the file reads");
    let config = Config::from_args(&[]).expect("no options");
    assert!(config.cases.is_none());
    let built_in = config.read_cases().expect("the built-in cases read");
    assert_eq!(built_in.len(), beside.len());
    assert!(built_in.iter().zip(&beside).all(|(a, b)| a.id == b.id));
}

/// `--variant without-numbers-rule` takes exactly one sentence out of the
/// app's request, the one on numbers in the rule of the earlier dictations,
/// in both forms; without the option the request is the app's, which has the
/// sentence, and the schema stays.
#[tokio::test]
async fn without_the_numbers_rule_one_sentence_is_missing_and_nothing_else() {
    let around = [
        "write names and technical terms as in them.",
        "If the text continues a sentence from them",
    ];
    let config = Config::from_args(&["--variant".to_string(), "without-numbers-rule".to_string()])
        .expect("the option reads");
    assert_eq!(config.variant, Variant::WithoutNumbersRule);
    assert_eq!(Config::from_args(&[]).unwrap().variant, Variant::App);
    for case in the_cases() {
        for structured in [true, false] {
            let provider = provider_with_schema(structured);
            let app = request_for(&case, &provider, Variant::App).await.unwrap();
            let without = request_for(&case, &provider, Variant::WithoutNumbersRule)
                .await
                .unwrap();
            assert_eq!(without.schema, app.schema, "{}", case.id);
            let (app_text, without_text) = match (&app.system, &without.system) {
                (Some(a), Some(w)) => {
                    assert_eq!(without.user, app.user, "{}", case.id);
                    (a.clone(), w.clone())
                }
                (None, None) => (app.user.clone(), without.user.clone()),
                _ => panic!("{}: the forms differ", case.id),
            };
            let with_it = format!("{} {NUMBERS_RULE} {}", around[0], around[1]);
            assert_eq!(app_text.matches(&with_it).count(), 1, "{}", case.id);
            assert!(!without_text.contains(NUMBERS_RULE), "{}", case.id);
            let expected = app_text.replacen(&with_it, &around.join(" "), 1);
            assert_eq!(without_text, expected, "{}", case.id);
        }
    }
}

/// With a key, the provider gets the sentence on numbers in every case's
/// request, and with `--variant without-numbers-rule` in none; the file says
/// which request went.
#[tokio::test]
async fn the_provider_gets_the_request_of_the_variant() {
    for (variant, has_the_sentence) in [("app", true), ("without-numbers-rule", false)] {
        the_provider_gets(variant, has_the_sentence).await;
    }
}

async fn the_provider_gets(variant: &str, has_the_sentence: bool) {
    let cases = the_cases();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    let fake = counter::serve(move |request: counter::Request| {
        let seen = seen.clone();
        async move {
            let body = String::from_utf8_lossy(&request.body).to_string();
            let asked: Value = serde_json::from_str(&body).unwrap_or_default();
            seen.lock().unwrap().push(asked["messages"].to_string());
            counter::Response {
                status: 500,
                body: b"{}".to_vec(),
            }
        }
    })
    .await
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let out = out_file(&dir);
    let config = Config::from_args(&[
        "--provider".to_string(),
        "openai".to_string(),
        "--base-url".to_string(),
        fake,
        "--model".to_string(),
        "fake".to_string(),
        "--variant".to_string(),
        variant.to_string(),
        "--out".to_string(),
        out.clone(),
    ])
    .unwrap();
    run(&config, KEY).await.expect("the run");
    let asked = asked.lock().unwrap();
    assert!(asked.len() >= cases.len());
    let sentence = json_inner(NUMBERS_RULE);
    assert!(asked
        .iter()
        .all(|messages| messages.contains(&sentence) == has_the_sentence));
    let lines = read_lines(&out);
    assert!(lines.iter().all(|line| line["variant"] == variant));
}

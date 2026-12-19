use super::*;
use crate::history_versions::{SentRequest, StepPrompt, StepServer};
use crate::post_process_failure::FailureReason;
use crate::post_process_job::{JobContext, JobPrompt};

/// Made-up keys, tokens and passwords in every form a provider's answer,
/// an address or an error may carry them. None of them may stay.
const SECRETS: &[&str] = &[
    "sk-proj-Ab3dEf6hIj9kLm2nOp5qRs8t",
    "sk-ant-api03-Zy1xWv4uTs7rQp0oNm3l",
    "sk-or-v1-0a1b2c3d4e5f60718293a4b5c6d7e8f9",
    "AIzaSyD-made-up-0123456789abcdefghij",
    "ghp_0123456789abcdefghijABCDEFGHIJ012345",
    "xoxb-0123456789-made-up-token",
    "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJtYWRlLXVwIn0.c2lnbmF0dXJlLW1hZGUtdXA",
    "Q7f3k9Lm2Zx8Vb4Nc6Rt1Yp5Hs0Jd3Gw",
    "hunter2-made-up-pass",
    "my-own-key-value",
];

/// A text with every secret of [`SECRETS`] in its own form.
fn text_with_secrets() -> String {
    [
        "Incorrect API key provided: sk-proj-Ab3dEf6hIj9kLm2nOp5qRs8t.".to_string(),
        "x-api-key sk-ant-api03-Zy1xWv4uTs7rQp0oNm3l refused".to_string(),
        r#"{"error":{"message":"key sk-or-v1-0a1b2c3d4e5f60718293a4b5c6d7e8f9 has no credit"}}"#
            .to_string(),
        "https://generativelanguage.googleapis.com/v1?key=AIzaSyD-made-up-0123456789abcdefghij"
            .to_string(),
        "token ghp_0123456789abcdefghijABCDEFGHIJ012345 and xoxb-0123456789-made-up-token"
            .to_string(),
        "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJtYWRlLXVwIn0.c2lnbmF0dXJlLW1hZGUtdXA"
            .to_string(),
        r#"{"api_key": "Q7f3k9Lm2Zx8Vb4Nc6Rt1Yp5Hs0Jd3Gw"}"#.to_string(),
        "proxy at https://alice:hunter2-made-up-pass@llm.example.org/v1 failed".to_string(),
        "https://llm.example.org/v1/chat?api_key=my-own-key-value&x=1".to_string(),
    ]
    .join(" ")
}

fn assert_no_secret(text: &str) {
    for secret in SECRETS {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
}

#[test]
fn no_key_token_or_password_stays_in_a_text() {
    let cleaned = without_keys(&text_with_secrets());
    assert_no_secret(&cleaned);
    // What tells the person what happened stays.
    for kept in [
        "Incorrect API key provided",
        "has no credit",
        "generativelanguage.googleapis.com",
        "llm.example.org",
        "failed",
    ] {
        assert!(cleaned.contains(kept), "{kept} missing in {cleaned}");
    }
}

#[test]
fn a_text_without_keys_stays_as_it_is() {
    for text in [
        "The model gpt-5.4-mini is overloaded, try again later.",
        r#"{"error":{"message":"Bad request: max_tokens is too large","type":"invalid_request_error"}}"#,
        "Rate limit reached for requests per min (RPM): Limit 3, Used 3.",
        "Ünïcödé answer: Schlüssel fehlen nicht, nur die Zeit.",
    ] {
        assert_eq!(without_keys(text), text);
    }
}

#[test]
fn an_answer_shows_its_text_without_keys() {
    let error = format!(
        "API request failed with status 500: {}",
        r#"{"error":{"message":"The server had an error with key sk-proj-Ab3dEf6hIj9kLm2nOp5qRs8t"}}"#
    );
    let shown = answer_shown(&error).expect("an answer");
    assert!(shown.contains("The server had an error"), "{shown}");
    assert!(!shown.contains("API request failed"), "{shown}");
    assert_no_secret(&shown);
}

#[test]
fn of_401_and_403_only_the_status_shows() {
    for status in [401, 403] {
        let error = format!(
            "API request failed with status {status}: Incorrect API key provided: sk-pr************qRs8t"
        );
        assert_eq!(answer_shown(&error), None, "{status}");
    }
}

#[test]
fn a_long_answer_is_cut() {
    let error = format!(
        "API request failed with status 502: {}",
        "Bad gateway. ".repeat(40)
    );
    let shown = answer_shown(&error).expect("an answer");
    assert_eq!(shown.chars().count(), MAX_ANSWER_CHARS);
    assert!(shown.ends_with('…'), "{shown}");
}

#[test]
fn without_an_answer_nothing_shows() {
    for error in [
        "HTTP request failed: connection reset by peer",
        "API request failed with status 500: ",
        "error sending request: operation timed out",
        "",
    ] {
        assert_eq!(answer_shown(error), None, "{error}");
    }
}

fn details() -> AiStepDetails {
    AiStepDetails {
        prompts: vec![StepPrompt {
            name: "Clean up".to_string(),
            text: "Correct the punctuation.".to_string(),
        }],
        profile: None,
        provider: Some("openai".to_string()),
        model: Some("gpt-5.4-mini".to_string()),
        instruction: Some("make it friendly".to_string()),
        selection: None,
        request: Some(SentRequest {
            system: Some("You process the output …".to_string()),
            user: "<transcript>\nhallo welt\n</transcript>".to_string(),
            context_entry_ids: vec![1_795_300_000_001],
        }),
        text_pieces: 0,
        server: None,
        took_ms: Some(412),
    }
}

fn failure(reason: FailureReason) -> PostProcessFailure {
    PostProcessFailure {
        reason,
        provider: Some(("openai".to_string(), "OpenAI".to_string())),
        model: Some("gpt-5.4-mini".to_string()),
        seconds: None,
    }
}

#[test]
fn a_failed_step_keeps_what_a_step_that_worked_keeps() {
    let step = FailedStep::new(
        1_795_300_000_123,
        &details(),
        &failure(FailureReason::Status(500)),
        Some("The server had an error".to_string()),
        Reached::Yes,
    );
    let mut expected = VersionStep::new(VersionAuthor::Ai, Some(1_795_300_000_123));
    expected.prompt_name = Some("Clean up".to_string());
    expected.prompts = details().prompts;
    expected.provider = Some("openai".to_string());
    expected.model = Some("gpt-5.4-mini".to_string());
    expected.instruction = Some("make it friendly".to_string());
    expected.request = details().request;
    expected.took_ms = Some(412);
    assert_eq!(step.step, expected);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&step.failure).unwrap(),
        serde_json::json!({
            "reason": "status",
            "providerId": "openai",
            "provider": "OpenAI",
            "model": "gpt-5.4-mini",
            "status": 500
        })
    );
    assert_eq!(step.answer.as_deref(), Some("The server had an error"));
    assert_eq!(step.reached, Reached::Yes);
    assert_eq!(step.job, None);
    assert!(!step.step.added_later);
    assert!(step.clone().from_history().step.added_later);
}

#[test]
fn a_failure_that_names_a_key_keeps_it_out() {
    let step = FailedStep::new(
        0,
        &details(),
        &failure(FailureReason::other(&text_with_secrets())),
        Some(text_with_secrets()),
        Reached::Maybe,
    );
    let stored = serde_json::to_string(&step).unwrap();
    assert_no_secret(&stored);
}

#[test]
fn a_failure_before_anything_was_sent_says_so() {
    let step = FailedStep::new(
        0,
        &AiStepDetails::default(),
        &failure(FailureReason::NoModel),
        None,
        Reached::No,
    );
    assert_eq!(step.reached, Reached::No);
    assert_eq!(step.step.request, None);
}

#[test]
fn a_job_keeps_its_values_and_the_server_builds_the_request() {
    let job = Job {
        text: "hallo welt".to_string(),
        instruction: Some("make it friendly".to_string()),
        prompts: vec![JobPrompt {
            name: "Clean up".to_string(),
            text: "Correct the punctuation.".to_string(),
        }],
        known_terms: vec!["DanyWhere".to_string()],
        context: Some(JobContext {
            earlier: vec!["Gestern war es kalt.".to_string()],
            word_replacements: Vec::new(),
            pieces: vec![crate::collected_context::ContextPiece {
                text: "a piece".to_string(),
                app: None,
            }],
            parts: Vec::new(),
            older_selection: None,
        }),
        effort: None,
        openrouter_way: None,
        time_limit_ms: 30_000,
        name_check: None,
        request_id: None,
    };
    let details = AiStepDetails {
        request: None,
        server: Some(StepServer::ran(Some("Office".to_string()))),
        ..details()
    };
    let step = FailedStep::new(
        0,
        &details,
        &failure(FailureReason::Timeout),
        None,
        Reached::Maybe,
    )
    .of_job(&job);
    assert_eq!(
        step.job,
        Some(SentJob {
            text: "hallo welt".to_string(),
            known_terms: vec!["DanyWhere".to_string()],
            earlier: vec!["Gestern war es kalt.".to_string()],
            pieces: 1,
        })
    );
    assert_eq!(step.step.request, None);
}

#[test]
fn a_failed_step_reads_back_as_it_was_written() {
    let step = FailedStep::new(
        1_795_300_000_123,
        &details(),
        &failure(FailureReason::KeyRefused),
        None,
        Reached::Yes,
    );
    let json = serde_json::to_string(&step).unwrap();
    assert_eq!(serde_json::from_str::<FailedStep>(&json).unwrap(), step);
}

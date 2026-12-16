//! DanyWhere: a provider's error answer may repeat the request: what was
//! dictated, selected or collected. The log says what happened (the
//! status, the kind, the length, a known code) and never its words; the
//! notice keeps what it had (`danywhere_core::log_without_words`).

use danywhere_core::log_capture;
use danywhere_core::post_process_failure::FailureReason;
use danywhere_core::settings::{AppSettings, PostProcessApiFormat};

use super::{
    failed, post_process_settings, run_post_process, serve_in_turn, settings_with_effort,
    structured_settings,
};

/// The sentence a provider repeats in its error answer.
const MARK: &str = "Die Zitronenfalter tanzen um Mitternacht im Treppenhaus";

/// An error answer of OpenAI's form that repeats the request.
fn openai(code: &str) -> String {
    format!(
        r#"{{"error":{{"message":"Invalid request: '{MARK}' is not allowed","type":"invalid_request_error","param":"messages","code":"{code}"}}}}"#
    )
}

/// An error answer of Anthropic's form that repeats the request.
fn anthropic(kind: &str) -> String {
    format!(r#"{{"type":"error","error":{{"type":"{kind}","message":"messages.0: {MARK}"}}}}"#)
}

/// An answer in HTML, as a proxy or a gateway in between gives it.
fn html(title: &str) -> String {
    format!("<html><head><title>{title}</title></head><body><p>{MARK}</p></body></html>")
}

/// A text that lives as long as the test binary, as `serve_in_turn` wants.
fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// The cases: the status line, the answer, and the reason the notice
/// names, as before.
fn cases() -> Vec<(&'static str, String, FailureReason)> {
    vec![
        (
            "400 Bad Request",
            openai("invalid_value"),
            FailureReason::Status(400),
        ),
        (
            "401 Unauthorized",
            openai("invalid_api_key"),
            FailureReason::KeyRefused,
        ),
        (
            "429 Too Many Requests",
            openai("rate_limit_exceeded"),
            FailureReason::RateLimited,
        ),
        (
            "500 Internal Server Error",
            openai("server_error"),
            FailureReason::Status(500),
        ),
        (
            "400 Bad Request",
            anthropic("invalid_request_error"),
            FailureReason::Status(400),
        ),
        (
            "401 Unauthorized",
            anthropic("authentication_error"),
            FailureReason::KeyRefused,
        ),
        (
            "429 Too Many Requests",
            anthropic("rate_limit_error"),
            FailureReason::RateLimited,
        ),
        (
            "500 Internal Server Error",
            anthropic("api_error"),
            FailureReason::Status(500),
        ),
        (
            "400 Bad Request",
            html("400 Bad Request"),
            FailureReason::Status(400),
        ),
        (
            "401 Unauthorized",
            html("401 Authorization Required"),
            FailureReason::KeyRefused,
        ),
        (
            "429 Too Many Requests",
            html("429 Too Many Requests"),
            FailureReason::RateLimited,
        ),
        (
            "500 Internal Server Error",
            html("500 Internal Server Error"),
            FailureReason::Status(500),
        ),
    ]
}

/// Runs a post-processing with `settings` against answers that all are
/// `status` with `body` (as many as it may ask), and gives what came of it
/// with the lines this thread logged meanwhile.
fn run(
    settings: impl FnOnce(&str) -> AppSettings,
    status: &'static str,
    body: &str,
) -> (super::PostProcessOutcome, Vec<String>) {
    log_capture::start();
    let before = log_capture::mine().len();
    let body = leak(body.to_string());
    let (url, _requests) = serve_in_turn(vec![(status, body); 4]);
    let settings = settings(&url);
    let outcome = run_post_process(&settings, "hello");
    let lines = log_capture::mine().split_off(before);
    (outcome, lines)
}

fn assert_without_the_mark(lines: &[String], case: &str) {
    for line in lines {
        assert!(!line.contains(MARK), "{case}: the log holds {line}");
        assert!(
            !line.contains("Zitronenfalter"),
            "{case}: the log holds {line}"
        );
    }
}

fn as_anthropic(base_url: &str) -> AppSettings {
    let mut settings = post_process_settings(base_url);
    let id = settings.post_process_provider_id.clone();
    if let Some(provider) = settings
        .post_process_providers
        .iter_mut()
        .find(|provider| provider.id == id)
    {
        provider.api_format = PostProcessApiFormat::Anthropic;
    }
    settings
}

fn as_anthropic_with_the_schema(base_url: &str) -> AppSettings {
    let mut settings = structured_settings(base_url);
    let id = settings.post_process_provider_id.clone();
    if let Some(provider) = settings
        .post_process_providers
        .iter_mut()
        .find(|provider| provider.id == id)
    {
        provider.api_format = PostProcessApiFormat::Anthropic;
    }
    settings
}

type Settings = fn(&str) -> AppSettings;

#[test]
fn an_error_answer_that_repeats_the_dictation_stays_out_of_the_log() {
    for (status, body, reason) in cases() {
        let ways: [(&str, Settings); 2] = if body.contains(r#""type":"error""#) {
            [
                ("Anthropic, one message", as_anthropic),
                ("Anthropic, with the schema", as_anthropic_with_the_schema),
            ]
        } else {
            [
                ("one message", post_process_settings),
                ("with the schema", structured_settings),
            ]
        };
        for (way, settings) in ways {
            let case = format!("{status}, {way}: {body}");
            let (outcome, lines) = run(settings, status, &body);
            assert_without_the_mark(&lines, &case);
            // The log still says what happened.
            assert!(
                lines
                    .iter()
                    .any(|line| line.contains(&status[..3]) && line.contains("left out")),
                "{case}: {lines:#?}"
            );
            // The notice names what it named before.
            let settings = settings("http://127.0.0.1:9");
            assert_eq!(outcome, failed(&settings, reason.clone()), "{case}");
        }
    }
}

#[test]
fn the_codes_of_the_answers_stay_in_the_log() {
    let (_, lines) = run(
        post_process_settings,
        "429 Too Many Requests",
        &openai("rate_limit_exceeded"),
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("code rate_limit_exceeded")),
        "{lines:#?}"
    );
    let (_, lines) = run(
        as_anthropic,
        "400 Bad Request",
        &anthropic("invalid_request_error"),
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("code invalid_request_error")),
        "{lines:#?}"
    );
}

#[test]
fn an_effort_the_endpoint_refuses_is_logged_without_its_answer() {
    let (_, lines) = run(
        |url| settings_with_effort(url, "low"),
        "400 Bad Request",
        &openai("unsupported_parameter"),
    );
    assert_without_the_mark(&lines, "a refused effort");
    assert!(
        lines
            .iter()
            .any(|line| line.contains("rejected the request's reasoning fields")),
        "{lines:#?}"
    );
}

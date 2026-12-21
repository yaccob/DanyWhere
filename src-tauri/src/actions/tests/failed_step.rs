//! DanyWhere: a post-processing that gave no text keeps its step for
//! History (`danywhere_core::failed_step`), on every way: a provider of
//! one's own, the local model, a spoken instruction alone, and a job a
//! DanyWhere or Sharplight server got (both behind the port
//! `ServerPostProcess`). For each kind of failure: refused, not sent, lost
//! on the way, the time limit, an answer without a text.

use std::io::{Read, Write};
use std::net::TcpListener;

use danywhere_core::failed_request::Reached;
use danywhere_core::failed_step::{FailedStep, SentJob};
use danywhere_core::history_versions::{ServerPart, StepServer};
use danywhere_core::post_process_place::{ServerJobError, ServerPostProcessing};
use danywhere_core::post_processing::ProcessedTranscription;
use danywhere_core::server_protocol::ErrorCode;

use super::through_server::{
    connected, model_setting, process as process_at, settings_at, NeverAnswers, Untouched, GEMMA,
    SERVER,
};
use super::{post_process_settings, process_with, process_with_instruction, serve_once_with};

const SPOKEN: &str = "also die zahlen für märz stehen jetzt im blatt";

/// The failed step `processed` keeps, its time checked.
fn failed_step(processed: &ProcessedTranscription) -> FailedStep {
    assert!(processed.post_process_failure.is_some(), "no failure");
    let step = processed
        .post_process_failed_step
        .clone()
        .expect("a failure keeps its step");
    assert!(
        step.step.at.is_some_and(|at| at > 1_700_000_000_000),
        "{:?}",
        step.step.at
    );
    step
}

/// The failure's reason, as its detail names it.
fn reason_of(step: &FailedStep) -> String {
    let detail: serde_json::Value = serde_json::from_str(&step.failure).expect("JSON");
    detail["reason"].as_str().unwrap_or_default().to_string()
}

/// Post-processes [`SPOKEN`] with `settings` from this computer.
fn process(settings: &danywhere_core::settings::AppSettings) -> ProcessedTranscription {
    process_with(settings, SPOKEN, true, None).0
}

/// Accepts one request, reads it and hangs up without an answer.
fn serve_and_hang_up() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 16384];
        let _ = stream.read(&mut request);
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 500\r\n\r\n{\"cho");
        drop(stream);
    });
    format!("http://{address}")
}

// ---- a provider of one's own ------------------------------------------

#[test]
fn a_provider_that_refuses_keeps_the_request_and_its_status_alone() {
    let url = serve_once_with(
        "401 Unauthorized",
        r#"{"error":{"message":"Incorrect API key provided: sk-te*********ey12"}}"#,
    );
    let processed = process(&post_process_settings(&url));
    let step = failed_step(&processed);
    assert_eq!(reason_of(&step), "key-refused");
    assert_eq!(step.answer, None, "401 shows its status alone");
    assert_eq!(step.reached, Reached::Yes);
    assert_eq!(step.step.provider.as_deref(), Some("openai"));
    assert_eq!(step.step.model.as_deref(), Some("model"));
    let request = step.step.request.clone().expect("the request");
    assert!(request.user.contains(SPOKEN), "{request:?}");
    assert!(step.step.took_ms.is_some());
    assert_eq!(step.job, None);
    assert_eq!(step.step.prompts.len(), 1);
    // What the entry kept before stays.
    assert!(processed.failed_request().is_some());
}

#[test]
fn a_provider_that_cannot_be_reached_sent_nothing() {
    let processed = process(&post_process_settings(
        &danywhere_core::llm_test_server::no_server(),
    ));
    let step = failed_step(&processed);
    assert_eq!(reason_of(&step), "unreachable");
    assert_eq!(step.reached, Reached::No);
    // The request that was to go, which never left.
    assert!(step.step.request.is_some());
    assert_eq!(step.answer, None);
}

#[test]
fn a_connection_lost_on_the_way_may_have_reached_the_provider() {
    let processed = process(&post_process_settings(&serve_and_hang_up()));
    let step = failed_step(&processed);
    assert_eq!(step.reached, Reached::Maybe, "{}", step.failure);
    assert!(step.step.request.is_some());
}

#[test]
fn a_provider_that_runs_out_of_time_keeps_what_went_out_and_how_long() {
    let (url, _hold) = super::serve_never();
    let mut settings = post_process_settings(&url);
    settings.post_process_timeout_secs = 5;
    let processed = process(&settings);
    let step = failed_step(&processed);
    assert_eq!(reason_of(&step), "timeout");
    assert_eq!(step.reached, Reached::Maybe);
    assert!(step.step.request.is_some());
    let took = step.step.took_ms.expect("its time");
    assert!(took >= 4_900, "{took}");
}

#[test]
fn an_answer_without_a_text_keeps_the_request() {
    let url = serve_once_with("200 OK", r#"{"choices":[{"message":{"content":"   "}}]}"#);
    let processed = process(&post_process_settings(&url));
    let step = failed_step(&processed);
    assert_eq!(reason_of(&step), "empty-reply");
    assert_eq!(step.reached, Reached::Yes);
    assert!(step.step.request.is_some());
}

#[test]
fn an_answer_that_would_lose_text_shows_what_came_back() {
    // A list without the dictation's one part: History's failed step
    // shows what came back, as the failed request keeps it.
    let content = r#"{"parts":[]}"#;
    let body = serde_json::json!({ "choices": [{ "message": { "content": content } }] });
    let url = serve_once_with("200 OK", Box::leak(body.to_string().into_boxed_str()));
    let step = failed_step(&process(&super::structured_settings(&url)));
    assert_eq!(reason_of(&step), "empty-reply");
    assert_eq!(step.reached, Reached::Yes);
    assert_eq!(step.answer.as_deref(), Some(content));
}

#[test]
fn an_answer_that_is_no_text_shows_what_came_back() {
    // The list fits, but its one entry is no text (`reply_check`): the
    // failed step shows it, as an answer whose list doesn't fit.
    let content = r#"{"parts":["…"]}"#;
    let body = serde_json::json!({ "choices": [{ "message": { "content": content } }] });
    let url = serve_once_with("200 OK", Box::leak(body.to_string().into_boxed_str()));
    let processed = process(&super::structured_settings(&url));
    let step = failed_step(&processed);
    assert_eq!(reason_of(&step), "implausible-reply");
    assert_eq!(step.reached, Reached::Yes);
    assert_eq!(step.answer.as_deref(), Some("…"));
    // History's failed request keeps it too.
    let record = processed.failed_request().expect("the failed request");
    assert_eq!(record.answer.as_deref(), Some("…"));
}

#[test]
fn an_error_answer_shows_its_text() {
    let url = serve_once_with(
        "500 Internal Server Error",
        r#"{"error":{"message":"The server had an error while processing your request."}}"#,
    );
    let step = failed_step(&process(&post_process_settings(&url)));
    assert_eq!(reason_of(&step), "status");
    let answer = step.answer.expect("the answer's text");
    assert!(answer.contains("The server had an error"), "{answer}");
}

#[test]
fn a_failure_before_anything_was_sent_says_nothing_was_sent() {
    let mut settings = post_process_settings("http://127.0.0.1:9");
    let provider = settings.post_process_provider_id.clone();
    settings.post_process_models.insert(provider, String::new());
    let step = failed_step(&process(&settings));
    assert_eq!(reason_of(&step), "no-model");
    assert_eq!(step.reached, Reached::No);
    assert_eq!(step.step.request, None);
    assert_eq!(step.step.took_ms, None);
}

/// Made-up keys, a password and a token where a provider's address, its
/// key and its answer carry them.
const KEY: &str = "sk-proj-Ab3dEf6hIj9kLm2nOp5qRs8t";
const URL_KEY: &str = "AIzaSyD-made-up-0123456789abcdefghij";
const PASSWORD: &str = "hunter2-made-up-pass";
const TOKEN: &str = "Q7f3k9Lm2Zx8Vb4Nc6Rt1Yp5Hs0Jd3Gw";

#[test]
fn no_key_of_the_address_the_settings_or_the_answer_is_kept() {
    let url = serve_once_with(
        "500 Internal Server Error",
        r#"{"error":{"message":"upstream refused key sk-proj-Ab3dEf6hIj9kLm2nOp5qRs8t","token":"Q7f3k9Lm2Zx8Vb4Nc6Rt1Yp5Hs0Jd3Gw","url":"https://alice:hunter2-made-up-pass@llm.example.org/v1?key=AIzaSyD-made-up-0123456789abcdefghij"}}"#,
    );
    let address = url.replacen("http://", &format!("http://alice:{PASSWORD}@"), 1);
    let mut settings = post_process_settings(&format!("{address}/v1?key={URL_KEY}"));
    let provider = settings.post_process_provider_id.clone();
    settings
        .post_process_api_keys
        .insert(provider, KEY.to_string());
    let step = failed_step(&process(&settings));
    let kept = serde_json::to_string(&step).unwrap();
    for secret in [KEY, URL_KEY, PASSWORD, TOKEN, "alice:", "127.0.0.1"] {
        assert!(!kept.contains(secret), "{secret} in {kept}");
    }
    assert!(step
        .answer
        .is_some_and(|answer| answer.contains("upstream refused")));
}

// ---- the local model and a spoken instruction ---------------------------

#[test]
fn the_local_model_keeps_its_step_on_this_computer() {
    // No helper runs in the tests: the request fails here.
    let processed = process(&super::local_model_settings("gemma-4-12b"));
    let step = failed_step(&processed);
    assert_eq!(step.step.provider.as_deref(), Some("local"));
    assert_eq!(step.step.model.as_deref(), Some("gemma-4-12b"));
    assert!(
        !processed
            .failed_request()
            .expect("its request")
            .left_this_computer(),
        "nothing left this computer"
    );
}

#[test]
fn a_spoken_instruction_alone_keeps_its_request() {
    let url = serve_once_with("503 Service Unavailable", r#"{"error":"overloaded"}"#);
    let (processed, _) = process_with_instruction(
        &post_process_settings(&url),
        "",
        Some("schreib eine kurze Absage"),
        true,
        None,
    );
    let step = failed_step(&processed);
    assert_eq!(
        step.step.instruction.as_deref(),
        Some("schreib eine kurze Absage")
    );
    let request = step.step.request.expect("the request");
    assert!(
        request.user.contains("schreib eine kurze Absage")
            || request
                .system
                .is_some_and(|system| system.contains("schreib eine kurze Absage"))
    );
}

#[test]
fn a_text_that_came_keeps_no_failed_step_but_its_time() {
    let url = serve_once_with(
        "200 OK",
        r#"{"choices":[{"message":{"content":"Also, die Zahlen für März stehen jetzt im Blatt."}}]}"#,
    );
    let mut settings = post_process_settings(&url);
    for provider in settings.post_process_providers.iter_mut() {
        provider.supports_structured_output = false;
    }
    let processed = process(&settings);
    assert_eq!(
        processed.post_processed_text.as_deref(),
        Some("Also, die Zahlen für März stehen jetzt im Blatt."),
        "{:?}",
        processed.post_process_failure
    );
    assert_eq!(processed.post_process_failed_step, None);
    assert!(processed.post_process_details.took_ms.is_some());
}

// ---- a job at a DanyWhere or Sharplight server --------------------------

/// The job's values as the server got them, for [`SPOKEN`].
fn job_of_spoken() -> SentJob {
    SentJob {
        text: SPOKEN.to_string(),
        known_terms: Vec::new(),
        earlier: Vec::new(),
        pieces: 0,
    }
}

/// The failed step of [`SPOKEN`] at `server`, by the setting `setting`;
/// the profile's provider is never asked.
fn at_server(
    server: &dyn danywhere_core::post_process_place::ServerPostProcess,
    setting: ServerPostProcessing,
) -> FailedStep {
    let (url, _untouched) = Untouched::new();
    let settings = settings_at(&url, setting);
    failed_step(&process_at(server, &settings, SPOKEN, None, None))
}

#[test]
fn a_job_the_server_refused_or_failed_keeps_its_values() {
    // Handed on: the provider refused the key the server handed on.
    let server = connected();
    server.answers(Err(ServerJobError::Failed(
        danywhere_core::post_process_failure::FailureReason::KeyRefused,
    )));
    let step = at_server(&server, ServerPostProcessing::Forward);
    assert_eq!(reason_of(&step), "key-refused");
    assert_eq!(step.job, Some(job_of_spoken()));
    assert_eq!(step.step.request, None, "the server builds the request");
    assert_eq!(step.reached, Reached::Yes);
    assert_eq!(
        step.step.server,
        Some(StepServer {
            with_key: true,
            ..StepServer::here(Some(SERVER.to_string()), ServerPart::Failed, true)
        })
    );
    // The server's own model gave an answer without a text.
    let server = connected();
    server.answers(Err(ServerJobError::Failed(
        danywhere_core::post_process_failure::FailureReason::EmptyReply,
    )));
    let step = at_server(&server, model_setting());
    assert_eq!(reason_of(&step), "empty-reply");
    assert_eq!(step.step.model.as_deref(), Some(GEMMA));
    assert_eq!(step.step.provider, None);
    // The server's queue refused it: it got the job.
    let server = connected();
    server.answers(Err(ServerJobError::Refused(ErrorCode::QueueFull)));
    let step = at_server(&server, model_setting());
    assert_eq!(step.reached, Reached::Yes);
    assert_eq!(step.job, Some(job_of_spoken()));
}

#[test]
fn a_job_that_was_not_sent_says_nothing_was_sent() {
    let server = connected();
    server.answers(Err(ServerJobError::NotSent(ErrorCode::RequestTooLarge)));
    let step = at_server(&server, model_setting());
    assert_eq!(step.reached, Reached::No);
    assert_eq!(
        step.step.server,
        Some(StepServer::here(
            Some(SERVER.to_string()),
            ServerPart::Failed,
            false
        ))
    );
}

#[test]
fn a_job_lost_on_the_way_may_have_reached_the_server() {
    let server = connected();
    server.answers(Err(ServerJobError::Lost { sent: true }));
    let step = at_server(&server, model_setting());
    assert_eq!(step.reached, Reached::Maybe);
    assert!(step
        .step
        .server
        .as_ref()
        .is_some_and(|server| server.unsure));
}

#[test]
fn a_job_still_at_the_server_when_the_time_ran_out_keeps_its_values_and_time() {
    let (url, _untouched) = Untouched::new();
    let mut settings = settings_at(&url, model_setting());
    settings.post_process_timeout_secs = 5;
    let processed = process_at(&NeverAnswers, &settings, SPOKEN, None, None);
    let step = failed_step(&processed);
    assert_eq!(reason_of(&step), "timeout");
    assert_eq!(step.reached, Reached::Maybe);
    assert_eq!(step.job, Some(job_of_spoken()));
    assert!(step.step.took_ms.is_some_and(|took| took >= 4_900));
}

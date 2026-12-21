use super::*;

#[test]
fn the_profiles_effort_goes_with_the_request() {
    let (url, bodies) = serve_in_turn(vec![("200 OK", POLISHED)]);
    let settings = settings_with_effort(&url, "high");
    let report = danywhere_core::runtime::block_on(post_process_transcription(
        &settings, "hello", None, None,
    ));
    assert_eq!(report.outcome.text(), Some("polished"));
    assert_eq!(report.effort_refused_by, None);
    let body = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(body["reasoning_effort"], "high", "{body}");
}

#[test]
fn a_limit_on_the_structured_request_is_not_asked_again_without_the_schema() {
    for (body, reason) in [
        (OUT_OF_QUOTA, FailureReason::NoCredit),
        (TOKENS_PER_MINUTE, FailureReason::RateLimited),
        (PLAN_USED_UP, FailureReason::PlanLimit),
    ] {
        let (url, bodies) =
            serve_in_turn(vec![("429 Too Many Requests", body), ("200 OK", POLISHED)]);
        let settings = structured_settings(&url);
        assert_eq!(
            run_post_process(&settings, "hello"),
            failed(&settings, reason),
            "{body}"
        );
        let first = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(first.get("response_format").is_some(), "{first}");
        assert!(
            bodies.recv_timeout(Duration::from_millis(300)).is_err(),
            "a second request after {body}"
        );
    }
}

#[test]
fn a_free_openrouter_429_with_no_free_request_left_is_the_days_limit() {
    let (url, bodies) = serve_in_turn(vec![
        ("429 Too Many Requests", OPENROUTER_RATE_429),
        ("200 OK", KEY_NONE_LEFT),
    ]);
    let settings = openrouter_free_settings(&url);
    assert_eq!(
        run_post_process(&settings, "hello"),
        failed(&settings, FailureReason::FreeDailyLimit)
    );
    let chat = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(chat.get("messages").is_some(), "{chat}");
    // The key info: a GET without a body.
    let key = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(key, serde_json::Value::Null);
}

#[test]
fn a_free_openrouter_429_with_free_requests_left_keeps_its_reason() {
    let (url, _) = serve_in_turn(vec![
        ("429 Too Many Requests", OPENROUTER_BUSY_429),
        ("200 OK", KEY_SOME_LEFT),
    ]);
    let settings = openrouter_free_settings(&url);
    assert_eq!(
        run_post_process(&settings, "hello"),
        failed(&settings, FailureReason::FreeBusy)
    );
}

#[test]
fn a_schema_the_provider_does_not_take_falls_back_to_the_single_message() {
    let (url, bodies) = serve_in_turn(vec![
        ("400 Bad Request", SCHEMA_REFUSED),
        ("200 OK", POLISHED),
    ]);
    let settings = structured_settings(&url);
    assert_eq!(
        run_post_process(&settings, "hello").text(),
        Some("polished")
    );
    let first = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(first.get("response_format").is_some(), "{first}");
    let second = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(second.get("response_format").is_none(), "{second}");
}

#[test]
fn without_an_effort_the_request_has_no_reasoning_field() {
    let (url, bodies) = serve_in_turn(vec![("200 OK", POLISHED)]);
    let settings = post_process_settings(&url);
    assert_eq!(
        run_post_process(&settings, "hello").text(),
        Some("polished")
    );
    let body = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(body.get("reasoning_effort").is_none(), "{body}");
}

#[test]
fn a_refused_effort_still_gives_the_text_and_names_the_model() {
    let (url, bodies) = serve_in_turn(vec![
        (
            "400 Bad Request",
            r#"{"error":"unsupported reasoning_effort"}"#,
        ),
        ("200 OK", POLISHED),
    ]);
    let settings = settings_with_effort(&url, "xhigh");
    let report = danywhere_core::runtime::block_on(post_process_transcription(
        &settings, "hello", None, None,
    ));
    assert_eq!(report.outcome.text(), Some("polished"));
    assert_eq!(report.effort_refused_by.as_deref(), Some("model"));
    let first = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(first["reasoning_effort"], "xhigh");
    let retry = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(retry.get("reasoning_effort").is_none(), "{retry}");
}

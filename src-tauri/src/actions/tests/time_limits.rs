use super::*;

#[test]
fn post_processing_gives_up_at_the_time_limit_from_the_settings() {
    let (url, _hold) = serve_never();
    let mut settings = post_process_settings(&url);
    settings.post_process_timeout_secs = 5;

    let started = std::time::Instant::now();
    let outcome = danywhere_core::runtime::block_on(async {
        // Handy's fixed 60 s would run far past this, as would no limit
        // at all; a busy machine has the time between.
        tokio::time::timeout(
            Duration::from_secs(30),
            post_process_within_time_limit(&settings, "hello", None, None),
        )
        .await
        .map(|report| report.outcome)
    });
    let elapsed = started.elapsed();

    // DanyWhere: and says so, with the time limit.
    assert_eq!(
        outcome,
        Ok(failed(&settings, FailureReason::Timeout)),
        "post-processing must give up after the 5 s from the settings"
    );
    // Not before the time is up; how long after it depends on how busy
    // the machine is.
    assert!(
        elapsed >= Duration::from_millis(4900),
        "gave up after {elapsed:?}"
    );
}

// User, 2026-12-05: the local model's limit grows with the dictation,
// with plenty to spare; other providers keep the settings' limit for a
// dictation as short as this.
#[test]
fn the_local_model_gets_a_longer_limit_for_a_longer_dictation() {
    let mut settings = post_process_settings("http://127.0.0.1:9");
    let three_minutes = "x".repeat(2760);
    assert_eq!(
        super::super::time_limit(&settings, &three_minutes, None, None),
        Duration::from_secs(60),
        "a provider on the network"
    );
    settings.post_process_provider_id =
        danywhere_core::settings::LOCAL_MODEL_PROVIDER_ID.to_string();
    assert_eq!(
        super::super::time_limit(&settings, &three_minutes, None, None),
        Duration::from_secs(386)
    );
    assert_eq!(
        super::super::time_limit(&settings, &three_minutes, Some("formeller"), None),
        Duration::from_secs(386),
        "nine bytes more to read"
    );
    assert_eq!(
        super::super::time_limit(&settings, "ok", None, None),
        Duration::from_secs(61)
    );
}

// User, 2026-12-05 16:32 (option a): the local model's answer limit
// grows with the dictation; for other providers the client finds one where
// it needs to (`answer_limits`).
#[test]
fn the_local_model_is_asked_for_an_answer_that_grows_with_the_dictation() {
    let local = danywhere_core::settings::LOCAL_MODEL_PROVIDER_ID;
    let ten_minutes = "x".repeat(9200);
    assert_eq!(
        super::super::answer_limit(local, &ten_minutes, None, None),
        Some(4090)
    );
    assert_eq!(
        super::super::answer_limit(local, "ok", None, None),
        Some(2048),
        "never less than the helper's default"
    );
    for provider in ["openai", "openrouter", "custom", "anthropic"] {
        assert_eq!(
            super::super::answer_limit(provider, &ten_minutes, None, None),
            None,
            "{provider}"
        );
    }
}

// A second request without the schema would meet the same limit, and
// take as long again.
#[test]
fn a_dictation_too_long_for_the_local_model_is_not_asked_again_without_the_schema() {
    assert!(super::super::ends_without_fallback(
        &FailureReason::TooLongForLocalModel
    ));
}

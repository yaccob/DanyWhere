use super::*;

// Review of feat/more-local-models, finding 1: a blank id for the local
// provider stands for the suggested model (the settings window shows it
// as chosen), so its request is tried; here it fails only because the
// tests set up no local server.
#[test]
fn a_blank_local_model_is_tried_as_the_suggested_one() {
    use crate::local_llm::{BASE_URL, PROVIDER_ID};
    let mut settings = post_process_settings("http://127.0.0.1:1");
    if settings.post_process_provider(PROVIDER_ID).is_none() {
        let mut local = settings
            .active_post_process_provider()
            .cloned()
            .expect("the default provider");
        local.id = PROVIDER_ID.to_string();
        local.base_url = BASE_URL.to_string();
        settings.post_process_providers.push(local);
    }
    settings.post_process_provider_id = PROVIDER_ID.to_string();
    settings.local_models = danywhere_core::post_process_setup::LocalModels::fixed(true);
    for stored in ["", "  "] {
        settings
            .post_process_models
            .insert(PROVIDER_ID.to_string(), stored.to_string());
        let outcome = run_post_process(&settings, "hello");
        assert!(
            matches!(outcome, PostProcessOutcome::Failed(_)),
            "{stored:?}: {outcome:?}"
        );
        assert_ne!(
            outcome,
            failed(&settings, FailureReason::NoModel),
            "{stored:?}"
        );
        assert_ne!(
            outcome,
            failed(&settings, FailureReason::LocalModelMissing),
            "{stored:?}"
        );
    }
}

#[test]
fn a_post_processing_reply_is_done() {
    let url = serve_once(r#"{"choices":[{"message":{"content":"polished"}}]}"#);
    assert_eq!(
        run_post_process(&post_process_settings(&url), "hello").text(),
        Some("polished")
    );
}

#[test]
fn a_post_processing_reply_with_no_content_failed() {
    let url = serve_once(r#"{"choices":[]}"#);
    let settings = post_process_settings(&url);
    assert_eq!(
        run_post_process(&settings, "hello"),
        failed(&settings, FailureReason::EmptyReply)
    );
}

/// DanyWhere: the case that made the notice name its reason (user,
/// 2026-11-23): Ollama no longer has the model.
#[test]
fn a_model_the_provider_doesn_t_have_is_the_reason() {
    let url = serve_once_with(
        "404 Not Found",
        r#"{"error":{"message":"model 'model' not found","type":"not_found_error","param":null,"code":null}}"#,
    );
    let settings = post_process_settings(&url);
    assert_eq!(
        run_post_process(&settings, "hello"),
        failed(&settings, FailureReason::ModelNotFound)
    );
}

#[test]
fn a_refusal_says_whether_the_key_was_missing_or_refused() {
    let refusal = r#"{"error":{"message":"Incorrect API key provided","code":"invalid_api_key"}}"#;
    // A server of one's own needs no key until it refuses without one.
    let settings = on_own_server(post_process_settings(&serve_once_with(
        "401 Unauthorized",
        refusal,
    )));
    assert_eq!(
        run_post_process(&settings, "hello"),
        failed(&settings, FailureReason::NoApiKey)
    );

    let mut settings = post_process_settings(&serve_once_with("401 Unauthorized", refusal));
    let provider_id = settings.post_process_provider_id.clone();
    settings
        .post_process_api_keys
        .insert(provider_id, "sk-wrong".to_string());
    assert_eq!(
        run_post_process(&settings, "hello"),
        failed(&settings, FailureReason::KeyRefused)
    );
}

/// DanyWhere: the post-processing setup (sidecar note
/// `2026-11-26_2250_nachbearbeitung-einstieg-umsetzung`, section 2): a
/// provider that needs a key isn't asked without one, so the dictation
/// doesn't leave the computer; the notice says the key is missing.
#[test]
fn a_provider_without_its_key_is_not_asked() {
    let (url, request) = serve_once_capturing(POLISHED);
    let mut settings = post_process_settings(&url);
    let provider_id = settings.post_process_provider_id.clone();
    settings
        .post_process_api_keys
        .insert(provider_id, "  ".to_string());
    assert_eq!(
        run_post_process(&settings, "hello"),
        failed(&settings, FailureReason::NoApiKey)
    );
    assert!(
        request.recv_timeout(Duration::from_millis(300)).is_err(),
        "nothing left the computer"
    );
}

/// Review of 2026-11-27, M7: before the setup was ever finished, what
/// is missing is the setup, not a part of a provider the user never
/// chose (OpenAI without a model on a new installation).
#[test]
fn before_the_setup_is_finished_a_dictation_says_it_is_not_set_up() {
    let (url, request) = serve_once_capturing(POLISHED);
    let mut new_install = post_process_settings(&url);
    new_install.post_process_setup.finished = false;
    new_install.post_process_models.clear();
    new_install.post_process_api_keys.clear();
    assert_eq!(
        run_post_process(&new_install, "hello"),
        failed(&new_install, FailureReason::NotSetUp)
    );
    let mut no_key = post_process_settings(&url);
    no_key.post_process_setup.finished = false;
    no_key.post_process_api_keys.clear();
    assert_eq!(
        run_post_process(&no_key, "hello"),
        failed(&no_key, FailureReason::NotSetUp)
    );
    assert!(
        request.recv_timeout(Duration::from_millis(300)).is_err(),
        "nothing left the computer"
    );
    // Set up by hand before the setup existed: it post-processes.
    let mut by_hand = post_process_settings(&serve_once(POLISHED));
    by_hand.post_process_setup.finished = false;
    assert_eq!(run_post_process(&by_hand, "hello").text(), Some("polished"));
}

/// Review of 2026-11-27, M2: ChatGPT's plan without its sign-in (signed
/// out, say) asks to sign in again, not for an API key.
#[test]
fn the_plan_without_its_sign_in_names_the_missing_sign_in() {
    let (url, request) = serve_once_capturing(POLISHED);
    let mut settings = post_process_settings(&url);
    settings.post_process_provider_id = "chatgpt".to_string();
    settings
        .post_process_models
        .insert("chatgpt".to_string(), "gpt-6.2-sol".to_string());
    settings.chatgpt_signed_in = false;
    assert!(settings.active_post_process_provider().is_some());
    assert_eq!(
        run_post_process(&settings, "hello"),
        failed(&settings, FailureReason::NoSignIn)
    );
    assert!(
        request.recv_timeout(Duration::from_millis(300)).is_err(),
        "nothing left the computer"
    );
}

/// Without the setup no context is gathered either, and the text goes
/// out as it was heard, without the spoken instruction.
#[test]
fn without_the_setup_the_text_goes_out_as_heard() {
    let mut settings = post_process_settings(NOWHERE);
    settings.post_process_provider_id = "gone".to_string();
    let (processed, asked) = process_with_instruction(
        &settings,
        "hello",
        Some("translate it into Polish"),
        true,
        Some(marker_block()),
    );
    assert_eq!(processed.final_text, "hello");
    assert_eq!(processed.post_processed_text, None);
    assert_eq!(
        processed.post_process_failure,
        Some(PostProcessFailure::new(
            &settings,
            FailureReason::NoProvider
        ))
    );
    assert!(asked.is_empty(), "no context gathered: {asked:?}");
    assert!(processed.context_entry_ids.is_empty());

    let mut no_key = post_process_settings(NOWHERE);
    no_key.post_process_api_keys.clear();
    let (processed, asked) = process_with(&no_key, "hello", true, Some(marker_block()));
    assert_eq!(processed.final_text, "hello");
    assert_eq!(
        processed.post_process_failure.map(|failure| failure.reason),
        Some(FailureReason::NoApiKey)
    );
    assert!(asked.is_empty(), "no context gathered: {asked:?}");
}

#[test]
fn a_provider_that_can_t_be_reached_or_answers_an_error_is_the_reason() {
    let settings = post_process_settings(NOWHERE);
    assert_eq!(
        run_post_process(&settings, "hello"),
        failed(&settings, FailureReason::Unreachable)
    );

    let settings = post_process_settings(&serve_once_with("503 Service Unavailable", "overloaded"));
    assert_eq!(
        run_post_process(&settings, "hello"),
        failed(&settings, FailureReason::Status(503))
    );
}

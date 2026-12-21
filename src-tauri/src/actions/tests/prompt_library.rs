use super::*;

#[test]
fn the_active_prompts_go_in_one_request_in_the_profiles_order() {
    let (url, request) = serve_once_capturing(POLISHED);
    let settings = settings_with_library(&url, &LIBRARY, &[("b", true), ("c", false), ("a", true)]);
    let messages = messages_of(&settings, request);
    let (_, _, one_message) = form_of(&settings, "hello", None, None);
    assert_eq!(messages, vec![message("user", &one_message)]);
    // A section each, in the profile's order; the inactive one stays out.
    let content = &messages[0].1;
    assert_in_order(
        content,
        &[
            "name=\"instructions\"",
            "Add paragraphs.",
            "name=\"instructions\"",
            "Clean it up.",
            "name=\"text\"",
        ],
    );
    assert_eq!(content.matches("name=\"instructions\"").count(), 2);
    assert!(!content.contains("Make an email of it."), "{content}");
}

#[test]
fn one_active_prompt_is_one_section() {
    let (url, request) = serve_once_capturing(POLISHED);
    let settings =
        settings_with_library(&url, &LIBRARY, &[("a", false), ("c", true), ("b", false)]);
    let messages = messages_of(&settings, request);
    let (_, _, one_message) = form_of(&settings, "hello", None, None);
    assert_eq!(messages, vec![message("user", &one_message)]);
    let content = &messages[0].1;
    assert_eq!(content.matches("name=\"instructions\"").count(), 1);
    assert!(
        content.contains("<data>\nMake an email of it.\n</data>"),
        "{content}"
    );
}

#[test]
fn an_active_prompt_with_output_runs_alone_as_before() {
    let (url, request) = serve_once_capturing(POLISHED);
    let mut library = LIBRARY.to_vec();
    library.push(("old", "Old", "Fix this: ${output}"));
    let settings =
        settings_with_library(&url, &library, &[("a", true), ("old", true), ("b", true)]);
    assert_eq!(
        messages_of(&settings, request),
        vec![message("user", "Fix this: hello")]
    );
}

#[test]
fn without_an_active_prompt_post_processing_fails() {
    let mut settings = settings_with_library(
        "http://127.0.0.1:1",
        &LIBRARY,
        &[("a", false), ("b", false), ("c", false)],
    );
    // Handy's selected prompt no longer counts.
    settings.post_process_selected_prompt_id = Some("a".to_string());
    assert_eq!(
        run_post_process(&settings, "hello"),
        failed(&settings, FailureReason::NoPrompt)
    );
}

#[test]
fn blank_instructions_are_not_post_processed() {
    let settings = settings_with_prompt("http://127.0.0.1:1", " \n ", false);
    assert_eq!(
        run_post_process(&settings, "hello"),
        failed(&settings, FailureReason::NoPrompt)
    );
}

#[test]
fn blank_speech_is_skipped_but_missing_setup_failed() {
    let settings = post_process_settings("http://127.0.0.1:1");
    assert_eq!(
        run_post_process(&settings, "  "),
        PostProcessOutcome::Skipped
    );

    let mut settings = post_process_settings("http://127.0.0.1:1");
    settings.post_process_models.clear();
    assert_eq!(
        run_post_process(&settings, "hello"),
        failed(&settings, FailureReason::NoModel)
    );

    // DanyWhere: the provider chosen is gone.
    let mut settings = post_process_settings("http://127.0.0.1:1");
    settings.post_process_provider_id = "gone".to_string();
    assert_eq!(
        run_post_process(&settings, "hello"),
        failed(&settings, FailureReason::NoProvider)
    );
}

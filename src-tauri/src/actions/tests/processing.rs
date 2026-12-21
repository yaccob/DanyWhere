use super::*;

/// DanyWhere (user, 2026-12-04, pilot question 1, a): the local model
/// gets the factory prompt in the dictation's language where it did
/// better with it; the request's instructions are that text. No local
/// server runs in the tests, so the request itself fails here.
#[test]
fn the_local_model_gets_the_factory_prompt_in_the_dictations_language() {
    let spanish = danywhere_core::factory_prompts::in_language("es").expect("Spanish");
    let (_, asked) = process_in_language(
        &local_model_settings("gemma-4-12b"),
        "bueno, o sea, mañana a las diez",
        None,
        true,
        Some("es"),
        None,
    );
    assert_eq!(asked, [spanish.to_string()]);
    // 12B did as well with the English text in German.
    let (_, asked) = process_in_language(
        &local_model_settings("gemma-4-12b"),
        "also morgen um zehn",
        None,
        true,
        Some("de"),
        None,
    );
    assert_eq!(asked, [IMPROVE_TRANSCRIPTIONS.to_string()]);
    // A language the speech recognition didn't name: English.
    let (_, asked) = process_in_language(
        &local_model_settings("gemma-4-12b"),
        "bueno, o sea, mañana",
        None,
        true,
        None,
        None,
    );
    assert_eq!(asked, [IMPROVE_TRANSCRIPTIONS.to_string()]);
}

/// A cloud provider gets the English factory prompt in any language,
/// and History's step keeps the text that went out.
#[test]
fn a_cloud_provider_gets_the_english_factory_prompt() {
    let url = serve_once(r#"{"choices":[{"message":{"content":"Mañana a las diez."}}]}"#);
    let settings = post_process_settings(&url);
    assert_eq!(
        danywhere_core::prompt_library::requested(&settings)[0].prompt,
        IMPROVE_TRANSCRIPTIONS
    );
    let (processed, asked) = process_in_language(
        &settings,
        "bueno, o sea, mañana a las diez",
        None,
        true,
        Some("es"),
        None,
    );
    assert_eq!(asked, [IMPROVE_TRANSCRIPTIONS.to_string()]);
    assert_eq!(
        processed
            .post_process_details
            .prompts
            .iter()
            .map(|prompt| prompt.text.as_str())
            .collect::<Vec<_>>(),
        [IMPROVE_TRANSCRIPTIONS]
    );
}

#[test]
fn without_post_processing_the_transcript_goes_out_as_it_is() {
    let settings = post_process_settings(NOWHERE);
    let (processed, asked) = process_with(&settings, "hello", false, Some(marker_block()));
    assert_eq!(processed.final_text, "hello");
    assert_eq!(processed.post_processed_text, None);
    assert_eq!(processed.post_process_failure, None);
    assert!(processed.context_entry_ids.is_empty());
    assert!(asked.is_empty(), "no context without post-processing");
}

#[test]
fn post_processing_runs_with_the_settings_it_is_given() {
    let url = serve_once(r#"{"choices":[{"message":{"content":"polished"}}]}"#);
    let settings = post_process_settings(&url);
    let (processed, asked) = process_with(&settings, "hello", true, Some(marker_block()));
    assert_eq!(processed.final_text, "polished");
    assert_eq!(processed.post_processed_text.as_deref(), Some("polished"));
    assert_eq!(processed.post_process_failure, None);
    let instructions = danywhere_core::prompt_library::request_instructions(
        &danywhere_core::prompt_library::requested(&settings),
    );
    assert_eq!(
        processed.post_process_prompt.as_deref(),
        Some(instructions.as_str())
    );
    // The context was built for these instructions, and went out with
    // the request.
    assert_eq!(asked, vec![instructions]);
    assert_eq!(processed.context_entry_ids, vec![1]);
}

#[test]
fn blank_speech_is_not_post_processed_and_asks_for_no_context() {
    let settings = post_process_settings(NOWHERE);
    let (processed, asked) = process_with(&settings, "  ", true, Some(marker_block()));
    assert_eq!(processed.final_text, "  ");
    assert_eq!(processed.post_process_failure, None);
    assert!(processed.context_entry_ids.is_empty());
    assert!(asked.is_empty());
}

#[test]
fn a_failed_post_processing_keeps_the_transcript_but_its_context_went_out() {
    let url = serve_once(r#"{"choices":[]}"#);
    let (processed, asked) = process_with(
        &post_process_settings(&url),
        "hello",
        true,
        Some(marker_block()),
    );
    assert_eq!(processed.final_text, "hello");
    assert_eq!(processed.post_processed_text, None);
    assert_eq!(
        processed.post_process_failure,
        Some(PostProcessFailure::new(
            &post_process_settings(&url),
            FailureReason::EmptyReply
        ))
    );
    assert_eq!(asked.len(), 1);
    assert_eq!(processed.context_entry_ids, vec![1]);
}

/// DanyWhere: a reply that's blank once cleaned is no better than none,
/// and is named as such.
#[test]
fn a_blank_reply_is_an_empty_reply() {
    let url = serve_once(r#"{"choices":[{"message":{"content":"  \u200b "}}]}"#);
    let settings = post_process_settings(&url);
    let (processed, _) = process_with(&settings, "hello", true, None);
    assert_eq!(processed.final_text, "hello");
    assert_eq!(
        processed.post_process_failure,
        Some(PostProcessFailure::new(
            &settings,
            FailureReason::EmptyReply
        ))
    );
}

// DanyWhere (user, 2026-11-30): an answer that is no text
// (`reply_check`) fails the post-processing, as the free models gave it
// in the measurement of 2026-11-29.

#[test]
fn an_answer_that_is_no_text_keeps_the_transcript_and_says_why() {
    let url = serve_once(r#"{"choices":[{"message":{"content":"naepsa"}}]}"#);
    let settings = post_process_settings(&url);
    let (processed, _) = process_with(
        &settings,
        "ja Donnerstag passt mir",
        true,
        Some(marker_block()),
    );
    assert_eq!(processed.final_text, "ja Donnerstag passt mir");
    assert_eq!(processed.post_processed_text, None);
    assert_eq!(processed.post_process_prompt, None);
    assert_eq!(
        processed.post_process_failure,
        Some(PostProcessFailure::new(
            &settings,
            FailureReason::ImplausibleReply
        ))
    );
    // The request was made: its context went out.
    assert_eq!(processed.context_entry_ids, vec![1]);
}

#[test]
fn the_answer_format_as_text_is_unwrapped_before_it_goes_out() {
    // In one message, and inside the structured answer's entry.
    for (settings, body) in [
        (
            post_process_settings as fn(&str) -> AppSettings,
            r#"{"choices":[{"message":{"content":"{\"transcription\": \"Ja, Donnerstag passt mir.\"}"}}]}"#,
        ),
        (
            structured_settings,
            r#"{"choices":[{"message":{"content":"{\"parts\": [\"{\\\"transcription\\\": \\\"Ja, Donnerstag passt mir.\\\"}\"]}"}}]}"#,
        ),
    ] {
        let url = serve_once(body);
        let (processed, _) = process_with(&settings(&url), "ja Donnerstag passt mir", true, None);
        assert_eq!(processed.post_process_failure, None, "{body}");
        assert_eq!(processed.final_text, "Ja, Donnerstag passt mir.", "{body}");
        assert_eq!(
            processed.post_processed_text.as_deref(),
            Some("Ja, Donnerstag passt mir.")
        );
    }
}

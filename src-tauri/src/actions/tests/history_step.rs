use super::*;

// DanyWhere (user, 2026-11-29): History's ✨ step keeps every prompt with
// its text as sent, the provider, its model and the instruction.
#[test]
fn history_gets_what_made_the_post_processing() {
    let url = serve_once(POLISHED);
    let settings = post_process_settings(&url);
    let (processed, _) = process_with_instruction(
        &settings,
        "hello",
        Some(" übersetze das ins Polnische "),
        true,
        None,
    );
    assert_eq!(processed.final_text, "polished");
    let details = processed.post_process_details;
    let expected: Vec<danywhere_core::history_versions::StepPrompt> =
        danywhere_core::prompt_library::requested(&settings)
            .iter()
            .map(|prompt| danywhere_core::history_versions::StepPrompt {
                name: prompt.name.clone(),
                text: prompt.prompt.clone(),
            })
            .collect();
    assert!(!expected.is_empty());
    assert_eq!(details.prompts, expected);
    assert_eq!(
        details.provider.as_deref(),
        Some(settings.post_process_provider_id.as_str())
    );
    assert_eq!(details.model.as_deref(), Some("model"));
    assert_eq!(details.instruction.as_deref(), Some(SAID));
    // The caller adds the profile.
    assert_eq!(details.profile, None);
}

#[test]
fn history_gets_the_structured_request_word_for_word() {
    let (url, request) = serve_once_capturing(POLISHED_STRUCTURED);
    let settings = example_settings(&url, true);
    let (processed, _) = process_with_instruction(
        &settings,
        "hallo Marek",
        Some(SAID),
        true,
        Some(earlier_block()),
    );
    assert_eq!(processed.final_text, "polished");
    let sent = processed.post_process_details.request.expect("the request");
    // As the fixed form builds it, with the earlier entry it carried.
    let (system, user, _) = form_of(&settings, "hallo Marek", Some(SAID), Some(&earlier_block()));
    assert_eq!(
        sent,
        SentRequest {
            system: Some(system),
            user,
            context_entry_ids: vec![1],
        }
    );
    let system = sent.system.as_deref().unwrap_or_default();
    assert_in_order(
        system,
        &[
            "You process a text that is inserted into another program.",
            "name=\"instructions\"",
            "name=\"instructions\"",
            "name=\"known_terms\"",
            "Mareck",
            "name=\"earlier_dictations\"",
            "Gestern schrieb Marek.",
            "name=\"spoken_instruction\"",
            SAID,
        ],
    );
    assert_in_order(
        &sent.user,
        &[
            "name=\"text\"",
            "hallo Marek",
            "name=\"spoken_instruction\"",
            SAID,
        ],
    );
    // And as it went out.
    assert_eq!(
        messages_in(&request.recv_timeout(Duration::from_secs(5)).unwrap()),
        vec![message("system", system), message("user", &sent.user)]
    );
}

#[test]
fn after_a_refused_schema_history_gets_the_single_message_that_made_the_text() {
    let (url, bodies) = serve_in_turn(vec![
        ("400 Bad Request", SCHEMA_REFUSED),
        ("200 OK", POLISHED),
    ]);
    let settings = example_settings(&url, true);
    let (processed, _) = process_with_instruction(
        &settings,
        "hallo Marek",
        Some(SAID),
        true,
        Some(earlier_block()),
    );
    assert_eq!(processed.final_text, "polished");
    let sent = processed.post_process_details.request.expect("the request");
    let (_, _, one_message) = form_of(&settings, "hallo Marek", Some(SAID), Some(&earlier_block()));
    assert_eq!(
        sent,
        SentRequest {
            system: None,
            user: one_message,
            context_entry_ids: vec![1],
        }
    );
    // Without the sentence on entries: the answer is the text itself.
    assert!(!sent.user.contains("entry"), "{}", sent.user);
    // Not the structured request that failed: the second one went out
    // as recorded.
    let first = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(first.get("response_format").is_some(), "{first}");
    let second = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        second["messages"],
        serde_json::json!([{ "role": "user", "content": sent.user }])
    );
}

#[test]
fn without_context_the_request_names_no_earlier_entry() {
    let (url, request) = serve_once_capturing(POLISHED);
    let (processed, _) = process_with(&post_process_settings(&url), "hello", true, None);
    let sent = processed.post_process_details.request.expect("the request");
    assert_eq!(sent.system, None);
    assert!(sent.context_entry_ids.is_empty());
    assert_eq!(
        messages_in(&request.recv_timeout(Duration::from_secs(5)).unwrap()),
        vec![message("user", &sent.user)]
    );
    assert!(
        sent.user
            .contains("<part number=\"1\" kind=\"spoken\">\nhello\n</part>"),
        "{}",
        sent.user
    );
    assert!(!sent.user.contains("earlier_dictations"), "{}", sent.user);
}

#[test]
fn without_a_post_processed_text_history_gets_nothing_of_it() {
    let settings = post_process_settings(NOWHERE);
    let (processed, _) = process_with_instruction(&settings, "hello", Some(SAID), true, None);
    assert!(processed.post_process_failure.is_some());
    assert_eq!(
        processed.post_process_details,
        danywhere_core::history_versions::AiStepDetails::default()
    );
    let (processed, _) = process_with_instruction(&settings, "hello", None, false, None);
    assert_eq!(
        processed.post_process_details,
        danywhere_core::history_versions::AiStepDetails::default()
    );
}

#[test]
fn without_a_spoken_instruction_history_keeps_the_prompts_as_before() {
    let url = serve_once(POLISHED);
    let settings = post_process_settings(&url);
    let (processed, _) = process_with_instruction(&settings, "hello", Some("  "), true, None);
    let instructions = danywhere_core::prompt_library::request_instructions(
        &danywhere_core::prompt_library::requested(&settings),
    );
    assert_eq!(processed.post_process_prompt, Some(instructions));
}

#[test]
fn an_empty_dictation_with_a_spoken_instruction_is_written_with_its_context() {
    let (url, request) = serve_once_capturing(POLISHED);
    let settings = post_process_settings(&url);
    let (processed, asked) = process_with_instruction(
        &settings,
        "",
        Some("schreib eine höfliche Absage"),
        true,
        Some(earlier_block()),
    );
    assert_eq!(processed.final_text, "polished");
    assert_eq!(processed.post_process_failure, None);
    assert_eq!(asked.len(), 1);
    assert_eq!(processed.context_entry_ids, vec![1]);
    let request = request.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(request.contains("Gestern schrieb Marek."), "{request}");
    assert!(
        request.contains("Carry out this command on its own."),
        "{request}"
    );
}

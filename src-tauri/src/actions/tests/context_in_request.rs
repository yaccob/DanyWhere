use super::*;

#[test]
fn the_word_lists_go_to_post_processing_as_known_terms_before_the_context() {
    let (url, request) = serve_once_capturing(
        r#"{"choices":[{"message":{"content":"{\"parts\":[\"polished\"]}"}}]}"#,
    );
    let mut settings = post_process_settings(&url);
    for provider in settings.post_process_providers.iter_mut() {
        provider.supports_structured_output = true;
    }
    // "Beth Lee" sounds nearly like "BeThLi", nothing like "Mareck": only
    // that term goes along (`known_terms_choice`).
    settings.custom_words = vec!["BeThLi".to_string(), "Mareck".to_string()];
    let outcome = danywhere_core::runtime::block_on(post_process_transcription(
        &settings,
        "hello beth lee",
        None,
        Some(&earlier_block()),
    ))
    .outcome;
    assert_eq!(outcome.text(), Some("polished"));
    let request = request.recv_timeout(Duration::from_secs(5)).unwrap();
    let body = &request[request.find("\r\n\r\n").unwrap() + 4..];
    let json: serde_json::Value = serde_json::from_str(body).unwrap();
    let system = json["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "system")
        .expect("a system message")["content"]
        .as_str()
        .unwrap()
        .to_string();
    let terms = system.find("name=\"known_terms\"").expect("known terms");
    let term = system.find("BeThLi").expect("the term");
    let context = system
        .find("name=\"earlier_dictations\"")
        .expect("the earlier dictations");
    assert!(terms < term && term < context, "{system}");
    assert!(!system.contains("Mareck"), "{system}");
}

// The fixed form builds the earlier dictations' section itself: the old
// form's texts of a block (`system`, `legacy`) never go out.
#[test]
fn the_earlier_dictations_go_in_one_message_without_the_old_block() {
    let (url, request) =
        serve_once_capturing(r#"{"choices":[{"message":{"content":"polished"}}]}"#);
    let settings = post_process_settings(&url);
    let block = danywhere_core::dictation_context::ContextBlock {
        earlier: vec!["Gestern schrieb Marek.".to_string()],
        ..marker_block()
    };
    let outcome = danywhere_core::runtime::block_on(post_process_transcription(
        &settings,
        "hello",
        None,
        Some(&block),
    ))
    .outcome;
    assert_eq!(outcome.text(), Some("polished"));
    let request = request.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(request.contains("Gestern schrieb Marek."), "{request}");
    assert!(!request.contains("LEGACY-MARKER"), "{request}");
    assert!(!request.contains("SYSTEM-MARKER"), "{request}");
}

#[test]
fn the_earlier_dictations_go_into_the_system_prompt() {
    let (url, request) = serve_once_capturing(
        r#"{"choices":[{"message":{"content":"{\"parts\":[\"polished\"]}"}}]}"#,
    );
    let mut settings = post_process_settings(&url);
    for provider in settings.post_process_providers.iter_mut() {
        provider.supports_structured_output = true;
    }
    let outcome = danywhere_core::runtime::block_on(post_process_transcription(
        &settings,
        "hello",
        None,
        Some(&earlier_block()),
    ))
    .outcome;
    assert_eq!(outcome.text(), Some("polished"));
    let request = request.recv_timeout(Duration::from_secs(5)).unwrap();
    let body = &request[request.find("\r\n\r\n").unwrap() + 4..];
    let json: serde_json::Value = serde_json::from_str(body).unwrap();
    let messages = json["messages"].as_array().unwrap();
    let system = messages[0]["content"].as_str().unwrap();
    assert_eq!(messages[0]["role"], "system");
    assert!(system.contains("Gestern schrieb Marek."), "{system}");
    let user = messages[1]["content"].as_str().unwrap();
    // The text alone, as a spoken part in its section.
    assert!(!user.contains("Gestern"), "{user}");
    assert!(
        user.contains("<part number=\"1\" kind=\"spoken\">\nhello\n</part>"),
        "{user}"
    );
}

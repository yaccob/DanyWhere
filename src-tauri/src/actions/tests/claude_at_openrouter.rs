use super::*;

#[test]
fn claude_at_openrouter_is_asked_in_one_message_as_at_anthropic() {
    for model in [
        "anthropic/claude-haiku-5.5",
        "anthropic/claude-haiku-5.5:beta",
        "anthropic/claude-sonnet-4.5:thinking",
    ] {
        let body = openrouter_body(|url| openrouter_settings(url, model), POLISHED);
        assert_eq!(
            body,
            serde_json::json!({
                "model": model,
                "messages": the_one_message(),
                "stream": false,
            }),
            "{model}"
        );
    }
}

#[test]
fn another_model_at_openrouter_is_asked_with_the_schema_and_without_thinking() {
    let model = "openai/gpt-5-mini";
    let body = openrouter_body(|url| openrouter_settings(url, model), POLISHED_STRUCTURED);
    let messages = fixed_messages("Fix the grammar.", true, "hello", None, None);
    let schema = danywhere_core::llm_request::answer_schema(
        1,
        false,
        danywhere_core::llm_request::counts_at("openrouter"),
    );
    assert_eq!(
        body,
        serde_json::json!({
            "model": model,
            "messages": [
                {"role": "system", "content": messages[0].1},
                {"role": "user", "content": messages[1].1},
            ],
            "stream": false,
            "response_format": {"type": "json_schema", "json_schema": {
                "name": "transcription_output", "strict": true, "schema": schema
            }},
            "reasoning": {"effort": "none", "exclude": true},
        })
    );
}

#[test]
fn an_effort_the_profile_chose_goes_out_with_claude_at_openrouter_as_before() {
    let model = "anthropic/claude-haiku-5.5";
    let body = openrouter_body(
        |url| {
            let mut settings = openrouter_settings(url, model);
            settings
                .post_process_efforts
                .insert("openrouter".to_string(), "high".to_string());
            settings
        },
        POLISHED,
    );
    assert_eq!(
        body,
        serde_json::json!({
            "model": model,
            "messages": the_one_message(),
            "stream": false,
            "reasoning": {"effort": "high", "exclude": true},
        })
    );
}

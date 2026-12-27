//! The providers' HTTP client: a post-processing request, a model list or a
//! warm-up, sent to a provider whose address, format, key and model are
//! already resolved. It speaks OpenAI's chat completions and Anthropic's
//! Messages. The app sends its requests through it, after it has put the
//! local model's helper in the provider's place, and so does the program
//! `danywhere-server`.
//!
//! ChatGPT's plan (the format `Responses`) is not asked from here: it needs
//! a sign-in that only the app holds ([`RESPONSES_NEEDS_THE_APP`]).
//!
//! - `body`: what a request and its answer look like on the wire
//! - `attempts`: which requests are tried in which order, and the one retry
//!   after a short rate limit
//! - `transport`: the clients every request shares, the headers, and what a
//!   failed request says without giving anything away

mod attempts;
mod body;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
mod transport;

pub use transport::{
    build_headers, over_connections, report_reqwest_error, sanitized_url_for_log, shared_client,
    DANYWHERE_SITE, DANYWHERE_USER_AGENT,
};

use attempts::{anthropic_attempts, post_until_accepted, reasoning_attempts};
use body::{
    response_format, AnthropicMessagesResponse, ChatCompletionRequest, ChatCompletionResponse,
    ChatMessage,
};
// DanyWhere: how the error of an error answer and of an answer cut off at
// the output limit begin; defined next to their reader,
// `post_process_failure::classify_llm_error`.
use danywhere_core::answer_limits;
use danywhere_core::post_process_effort::{endpoint_key, EffortMemory};
use danywhere_core::post_process_failure::{
    INCOMPLETE_PREFIX, STATUS_ERROR_PREFIX, TRUNCATED_ERROR_PREFIX,
};
use danywhere_core::settings::{PostProcessApiFormat, PostProcessProvider};
use log::debug;
use serde_json::Value;
use std::time::Duration;
use transport::{create_client, sanitized_url};

/// DanyWhere: what is asked of the endpoint about reasoning.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReasoningRequest {
    /// Without an effort, ask the endpoint to skip reasoning (Handy's
    /// `disable_reasoning`, for custom endpoints and OpenRouter, but not
    /// for Anthropic's models there: `claude_at_openrouter`).
    pub disable_by_default: bool,
    /// The effort chosen for the profile; `None` = the model's default.
    pub effort: Option<String>,
    /// DanyWhere: more fields for a chat completion request's body, from the
    /// provider's sign-in (OpenRouter's free models to fall back on, or its
    /// data policy with credit; `post_process_signin::openrouter_account`).
    pub extra_fields: serde_json::Map<String, Value>,
    /// DanyWhere: the longest answer, sent as `max_tokens`; `None` leaves it
    /// to the endpoint. Set for the model on this computer, whose answer
    /// grows with the dictation (`llm_timeouts::local_answer_limit`).
    pub answer_limit: Option<u64>,
    /// DanyWhere: the bytes of the text the answer has to hold, which the
    /// answer limit follows where the endpoint wants one named or has a
    /// default too small for a long dictation (`answer_limits`); 0 where it
    /// isn't known.
    pub answer_bytes: usize,
    /// DanyWhere: what the endpoints refused and their model lists said
    /// while the program runs (`post_process_effort::EffortMemory`): asked
    /// before a request and told what it refused. The app hands the one its
    /// settings carry, `danywhere-server` the one of its forwarder or model;
    /// a new one remembers nothing.
    pub effort_memory: EffortMemory,
}

/// DanyWhere: an answer, and whether it came without the chosen effort.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    pub content: Option<String>,
    /// An effort was chosen, but the endpoint refused it (in this request or
    /// an earlier one), so the answer came at the model's default.
    pub effort_ignored: bool,
}

/// DanyWhere: the error for a provider in the format `Responses` (ChatGPT's
/// plan). Its requests go out with the session of a sign-in, which only the
/// app holds, so this client sends none of them: no post-processing, no
/// model list and no warm-up. The app answers such a provider itself, before
/// it gets here.
pub const RESPONSES_NEEDS_THE_APP: &str =
    "ChatGPT's plan (the Responses format) is asked with the app's sign-in, which this client doesn't hold";

/// Send a chat completion request to an OpenAI-compatible API
/// Returns Ok(Some(content)) on success, Ok(None) if response has no content,
/// or Err on actual errors (HTTP, parsing, etc.)
/// DanyWhere: the content comes in a [`Completion`], which also says whether
/// the chosen effort was refused.
pub async fn send_chat_completion(
    provider: &PostProcessProvider,
    api_key: String,
    model: &str,
    prompt: String,
    reasoning: &ReasoningRequest,
) -> Result<Completion, String> {
    // DanyWhere: ChatGPT's plan is the app's to ask.
    if provider.api_format == PostProcessApiFormat::Responses {
        return Err(RESPONSES_NEEDS_THE_APP.to_string());
    }
    if provider.api_format == PostProcessApiFormat::Anthropic {
        return send_anthropic_message(provider, api_key, model, prompt, reasoning).await;
    }

    send_chat_completion_with_schema(provider, api_key, model, prompt, None, None, reasoning).await
}

/// Send a chat completion request with structured output support.
/// When json_schema is provided, uses structured outputs mode.
/// system_prompt is used as the system message when provided.
///
/// When disable_reasoning is set, the request carries the reasoning-disable
/// fields the endpoint is expected to understand. Not every OpenAI-compatible
/// endpoint accepts them (DeepSeek, Gemini's compat layer, and some OpenRouter
/// upstreams reject with 400), so a 400/422 answer to such a request triggers
/// one retry without the fields, and the rejection is remembered per
/// (base_url, model) so later requests skip the failing attempt entirely.
/// DanyWhere: `reasoning` holds Handy's `disable_reasoning` and the chosen
/// effort, which wins over it and is retried and remembered the same way.
pub async fn send_chat_completion_with_schema(
    provider: &PostProcessProvider,
    api_key: String,
    model: &str,
    user_content: String,
    system_prompt: Option<String>,
    json_schema: Option<Value>,
    reasoning: &ReasoningRequest,
) -> Result<Completion, String> {
    // DanyWhere: ChatGPT's plan is the app's to ask.
    if provider.api_format == PostProcessApiFormat::Responses {
        return Err(RESPONSES_NEEDS_THE_APP.to_string());
    }
    let base_url = provider.base_url.trim_end_matches('/');
    let url = format!("{}/chat/completions", base_url);

    debug!(
        "Sending chat completion request to: {}",
        sanitized_url_for_log(&url)
    );

    let client = create_client(provider, &api_key)?;

    // Build messages vector
    let mut messages = Vec::new();

    // Add system prompt if provided
    if let Some(system) = system_prompt {
        messages.push(ChatMessage {
            role: "system".to_string(),
            content: system,
        });
    }

    // Add user message
    messages.push(ChatMessage {
        role: "user".to_string(),
        content: user_content,
    });

    // Build response_format if schema is provided
    let response_format = json_schema.map(response_format);

    let extra = &reasoning.extra_fields;
    let answer_limit = reasoning.answer_limit;
    let known_limit = reasoning.effort_memory.answer_limit(provider, model);
    let (answer_bytes, with_effort) = (reasoning.answer_bytes, reasoning.effort.is_some());
    let mut plan = reasoning_attempts(provider, model, reasoning).map(|reasoning| {
        let grown = answer_limits::past_the_default(
            provider,
            answer_bytes,
            with_effort,
            reasoning.switches_thinking_off(),
        )
        .filter(|_| answer_limit.is_none())
        .map(|limit| limit.within(known_limit));
        ChatCompletionRequest {
            model: model.to_string(),
            messages: messages.clone(),
            stream: false,
            response_format: response_format.clone(),
            reasoning,
            max_tokens: answer_limit.or(grown.map(|limit| limit.tokens)),
            grown,
            extra: extra.clone(),
        }
    });

    let (response, used) = post_until_accepted(
        &reasoning.effort_memory,
        &endpoint_key(provider, model),
        &client,
        &url,
        &mut plan,
        "Chat completion",
    )
    .await?;
    let effort_ignored = plan.effort_ignored(used);
    let status = response.status();

    if !status.is_success() {
        let error_text = response
            .text()
            .await
            .unwrap_or_else(|e| report_reqwest_error("Failed to read API error response", &e));
        return Err(format!("{}{}: {}", STATUS_ERROR_PREFIX, status, error_text));
    }

    let completion: ChatCompletionResponse = response
        .json()
        .await
        .map_err(|e| report_reqwest_error("Failed to parse API response", &e))?;

    let Some(choice) = completion.choices.into_iter().next() else {
        return Ok(Completion {
            content: None,
            effort_ignored,
        });
    };

    // A response cut off at the provider's output limit is incomplete; pasting
    // it would silently drop the end of the dictation (or, for structured
    // output, paste unparseable JSON).
    if let Some(error) = choice.finish_reason.as_deref().and_then(ended_early) {
        return Err(error);
    }

    Ok(Completion {
        content: choice.message.content,
        effort_ignored,
    })
}

/// DanyWhere: the error of a chat completion whose `finish_reason` says that
/// the answer ended before its text was whole; `None` for every other, also
/// one no provider we know of names. Cut off at a limit: OpenAI and most
/// others (`length`), Mistral (`model_length`), Z.ai
/// (`model_context_window_exceeded`), endpoints that pass on the model's own
/// word (`max_tokens`). Stopped by a filter or a failure: OpenAI, OpenRouter
/// and Gemini (`content_filter`, at Gemini with the filter's name behind it),
/// Z.ai (`sensitive`, `network_error`), OpenRouter and Mistral (`error`),
/// DeepSeek (`insufficient_system_resource`, `aborted`).
fn ended_early(finish_reason: &str) -> Option<String> {
    let reason = finish_reason
        .split(':')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match reason.as_str() {
        "length" | "max_tokens" | "model_length" | "model_context_window_exceeded" => Some(
            format!("{TRUNCATED_ERROR_PREFIX} at the provider's output token limit"),
        ),
        "content_filter"
        | "sensitive"
        | "error"
        | "network_error"
        | "insufficient_system_resource"
        | "aborted" => Some(format!("{INCOMPLETE_PREFIX}{reason}")),
        _ => None,
    }
}

/// Send a single-prompt request to an Anthropic Messages API (`/messages`).
/// Used by every provider with the Anthropic format (the built-in Anthropic
/// provider and a custom provider set to it). None of them use structured
/// output, so no reasoning-disable fields are needed.
///
/// DanyWhere: without an effort, nothing about thinking is sent, as before:
/// the Claude 5 models then think adaptively at their default effort (and
/// rarely on a short dictation), the 4.x models don't think. With an effort,
/// `output_config.effort` goes along, adaptive thinking for the models that
/// need it asked for, and a larger `max_tokens`, since thinking counts
/// towards it. With or without, `max_tokens` grows with the text the answer
/// holds (`answer_limits::for_anthropic`); an endpoint that refuses them gets
/// the plain request again.
async fn send_anthropic_message(
    provider: &PostProcessProvider,
    api_key: String,
    model: &str,
    prompt: String,
    reasoning: &ReasoningRequest,
) -> Result<Completion, String> {
    let url = format!("{}/messages", provider.base_url.trim_end_matches('/'));
    let memory = &reasoning.effort_memory;
    let effort = reasoning.effort.as_deref();

    debug!(
        "Sending Anthropic Messages request to: {}",
        sanitized_url_for_log(&url)
    );

    let answer_bytes = reasoning.answer_bytes;
    let mut plan = anthropic_attempts(memory, provider, model, prompt, answer_bytes, effort);
    let client = create_client(provider, &api_key)?;
    let (response, used) = post_until_accepted(
        memory,
        &endpoint_key(provider, model),
        &client,
        &url,
        &mut plan,
        "Anthropic Messages",
    )
    .await?;
    let effort_ignored = plan.effort_ignored(used);
    let max_tokens = plan
        .attempts
        .get(used)
        .map_or(0, |(body, _)| body.max_tokens);
    let status = response.status();

    if !status.is_success() {
        let error_text = response
            .text()
            .await
            .unwrap_or_else(|e| report_reqwest_error("Failed to read API error response", &e));
        return Err(format!("{}{}: {}", STATUS_ERROR_PREFIX, status, error_text));
    }

    let message: AnthropicMessagesResponse = response
        .json()
        .await
        .map_err(|e| report_reqwest_error("Failed to parse API response", &e))?;

    // A response cut off at the token budget is incomplete; pasting it would
    // silently drop the end of the dictation.
    match message.stop_reason.as_deref() {
        Some("max_tokens") => {
            return Err(format!(
                "{} at the {} token limit",
                TRUNCATED_ERROR_PREFIX, max_tokens
            ));
        }
        // DanyWhere: the request and its answer filled the context window
        // (platform.claude.com, "Handling stop reasons": "Treat the response
        // as truncated").
        Some("model_context_window_exceeded") => {
            return Err(format!("{TRUNCATED_ERROR_PREFIX} at the context window"));
        }
        // DanyWhere: Claude's classifiers stopped the answer, or it paused, ran
        // into the server's time limit or didn't keep to a schema (the same
        // page); what is there of it is a piece.
        Some(
            reason @ ("refusal" | "pause_turn" | "schema_enforcement_failed" | "server_timeout"),
        ) => return Err(format!("{INCOMPLETE_PREFIX}{reason}")),
        _ => {}
    }

    Ok(Completion {
        content: message.into_text(),
        effort_ignored,
    })
}

/// Fetch available models from an OpenAI-compatible API
/// Returns a list of model IDs
/// DanyWhere: `time_limit` comes from the settings (Handy: a fixed 15 s);
/// what the list says about each model's effort goes into `effort_memory`.
pub async fn fetch_models(
    provider: &PostProcessProvider,
    api_key: String,
    time_limit: Duration,
    effort_memory: &EffortMemory,
) -> Result<Vec<String>, String> {
    // DanyWhere: ChatGPT's plan is the app's to ask.
    if provider.api_format == PostProcessApiFormat::Responses {
        return Err(RESPONSES_NEEDS_THE_APP.to_string());
    }
    let base_url = provider.base_url.trim_end_matches('/');
    let url = format!("{}/models", base_url);

    debug!("Fetching models from: {}", sanitized_url_for_log(&url));

    let client = create_client(provider, &api_key)?;

    let response = client
        .get(&url)
        .timeout(time_limit)
        .send()
        .await
        .map_err(|e| report_reqwest_error("Failed to fetch models", &e))?;

    let status = response.status();
    debug!(
        "Model list response received with status {} over {:?} from {}",
        status,
        response.version(),
        sanitized_url(response.url())
    );
    if !status.is_success() {
        let error_text = response
            .text()
            .await
            .unwrap_or_else(|e| report_reqwest_error("Failed to read model list error", &e));
        return Err(format!(
            "Model list request failed ({}): {}",
            status, error_text
        ));
    }

    let parsed: serde_json::Value = response
        .json()
        .await
        .map_err(|e| report_reqwest_error("Failed to parse model list response", &e))?;

    // DanyWhere: what the list says about each model's effort.
    danywhere_core::post_process_effort::remember_listing(effort_memory, provider, &parsed);

    let mut models = Vec::new();

    // Handle OpenAI format: { data: [ { id: "..." }, ... ] }
    if let Some(data) = parsed.get("data").and_then(|d| d.as_array()) {
        for entry in data {
            if let Some(id) = entry.get("id").and_then(|i| i.as_str()) {
                models.push(id.to_string());
            } else if let Some(name) = entry.get("name").and_then(|n| n.as_str()) {
                models.push(name.to_string());
            }
        }
    }
    // Handle array format: [ "model1", "model2", ... ]
    else if let Some(array) = parsed.as_array() {
        for entry in array {
            if let Some(model) = entry.as_str() {
                models.push(model.to_string());
            }
        }
    }

    Ok(models)
}

/// DanyWhere: asks `provider` for a one-token answer from `model`, so that a
/// server on this computer loads the model (`model_warmup`). The answer
/// itself is thrown away; only whether the server took the request counts.
pub async fn send_warmup(
    provider: &PostProcessProvider,
    api_key: &str,
    model: &str,
    system: Option<&str>,
    time_limit: Duration,
) -> Result<(), String> {
    send_warmup_with_schema(provider, api_key, model, system, None, time_limit).await
}

/// DanyWhere: [`send_warmup`] that asks for the answer in `json_schema`, as
/// the structured request after the recording will (`response_format`, in
/// the OpenAI format only). Sharplight writes the schema into the system
/// prompt, so without it the warm-up's prompt isn't the start of the
/// request's and its cache misses; llama-server only constrains the one
/// token it answers.
pub async fn send_warmup_with_schema(
    provider: &PostProcessProvider,
    api_key: &str,
    model: &str,
    system: Option<&str>,
    json_schema: Option<&Value>,
    time_limit: Duration,
) -> Result<(), String> {
    // DanyWhere: ChatGPT's plan is the app's to ask.
    if provider.api_format == PostProcessApiFormat::Responses {
        return Err(RESPONSES_NEEDS_THE_APP.to_string());
    }
    let base_url = provider.base_url.trim_end_matches('/');
    let url = if provider.api_format == PostProcessApiFormat::Anthropic {
        format!("{}/messages", base_url)
    } else {
        format!("{}/chat/completions", base_url)
    };
    // The same body suits both formats: one short message, one token back.
    // DanyWhere: with the start of the system prompt (`model_warmup`), so a
    // server that keeps its prompt cache reads it now, not after the
    // recording; Anthropic's format takes it as its own field.
    let mut body = match system {
        Some(system) if provider.api_format == PostProcessApiFormat::Anthropic => {
            serde_json::json!({
                "model": model,
                "max_tokens": 1,
                "system": system,
                "messages": [{ "role": "user", "content": "Hi" }],
            })
        }
        Some(system) => serde_json::json!({
            "model": model,
            "max_tokens": 1,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": "Hi" },
            ],
        }),
        None => serde_json::json!({
            "model": model,
            "max_tokens": 1,
            "messages": [{ "role": "user", "content": "Hi" }],
        }),
    };
    if let (Some(schema), PostProcessApiFormat::OpenAi) = (json_schema, &provider.api_format) {
        body["response_format"] = serde_json::to_value(response_format(schema.clone()))
            .map_err(|error| format!("Warm-up request failed: {error}"))?;
    }
    let client = create_client(provider, api_key)?;
    let response = client
        .post(&url)
        .json(&body)
        .timeout(time_limit)
        .send()
        .await
        .map_err(|e| report_reqwest_error("Warm-up request failed", &e))?;
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    let error_text = response
        .text()
        .await
        .unwrap_or_else(|e| report_reqwest_error("Failed to read warm-up error", &e));
    let error_text: String = error_text.chars().take(300).collect();
    Err(format!(
        "Warm-up request failed ({}): {}",
        status, error_text
    ))
}

#[cfg(test)]
mod tests {
    use super::testing::{anthropic_format_provider, effort, provider, serve_one_response};
    use super::*;
    use danywhere_core::llm_test_server::{http_server, http_server_calling, Reply};
    use danywhere_core::post_process_effort::rejected_efforts;
    use std::sync::Mutex;

    #[tokio::test]
    async fn the_model_list_request_gives_up_at_the_given_time_limit() {
        // Keeps the connection open without a reply, far past the limit.
        let (url, _requests) = http_server(vec![Reply::silent_for(Duration::from_secs(30))]);
        let provider = provider("custom", &url);

        let started = std::time::Instant::now();
        let result = tokio::time::timeout(
            // Far past the 1 s given, so a busy machine still makes it, and
            // short of Handy's fixed 15 s, which would run past it.
            Duration::from_secs(12),
            fetch_models(
                &provider,
                String::new(),
                Duration::from_secs(1),
                &EffortMemory::new(),
            ),
        )
        .await;
        let elapsed = started.elapsed();

        assert!(
            matches!(result, Ok(Err(_))),
            "the request must fail after the 1 s it was given, got {result:?}"
        );
        // Not before the limit: the request failed because its time ran out,
        // not for another reason.
        assert!(
            elapsed >= Duration::from_millis(900),
            "gave up after {elapsed:?}"
        );
    }

    #[tokio::test]
    async fn anthropic_format_parses_messages_response() {
        let base_url = serve_one_response(
            "200 OK",
            r#"{"type":"message","role":"assistant","content":[{"type":"text","text":"Cleaned text"}]}"#,
        )
        .await;
        let result = send_chat_completion(
            &anthropic_format_provider(&base_url),
            "key".to_string(),
            "claude-haiku",
            "raw text".to_string(),
            &ReasoningRequest {
                disable_by_default: true,
                effort: None,
                ..Default::default()
            },
        )
        .await;
        assert_eq!(
            result,
            Ok(Completion {
                content: Some("Cleaned text".to_string()),
                effort_ignored: false,
            })
        );
    }

    #[tokio::test]
    async fn chat_completion_rejects_truncated_response() {
        let base_url = serve_one_response(
            "200 OK",
            r#"{"choices":[{"message":{"content":"Cut off"},"finish_reason":"length"}]}"#,
        )
        .await;
        let result = send_chat_completion(
            &provider("custom", &base_url),
            "key".to_string(),
            "test-model",
            "raw text".to_string(),
            &ReasoningRequest::default(),
        )
        .await;
        assert!(result.unwrap_err().contains("truncated"));
    }

    /// What a provider says of an answer that ended before its text was
    /// whole: Mistral (`model_length`, `error`), DeepSeek
    /// (`insufficient_system_resource`, `aborted`), Z.ai (`sensitive`,
    /// `model_context_window_exceeded`, `network_error`), OpenAI, OpenRouter
    /// and Gemini (`content_filter`, `error`), Anthropic (`refusal`,
    /// `pause_turn`, `schema_enforcement_failed`, `server_timeout`).
    #[tokio::test]
    async fn an_answer_that_ended_early_never_counts_as_the_text() {
        let chat = |reason: &str| {
            format!(
                r#"{{"choices":[{{"message":{{"content":"Cut off"}},"finish_reason":"{reason}"}}]}}"#
            )
        };
        let mut taken = Vec::new();
        for reason in [
            "length",
            "max_tokens",
            "MAX_TOKENS",
            "model_length",
            "model_context_window_exceeded",
            "content_filter",
            "content_filter: SAFETY",
            "sensitive",
            "error",
            "network_error",
            "insufficient_system_resource",
            "aborted",
        ] {
            let base_url = serve_one_response("200 OK", &chat(reason)).await;
            let reply = send_chat_completion(
                &provider("custom", &base_url),
                "key".to_string(),
                "test-model",
                "raw text".to_string(),
                &ReasoningRequest::default(),
            )
            .await;
            if reply.is_ok() {
                taken.push(reason);
            }
        }
        for reason in [
            "refusal",
            "pause_turn",
            "schema_enforcement_failed",
            "server_timeout",
        ] {
            let message = format!(
                r#"{{"type":"message","stop_reason":"{reason}","content":[{{"type":"text","text":"Cut off"}}]}}"#
            );
            let base_url = serve_one_response("200 OK", &message).await;
            let reply = send_chat_completion(
                &anthropic_format_provider(&base_url),
                "key".to_string(),
                "claude-haiku",
                "raw text".to_string(),
                &ReasoningRequest::default(),
            )
            .await;
            if reply.is_ok() {
                taken.push(reason);
            }
        }
        assert_eq!(taken, Vec::<&str>::new());
    }

    /// Whatever else a provider calls the end of a whole answer, the text
    /// goes in.
    #[tokio::test]
    async fn a_whole_answer_counts_whatever_its_end_is_called() {
        for reason in [
            r#""stop""#,
            r#""STOP""#,
            r#""eos""#,
            r#""end_turn""#,
            r#""stop_sequence""#,
            r#""""#,
            "null",
        ] {
            let body = format!(
                r#"{{"choices":[{{"message":{{"content":"Whole"}},"finish_reason":{reason}}}]}}"#
            );
            let base_url = serve_one_response("200 OK", &body).await;
            let reply = send_chat_completion(
                &provider("custom", &base_url),
                "key".to_string(),
                "test-model",
                "raw text".to_string(),
                &ReasoningRequest::default(),
            )
            .await;
            let content = reply.ok().and_then(|reply| reply.content);
            assert_eq!(content.as_deref(), Some("Whole"), "{reason}");
        }
    }

    /// DanyWhere: what the post-processing notice makes of the error this
    /// client gives for an answer `status` with `body`
    /// (`post_process_failure`), sent with `api_key`.
    async fn reason_for_answer(
        status: &'static str,
        body: &str,
        api_key: &str,
    ) -> danywhere_core::post_process_failure::FailureReason {
        let base_url = serve_one_response(status, body).await;
        let error = send_chat_completion(
            &provider("custom", &base_url),
            api_key.to_string(),
            "gemma4-12b-qat",
            "raw text".to_string(),
            &ReasoningRequest::default(),
        )
        .await
        .unwrap_err();
        danywhere_core::post_process_failure::classify_llm_error(&error, !api_key.is_empty())
    }

    #[tokio::test]
    async fn the_errors_of_answers_name_their_reason() {
        use danywhere_core::post_process_failure::FailureReason;
        // Ollama, the model removed (user, 2026-11-23).
        assert_eq!(
            reason_for_answer(
                "404 Not Found",
                r#"{"error":{"message":"model 'gemma4-12b-qat' not found","type":"not_found_error","param":null,"code":null}}"#,
                "",
            )
            .await,
            FailureReason::ModelNotFound
        );
        // OpenAI and the providers that answer as it does.
        assert_eq!(
            reason_for_answer(
                "404 Not Found",
                r#"{"error":{"message":"The model `gemma4-12b-qat` does not exist or you do not have access to it.","type":"invalid_request_error","param":null,"code":"model_not_found"}}"#,
                "key",
            )
            .await,
            FailureReason::ModelNotFound
        );
        let refused =
            r#"{"error":{"message":"Incorrect API key provided","code":"invalid_api_key"}}"#;
        assert_eq!(
            reason_for_answer("401 Unauthorized", refused, "key").await,
            FailureReason::KeyRefused
        );
        assert_eq!(
            reason_for_answer("401 Unauthorized", refused, "").await,
            FailureReason::NoApiKey
        );
        assert_eq!(
            reason_for_answer("502 Bad Gateway", "upstream down", "key").await,
            FailureReason::Status(502)
        );
        assert_eq!(
            reason_for_answer(
                "200 OK",
                r#"{"choices":[{"message":{"content":"Cut off"},"finish_reason":"length"}]}"#,
                "key",
            )
            .await,
            FailureReason::Truncated
        );
    }

    #[tokio::test]
    async fn a_used_up_credit_is_named_from_the_answer() {
        use danywhere_core::post_process_failure::FailureReason;
        // Anthropic's own format, the answer word for word as DanyWhere's
        // log showed it on 2026-11-26.
        let base_url = serve_one_response(
            "400 Bad Request",
            r#"{"type":"error","error":{"type":"invalid_request_error","message":"Your credit balance is too low to access the Anthropic API. Please go to Plans & Billing to upgrade or purchase credits."},"request_id":"req_011ChRweqaxNgJyv6HyXKRtY"}"#,
        )
        .await;
        let error = send_chat_completion(
            &anthropic_format_provider(&base_url),
            "key".to_string(),
            "claude-fable-5-2",
            "raw text".to_string(),
            &ReasoningRequest::default(),
        )
        .await
        .unwrap_err();
        assert_eq!(
            danywhere_core::post_process_failure::classify_llm_error(&error, true),
            FailureReason::NoCredit,
            "{error}"
        );
        // OpenAI and the providers that answer as it does.
        assert_eq!(
            reason_for_answer(
                "429 Too Many Requests",
                r#"{"error":{"message":"You exceeded your current quota, please check your plan and billing details.","type":"insufficient_quota","param":null,"code":"insufficient_quota"}}"#,
                "key",
            )
            .await,
            FailureReason::NoCredit
        );
        // OpenRouter.
        assert_eq!(
            reason_for_answer(
                "402 Payment Required",
                r#"{"error":{"message":"Insufficient credits. Add more using https://openrouter.ai/settings/credits","code":402}}"#,
                "key",
            )
            .await,
            FailureReason::NoCredit
        );
    }

    #[tokio::test]
    async fn a_provider_nothing_listens_at_is_unreachable() {
        // A port nothing listens on.
        let address = danywhere_core::test_ports::refused_address();
        let error = send_chat_completion(
            &provider("custom", &format!("http://{address}")),
            String::new(),
            "gemma4-12b-qat",
            "raw text".to_string(),
            &ReasoningRequest::default(),
        )
        .await
        .unwrap_err();
        assert_eq!(
            danywhere_core::post_process_failure::classify_llm_error(&error, false),
            danywhere_core::post_process_failure::FailureReason::Unreachable,
            "{error}"
        );
    }

    #[tokio::test]
    async fn anthropic_format_rejects_truncated_response() {
        let base_url = serve_one_response(
            "200 OK",
            r#"{"type":"message","stop_reason":"max_tokens","content":[{"type":"text","text":"Cut off"}]}"#,
        )
        .await;
        let result = send_chat_completion(
            &anthropic_format_provider(&base_url),
            "key".to_string(),
            "claude-haiku",
            "raw text".to_string(),
            &ReasoningRequest {
                disable_by_default: true,
                effort: None,
                ..Default::default()
            },
        )
        .await;
        assert!(result.unwrap_err().contains("truncated"));
    }

    // ---- DanyWhere: the effort (`post_process_effort`) ------------------

    /// Answers one request per entry of `responses`, in turn, and keeps the
    /// JSON bodies of the requests (`llm_test_server::http_server`: only a
    /// request below its own path, each connection on a thread of its own).
    /// A body is kept before its answer goes out.
    async fn serve_in_turn(
        responses: Vec<(&'static str, &'static str)>,
    ) -> (String, std::sync::Arc<Mutex<Vec<Value>>>) {
        let bodies = std::sync::Arc::new(Mutex::new(Vec::new()));
        let kept = bodies.clone();
        let replies = responses
            .into_iter()
            .map(|(status, body)| Reply::whole(status, "application/json", body))
            .collect();
        let url = http_server_calling(replies, move |request| {
            let json = serde_json::from_str(&request.body).unwrap_or(Value::Null);
            kept.lock().unwrap().push(json);
        });
        (url, bodies)
    }

    const CHAT_OK: &str =
        r#"{"choices":[{"message":{"content":"Cleaned"},"finish_reason":"stop"}]}"#;
    const MESSAGES_OK: &str = r#"{"type":"message","stop_reason":"end_turn","content":[{"type":"thinking","thinking":""},{"type":"text","text":"Cleaned"}]}"#;
    const REFUSED: &str = r#"{"error":{"message":"Unsupported value: 'reasoning_effort'"}}"#;

    #[tokio::test]
    async fn an_accepted_effort_goes_along_and_is_not_reported() {
        let (base_url, bodies) = serve_in_turn(vec![("200 OK", CHAT_OK)]).await;
        let reply = send_chat_completion(
            &provider("custom", &base_url),
            "key".to_string(),
            "model",
            "raw".to_string(),
            &effort("low"),
        )
        .await;
        assert_eq!(
            reply,
            Ok(Completion {
                content: Some("Cleaned".to_string()),
                effort_ignored: false,
            })
        );
        assert_eq!(bodies.lock().unwrap()[0]["reasoning_effort"], "low");
    }

    #[tokio::test]
    async fn a_refused_effort_is_retried_without_it_remembered_and_reported() {
        let (base_url, bodies) = serve_in_turn(vec![
            ("400 Bad Request", REFUSED),
            ("200 OK", CHAT_OK),
            ("200 OK", CHAT_OK),
        ])
        .await;
        let custom = provider("custom", &base_url);
        let asked = effort("xhigh");
        for _ in 0..2 {
            let reply = send_chat_completion(
                &custom,
                "key".to_string(),
                "model",
                "raw".to_string(),
                &asked,
            )
            .await;
            assert_eq!(
                reply,
                Ok(Completion {
                    content: Some("Cleaned".to_string()),
                    effort_ignored: true,
                })
            );
        }
        let bodies = bodies.lock().unwrap();
        assert_eq!(bodies.len(), 3);
        assert_eq!(bodies[0]["reasoning_effort"], "xhigh");
        // The retry and the next dictation go without it.
        assert!(bodies[1].get("reasoning_effort").is_none(), "{}", bodies[1]);
        assert!(bodies[2].get("reasoning_effort").is_none(), "{}", bodies[2]);
        assert_eq!(
            rejected_efforts(&asked.effort_memory, &custom, "model"),
            vec!["xhigh".to_string()]
        );
    }

    #[tokio::test]
    async fn a_refused_anthropic_effort_is_retried_with_the_plain_request() {
        let (base_url, bodies) =
            serve_in_turn(vec![("400 Bad Request", REFUSED), ("200 OK", MESSAGES_OK)]).await;
        let reply = send_chat_completion(
            &anthropic_format_provider(&base_url),
            "key".to_string(),
            "claude-sonnet-5-5",
            "raw".to_string(),
            &effort("max"),
        )
        .await;
        assert_eq!(
            reply,
            Ok(Completion {
                content: Some("Cleaned".to_string()),
                effort_ignored: true,
            })
        );
        let bodies = bodies.lock().unwrap();
        assert_eq!(bodies[0]["output_config"]["effort"], "max");
        assert_eq!(bodies[0]["max_tokens"], 16_000);
        assert!(bodies[1].get("output_config").is_none(), "{}", bodies[1]);
        assert!(bodies[1].get("thinking").is_none(), "{}", bodies[1]);
        assert_eq!(bodies[1]["max_tokens"], 4096);
    }

    const LIMIT_REFUSED: &str = r#"{"type":"error","error":{"type":"invalid_request_error","message":"max_tokens: 46500 > 20000, which is the maximum allowed number of output tokens for this model"}}"#;

    /// A long text's answer limit that the endpoint refuses goes out once
    /// more with the endpoint's own; the effort wasn't what it refused, so
    /// it stays and isn't remembered as refused.
    #[tokio::test]
    async fn a_refused_answer_limit_is_asked_again_once_with_the_endpoint_s_own() {
        let (base_url, bodies) = serve_in_turn(vec![
            ("400 Bad Request", LIMIT_REFUSED),
            ("200 OK", MESSAGES_OK),
        ])
        .await;
        let own = anthropic_format_provider(&base_url);
        let asked = ReasoningRequest {
            answer_bytes: 55_200,
            ..effort("high")
        };
        let reply =
            send_chat_completion(&own, String::new(), "house", "raw".to_string(), &asked).await;
        assert_eq!(
            reply,
            Ok(Completion {
                content: Some("Cleaned".to_string()),
                effort_ignored: false,
            })
        );
        let bodies = bodies.lock().unwrap();
        assert_eq!(bodies.len(), 2);
        assert_eq!(bodies[0]["max_tokens"], 46_500);
        assert_eq!(bodies[1]["max_tokens"], 20_000);
        assert_eq!(bodies[1]["output_config"]["effort"], "high");
        assert!(rejected_efforts(&asked.effort_memory, &own, "house").is_empty());
    }

    /// Refused again, it ends there with the endpoint's answer; and an
    /// effort refused after the limit goes with the lowered limit.
    #[tokio::test]
    async fn an_answer_limit_is_lowered_once_only_and_for_the_plain_request_too() {
        let (base_url, bodies) = serve_in_turn(vec![
            ("400 Bad Request", LIMIT_REFUSED),
            ("400 Bad Request", REFUSED),
            ("400 Bad Request", LIMIT_REFUSED),
        ])
        .await;
        let asked = ReasoningRequest {
            answer_bytes: 55_200,
            ..effort("high")
        };
        let error = send_chat_completion(
            &anthropic_format_provider(&base_url),
            String::new(),
            "house",
            "raw".to_string(),
            &asked,
        )
        .await
        .unwrap_err();
        assert!(error.starts_with(STATUS_ERROR_PREFIX), "{error}");
        let limits: Vec<_> = bodies
            .lock()
            .unwrap()
            .iter()
            .map(|body| body["max_tokens"].as_u64())
            .collect();
        assert_eq!(limits, [Some(46_500), Some(20_000), Some(20_000)]);
    }

    /// What a run of dictations of ten minutes asks an endpoint that names
    /// its limit when it refuses more: only the first is refused, and a
    /// short one is asked for as ever.
    #[tokio::test]
    async fn an_endpoint_s_own_answer_limit_is_remembered() {
        let refused =
            r#"{"message":"The maximum tokens you requested exceeds the model limit of 8192."}"#;
        let (base_url, bodies) = serve_in_turn(vec![
            ("400 Bad Request", refused),
            ("200 OK", MESSAGES_OK),
            ("200 OK", MESSAGES_OK),
            ("200 OK", MESSAGES_OK),
        ])
        .await;
        let own = anthropic_format_provider(&base_url);
        let memory = EffortMemory::new();
        for bytes in [9_200, 9_200, 900] {
            let asked = ReasoningRequest {
                answer_bytes: bytes,
                effort_memory: memory.clone(),
                ..Default::default()
            };
            let reply =
                send_chat_completion(&own, String::new(), "house", "raw".to_string(), &asked).await;
            assert!(reply.is_ok(), "{reply:?}");
        }
        let limits: Vec<_> = bodies
            .lock()
            .unwrap()
            .iter()
            .map(|body| body["max_tokens"].as_u64().unwrap())
            .collect();
        assert_eq!(limits, [8_822, 8_192, 8_192, 4_096]);
    }

    /// What the question left of the context is this request's alone.
    #[tokio::test]
    async fn what_a_context_left_is_not_remembered() {
        let refused = "input length and `max_tokens` exceed context limit: 26500 + 8822 > 32768";
        let (base_url, bodies) = serve_in_turn(vec![
            ("400 Bad Request", refused),
            ("200 OK", MESSAGES_OK),
            ("200 OK", MESSAGES_OK),
        ])
        .await;
        let own = anthropic_format_provider(&base_url);
        let asked = ReasoningRequest {
            answer_bytes: 9_200,
            ..Default::default()
        };
        for _ in 0..2 {
            let reply =
                send_chat_completion(&own, String::new(), "house", "raw".to_string(), &asked).await;
            assert!(reply.is_ok(), "{reply:?}");
        }
        let limits: Vec<_> = bodies
            .lock()
            .unwrap()
            .iter()
            .map(|body| body["max_tokens"].as_u64().unwrap())
            .collect();
        assert_eq!(limits, [8_822, 6_268, 8_822]);
    }

    /// A refusal of a long text's request for another reason is told as it
    /// came, after one request.
    #[tokio::test]
    async fn another_refusal_of_a_long_text_keeps_its_answer() {
        let (base_url, bodies) = serve_in_turn(vec![("400 Bad Request", REFUSED)]).await;
        let asked = ReasoningRequest {
            answer_bytes: 55_200,
            ..Default::default()
        };
        let error = send_chat_completion(
            &anthropic_format_provider(&base_url),
            String::new(),
            "house",
            "raw".to_string(),
            &asked,
        )
        .await
        .unwrap_err();
        assert_eq!(
            error,
            format!("{STATUS_ERROR_PREFIX}400 Bad Request: {REFUSED}")
        );
        assert_eq!(bodies.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn an_anthropic_answer_with_thinking_gives_only_its_text() {
        let (base_url, bodies) = serve_in_turn(vec![("200 OK", MESSAGES_OK)]).await;
        let reply = send_chat_completion(
            &anthropic_format_provider(&base_url),
            "key".to_string(),
            "claude-haiku-5-5",
            "raw".to_string(),
            &effort("high"),
        )
        .await;
        assert_eq!(
            reply,
            Ok(Completion {
                content: Some("Cleaned".to_string()),
                effort_ignored: false,
            })
        );
        assert_eq!(bodies.lock().unwrap()[0]["output_config"]["effort"], "high");
    }

    #[tokio::test]
    async fn a_request_failing_for_another_reason_remembers_nothing() {
        let (base_url, _bodies) = serve_in_turn(vec![
            ("400 Bad Request", REFUSED),
            ("400 Bad Request", REFUSED),
        ])
        .await;
        let custom = provider("custom", &base_url);
        let asked = effort("high");
        let reply = send_chat_completion(
            &custom,
            "key".to_string(),
            "model",
            "raw".to_string(),
            &asked,
        )
        .await;
        assert!(reply.is_err());
        assert!(rejected_efforts(&asked.effort_memory, &custom, "model").is_empty());
    }

    #[tokio::test]
    async fn a_warmup_asks_for_one_token_of_the_model() {
        let (base_url, bodies) = serve_in_turn(vec![("200 OK", CHAT_OK)]).await;
        let reply = send_warmup(
            &provider("custom", &base_url),
            "",
            "gemma4:12b",
            None,
            Duration::from_secs(5),
        )
        .await;
        assert_eq!(reply, Ok(()));
        let bodies = bodies.lock().unwrap();
        assert_eq!(bodies.len(), 1);
        assert_eq!(bodies[0]["model"], "gemma4:12b");
        assert_eq!(bodies[0]["max_tokens"], 1);
        assert_eq!(bodies[0]["messages"][0]["role"], "user");
    }

    #[tokio::test]
    async fn an_anthropic_format_warmup_asks_for_one_token_too() {
        let (base_url, bodies) = serve_in_turn(vec![("200 OK", MESSAGES_OK)]).await;
        let reply = send_warmup(
            &anthropic_format_provider(&base_url),
            "",
            "local-model",
            None,
            Duration::from_secs(5),
        )
        .await;
        assert_eq!(reply, Ok(()));
        let bodies = bodies.lock().unwrap();
        assert_eq!(bodies.len(), 1);
        assert_eq!(bodies[0]["model"], "local-model");
        assert_eq!(bodies[0]["max_tokens"], 1);
    }

    // ---- DanyWhere: one retry after a short rate limit (2026-11-26) --------
    //
    // Groq's free plan allows 8000 tokens a minute (sidecar note
    // `2026-11-26_1955_nachbearbeitung-versuche`, section 4) and sends
    // `retry-after` with its 429 (console.groq.com/docs/rate-limits).

    /// A status line with a `retry-after` header after it, for
    /// [`serve_in_turn`], which writes the status into its response's first
    /// line.
    const RATE_LIMITED_NOW: &str = "429 Too Many Requests\r\nretry-after: 0";
    const RATE_LIMITED_1S: &str = "429 Too Many Requests\r\nretry-after: 1";
    const RATE_LIMITED_LONG: &str = "429 Too Many Requests\r\nretry-after: 30";
    const TPM: &str = r#"{"error":{"message":"Rate limit reached for model `openai/gpt-oss-120b` in organization `org_test` service tier `on_demand` on tokens per minute (TPM): Limit 8000, Used 5959, Requested 3039. Please try again in 0.5s.","type":"tokens","code":"rate_limit_exceeded"}}"#;
    const FREE_BUSY: &str = r#"{"error":{"message":"Provider returned error","code":429,"metadata":{"raw":"google/gemma-4-26b-a4b-it:free is temporarily rate-limited upstream. Please retry shortly, or add your own provider key to use your own limits: https://openrouter.ai/workspaces/default/byok","provider_name":"Google AI Studio","is_byok":false,"provider_error_code":"429","limit_source":"upstream_provider_shared_pool"}}}"#;
    const QUOTA: &str = r#"{"error":{"message":"You exceeded your current quota, please check your plan and billing details.","type":"insufficient_quota","param":null,"code":"insufficient_quota"}}"#;

    async fn plain_request(base_url: &str) -> Result<Completion, String> {
        send_chat_completion(
            &provider("custom", base_url),
            "key".to_string(),
            "model",
            "raw".to_string(),
            &ReasoningRequest::default(),
        )
        .await
    }

    #[tokio::test]
    async fn a_short_rate_limit_is_waited_for_and_tried_once_more() {
        let (base_url, bodies) =
            serve_in_turn(vec![(RATE_LIMITED_1S, TPM), ("200 OK", CHAT_OK)]).await;
        let started = std::time::Instant::now();
        let reply = plain_request(&base_url).await;
        assert_eq!(
            reply,
            Ok(Completion {
                content: Some("Cleaned".to_string()),
                effort_ignored: false,
            })
        );
        assert!(started.elapsed() >= Duration::from_millis(900), "waited");
        assert_eq!(bodies.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_rate_limit_is_retried_only_once() {
        let (base_url, bodies) = serve_in_turn(vec![
            (RATE_LIMITED_NOW, TPM),
            (RATE_LIMITED_NOW, TPM),
            ("200 OK", CHAT_OK),
        ])
        .await;
        let reply = plain_request(&base_url).await;
        let error = reply.expect_err("the second 429 is the answer");
        assert!(error.starts_with(STATUS_ERROR_PREFIX), "{error}");
        assert!(error.contains("tokens per minute"), "{error}");
        assert_eq!(bodies.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_long_or_missing_retry_after_is_not_waited_for() {
        for status in [RATE_LIMITED_LONG, "429 Too Many Requests"] {
            let (base_url, bodies) = serve_in_turn(vec![(status, TPM), ("200 OK", CHAT_OK)]).await;
            let reply = plain_request(&base_url).await;
            assert!(reply.is_err(), "{status}");
            assert_eq!(bodies.lock().unwrap().len(), 1, "{status}");
        }
    }

    #[tokio::test]
    async fn a_busy_free_model_or_a_used_up_quota_is_not_retried() {
        // OpenRouter's busy free model sends no retry-after (strand L); even
        // with one it isn't retried, and neither is a quota that is gone.
        for body in [FREE_BUSY, QUOTA] {
            let (base_url, bodies) =
                serve_in_turn(vec![(RATE_LIMITED_NOW, body), ("200 OK", CHAT_OK)]).await;
            let reply = plain_request(&base_url).await;
            let error = reply.expect_err("not retried");
            assert!(error.starts_with(STATUS_ERROR_PREFIX), "{error}");
            assert_eq!(bodies.lock().unwrap().len(), 1, "{body}");
        }
    }

    #[tokio::test]
    async fn an_anthropic_rate_limit_is_retried_too() {
        let anthropic_429 = r#"{"type":"error","error":{"type":"rate_limit_error","message":"This request would exceed the rate limit for your organization of 50 requests per minute."}}"#;
        let (base_url, bodies) = serve_in_turn(vec![
            (RATE_LIMITED_NOW, anthropic_429),
            ("200 OK", MESSAGES_OK),
        ])
        .await;
        let reply = send_chat_completion(
            &anthropic_format_provider(&base_url),
            "key".to_string(),
            "claude-haiku-5-5",
            "raw".to_string(),
            &ReasoningRequest::default(),
        )
        .await;
        assert_eq!(
            reply.map(|completion| completion.content),
            Ok(Some("Cleaned".to_string()))
        );
        assert_eq!(bodies.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_refused_warmup_is_an_error() {
        let (base_url, _bodies) =
            serve_in_turn(vec![("404 Not Found", r#"{"error":"model not found"}"#)]).await;
        let reply = send_warmup(
            &provider("custom", &base_url),
            "",
            "missing",
            None,
            Duration::from_secs(5),
        )
        .await;
        assert!(reply.is_err());
    }

    #[tokio::test]
    async fn openrouters_fields_from_the_sign_in_go_with_the_request() {
        let (base_url, bodies) = serve_in_turn(vec![("200 OK", CHAT_OK)]).await;
        let mut extra_fields = serde_json::Map::new();
        extra_fields.insert(
            "models".to_string(),
            serde_json::json!(["a/one:free", "b/two:free"]),
        );
        let reply = send_chat_completion_with_schema(
            &provider("openrouter", &base_url),
            "sk-or-test".to_string(),
            "a/one:free",
            "content".to_string(),
            None,
            None,
            &ReasoningRequest {
                extra_fields,
                ..Default::default()
            },
        )
        .await;
        assert!(reply.is_ok(), "{reply:?}");
        let body = bodies.lock().unwrap()[0].clone();
        assert_eq!(body["model"], "a/one:free");
        assert_eq!(
            body["models"],
            serde_json::json!(["a/one:free", "b/two:free"])
        );
    }

    // DanyWhere (user, 2026-12-05 16:32, option a): the local model's
    // answer limit grows with the dictation; the request says how far.
    #[tokio::test]
    async fn the_answer_limit_goes_with_the_request_as_max_tokens() {
        let (base_url, bodies) = serve_in_turn(vec![("200 OK", CHAT_OK)]).await;
        let reply = send_chat_completion_with_schema(
            &provider("custom", &base_url),
            String::new(),
            "gemma-4-12b",
            "content".to_string(),
            None,
            None,
            &ReasoningRequest {
                answer_limit: Some(5140),
                ..Default::default()
            },
        )
        .await;
        assert!(reply.is_ok(), "{reply:?}");
        let body = bodies.lock().unwrap()[0].clone();
        assert_eq!(body["max_tokens"], 5140, "{body}");
    }

    #[tokio::test]
    async fn without_an_answer_limit_the_request_names_none() {
        let (base_url, bodies) = serve_in_turn(vec![("200 OK", CHAT_OK)]).await;
        let reply = send_chat_completion_with_schema(
            &provider("custom", &base_url),
            String::new(),
            "gemma-4-12b",
            "content".to_string(),
            None,
            None,
            &ReasoningRequest::default(),
        )
        .await;
        assert!(reply.is_ok(), "{reply:?}");
        let body = bodies.lock().unwrap()[0].clone();
        assert!(body.get("max_tokens").is_none(), "{body}");
    }

    // ---- DanyWhere: the warm-up of a model on this computer ----------------

    /// Answers one request with 200 and hands back what was sent, its head
    /// and its body (`llm_test_server::http_server`).
    async fn capture_one_request() -> (String, tokio::task::JoinHandle<String>) {
        let (url, requests) = http_server(vec![Reply::whole("200 OK", "application/json", "{}")]);
        let handle = tokio::task::spawn_blocking(move || {
            let request = requests
                .recv_timeout(Duration::from_secs(30))
                .expect("a request");
            format!("{}\r\n\r\n{}", request.head, request.body)
        });
        (format!("{url}/v1"), handle)
    }

    #[tokio::test]
    async fn the_warm_up_sends_the_start_of_the_system_prompt() {
        let (base_url, request) = capture_one_request().await;
        send_warmup(
            &provider("custom", &base_url),
            "",
            "gemma4:12b",
            Some("You process the output of a speech recognition system."),
            Duration::from_secs(5),
        )
        .await
        .unwrap();
        let request = request.await.unwrap();
        let body: Value = serde_json::from_str(&request[request.find("\r\n\r\n").unwrap() + 4..])
            .expect("a JSON body");
        assert_eq!(body["max_tokens"], 1);
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(
            body["messages"][0]["content"],
            "You process the output of a speech recognition system."
        );
        assert_eq!(body["messages"][1]["role"], "user");
    }

    #[tokio::test]
    async fn a_warm_up_without_a_prompt_stays_one_short_message() {
        let (base_url, request) = capture_one_request().await;
        send_warmup(
            &provider("custom", &base_url),
            "",
            "gemma4:12b",
            None,
            Duration::from_secs(5),
        )
        .await
        .unwrap();
        let request = request.await.unwrap();
        let body: Value = serde_json::from_str(&request[request.find("\r\n\r\n").unwrap() + 4..])
            .expect("a JSON body");
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
        assert_eq!(body["messages"][0]["content"], "Hi");
    }

    /// The JSON body of a captured request.
    fn body_of(request: &str) -> Value {
        serde_json::from_str(&request[request.find("\r\n\r\n").unwrap() + 4..])
            .expect("a JSON body")
    }

    #[tokio::test]
    async fn the_warm_up_asks_for_the_answer_in_the_request_s_schema() {
        let schema = danywhere_core::prompt_frame::transcription_output_schema();
        let structured = PostProcessProvider {
            supports_structured_output: true,
            ..provider("custom", "")
        };
        let (base_url, warmup) = capture_one_request().await;
        send_warmup_with_schema(
            &PostProcessProvider {
                base_url: base_url.clone(),
                ..structured.clone()
            },
            "",
            "gemma-4-12b",
            Some("You process the output of a speech recognition system."),
            Some(&schema),
            Duration::from_secs(5),
        )
        .await
        .unwrap();
        let warmup = body_of(&warmup.await.unwrap());
        assert_eq!(warmup["max_tokens"], 1);
        assert_eq!(warmup["response_format"]["type"], "json_schema");
        assert_eq!(
            warmup["response_format"]["json_schema"]["name"],
            "transcription_output"
        );
        assert_eq!(warmup["response_format"]["json_schema"]["strict"], true);
        assert_eq!(warmup["response_format"]["json_schema"]["schema"], schema);

        // Byte for byte what the request after the recording asks for.
        let (base_url, request) = capture_one_request().await;
        let _ = send_chat_completion_with_schema(
            &PostProcessProvider {
                base_url,
                ..structured
            },
            String::new(),
            "gemma-4-12b",
            "<transcript>\nHallo\n</transcript>".to_string(),
            Some("You process the output of a speech recognition system.".to_string()),
            Some(schema),
            &ReasoningRequest::default(),
        )
        .await;
        let request = body_of(&request.await.unwrap());
        assert_eq!(
            serde_json::to_string(&warmup["response_format"]).unwrap(),
            serde_json::to_string(&request["response_format"]).unwrap()
        );
    }

    #[tokio::test]
    async fn a_warm_up_without_a_schema_asks_for_none() {
        let (base_url, request) = capture_one_request().await;
        send_warmup(
            &provider("custom", &base_url),
            "",
            "gemma4:12b",
            Some("Clean up."),
            Duration::from_secs(5),
        )
        .await
        .unwrap();
        let body = body_of(&request.await.unwrap());
        assert!(body.get("response_format").is_none(), "{body}");
    }

    // ---- DanyWhere: ChatGPT's plan (the format `Responses`) is the app's ----

    /// A provider in the format `Responses` at a server that would answer
    /// whatever it is asked, and what reached that server.
    async fn the_plan_at_a_server_that_answers(
    ) -> (PostProcessProvider, std::sync::Arc<Mutex<Vec<Value>>>) {
        let (base_url, seen) = serve_in_turn(vec![("200 OK", CHAT_OK)]).await;
        let plan = PostProcessProvider {
            api_format: PostProcessApiFormat::Responses,
            ..provider("chatgpt", &base_url)
        };
        (plan, seen)
    }

    #[tokio::test]
    async fn post_processing_through_the_plan_is_refused_and_nothing_is_sent() {
        let (plan, seen) = the_plan_at_a_server_that_answers().await;
        let reply = send_chat_completion(
            &plan,
            String::new(),
            "gpt-6.2-sol",
            "prompt".to_string(),
            &ReasoningRequest::default(),
        )
        .await;
        assert_eq!(reply, Err(RESPONSES_NEEDS_THE_APP.to_string()));
        assert!(seen.lock().unwrap().is_empty(), "nothing reaches the plan");
    }

    #[tokio::test]
    async fn structured_post_processing_through_the_plan_is_refused_and_nothing_is_sent() {
        let (plan, seen) = the_plan_at_a_server_that_answers().await;
        let reply = send_chat_completion_with_schema(
            &plan,
            String::new(),
            "gpt-6.2-sol",
            "the transcript".to_string(),
            Some("the frame".to_string()),
            Some(serde_json::json!({ "type": "object" })),
            &ReasoningRequest::default(),
        )
        .await;
        assert_eq!(reply, Err(RESPONSES_NEEDS_THE_APP.to_string()));
        assert!(seen.lock().unwrap().is_empty(), "nothing reaches the plan");
    }

    #[tokio::test]
    async fn the_plan_s_model_list_is_refused_and_nothing_is_sent() {
        let (plan, seen) = the_plan_at_a_server_that_answers().await;
        let models = fetch_models(
            &plan,
            String::new(),
            Duration::from_secs(5),
            &EffortMemory::new(),
        )
        .await;
        assert_eq!(models, Err(RESPONSES_NEEDS_THE_APP.to_string()));
        assert!(seen.lock().unwrap().is_empty(), "nothing reaches the plan");
    }

    #[tokio::test]
    async fn a_warm_up_of_the_plan_is_refused_and_nothing_is_sent() {
        let (plan, seen) = the_plan_at_a_server_that_answers().await;
        let reply = send_warmup(&plan, "", "gpt-6.2-sol", None, Duration::from_secs(5)).await;
        assert_eq!(reply, Err(RESPONSES_NEEDS_THE_APP.to_string()));
        assert!(seen.lock().unwrap().is_empty(), "nothing reaches the plan");
    }
}

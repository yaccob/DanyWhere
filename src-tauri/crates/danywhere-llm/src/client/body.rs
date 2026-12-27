//! What a request and its answer look like on the wire: OpenAI's chat
//! completions and Anthropic's Messages, and the fields that ask an endpoint
//! to think less, more or not at all.

use danywhere_core::answer_limits::{self, AnswerLimit};
use danywhere_core::settings::PostProcessProvider;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Serialize, Clone)]
pub(super) struct ChatMessage {
    pub(super) role: String,
    pub(super) content: String,
}

#[derive(Debug, Serialize, Clone)]
struct JsonSchema {
    name: String,
    strict: bool,
    schema: Value,
}

#[derive(Debug, Serialize, Clone)]
pub(super) struct ResponseFormat {
    #[serde(rename = "type")]
    format_type: String,
    json_schema: JsonSchema,
}

/// The `response_format` of a structured request for `schema`; the
/// warm-up of a model on this computer sends the same ([`super::send_warmup_with_schema`]).
pub(super) fn response_format(schema: Value) -> ResponseFormat {
    ResponseFormat {
        format_type: "json_schema".to_string(),
        json_schema: JsonSchema {
            name: "transcription_output".to_string(),
            strict: true,
            schema,
        },
    }
}

#[derive(Debug, Serialize, Clone, Default, PartialEq)]
struct ReasoningConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    exclude: Option<bool>,
}

/// Request fields used to ask an endpoint to skip reasoning/thinking, or
/// (DanyWhere) to think with a chosen effort. Providers disagree on the field
/// name and accepted values, so at most one of these is set per request (see
/// `reasoning_disable_params` and `effort_params`).
#[derive(Debug, Serialize, Clone, Default, PartialEq)]
pub(super) struct ReasoningParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning: Option<ReasoningConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking: Option<Value>,
}

impl ReasoningParams {
    /// Whether they switch the model's thinking off in DeepSeek's way.
    pub(super) fn switches_thinking_off(&self) -> bool {
        self.thinking.is_some()
    }
}

/// Pick the reasoning-disable request fields an endpoint understands.
/// Unknown endpoints get the common OpenAI-style field; if they reject it,
/// the request is retried without it (see `send_chat_completion_with_schema`).
pub(super) fn reasoning_disable_params(provider: &PostProcessProvider) -> ReasoningParams {
    let base_url = provider.base_url.to_lowercase();
    if base_url.contains("api.deepseek.com") {
        // DeepSeek rejects reasoning_effort "none" and uses its own field:
        // https://api-docs.deepseek.com/guides/thinking_mode
        ReasoningParams {
            thinking: Some(serde_json::json!({ "type": "disabled" })),
            ..Default::default()
        }
    } else if provider.id == "openrouter" {
        // OpenRouter nested object; exclude:true also keeps reasoning text out
        // of the response so it can't pollute structured-output JSON parsing
        ReasoningParams {
            reasoning: Some(ReasoningConfig {
                effort: Some("none".to_string()),
                exclude: Some(true),
            }),
            ..Default::default()
        }
    } else {
        ReasoningParams {
            reasoning_effort: Some("none".to_string()),
            ..Default::default()
        }
    }
}

/// DanyWhere: the request fields for an effort (`post_process_effort`).
/// OpenRouter nests it like the reasoning-disable fields; every other
/// OpenAI-compatible endpoint DanyWhere knows (OpenAI, Groq, Cerebras, Z.AI,
/// DeepSeek, Bedrock Mantle, Ollama) takes the top-level `reasoning_effort`.
pub(super) fn effort_params(provider: &PostProcessProvider, level: &str) -> ReasoningParams {
    if provider.id == "openrouter" {
        // exclude:true keeps the reasoning text out of the response, as for
        // the reasoning-disable fields.
        ReasoningParams {
            reasoning: Some(ReasoningConfig {
                effort: Some(level.to_string()),
                exclude: Some(true),
            }),
            ..Default::default()
        }
    } else {
        ReasoningParams {
            reasoning_effort: Some(level.to_string()),
            ..Default::default()
        }
    }
}

#[derive(Debug, Serialize, Clone)]
pub(super) struct ChatCompletionRequest {
    pub(super) model: String,
    pub(super) messages: Vec<ChatMessage>,
    pub(super) stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) response_format: Option<ResponseFormat>,
    #[serde(flatten)]
    pub(super) reasoning: ReasoningParams,
    /// DanyWhere: [`super::ReasoningRequest::answer_limit`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) max_tokens: Option<u64>,
    /// DanyWhere: what `max_tokens` grew to for a long text, where the
    /// provider's own default is too small for it; never sent itself.
    #[serde(skip)]
    pub(super) grown: Option<AnswerLimit>,
    /// DanyWhere: [`super::ReasoningRequest::extra_fields`].
    #[serde(flatten)]
    pub(super) extra: serde_json::Map<String, Value>,
}

/// DanyWhere: a request whose answer limit can be lowered to what the
/// endpoint allows (`attempts::post_until_accepted`).
pub(super) trait Limited {
    /// The limit, where it follows the length of the text.
    fn limit(&self) -> Option<AnswerLimit>;
    /// Asks for an answer of `most` tokens at most.
    fn lower_to(&mut self, most: u64);
}

impl Limited for ChatCompletionRequest {
    fn limit(&self) -> Option<AnswerLimit> {
        self.grown
    }

    fn lower_to(&mut self, most: u64) {
        self.max_tokens = self.max_tokens.map(|tokens| tokens.min(most));
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct ChatCompletionResponse {
    pub(super) choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ChatChoice {
    pub(super) message: ChatMessageResponse,
    pub(super) finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ChatMessageResponse {
    pub(super) content: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
struct AnthropicOutputConfig {
    effort: String,
}

#[derive(Debug, Serialize, Clone)]
pub(super) struct AnthropicMessagesRequest {
    model: String,
    /// DanyWhere: it grows with the text (`answer_limits::for_anthropic`).
    pub(super) max_tokens: u64,
    #[serde(skip)]
    limit: AnswerLimit,
    messages: Vec<ChatMessage>,
    /// DanyWhere: the effort (`post_process_effort`).
    #[serde(skip_serializing_if = "Option::is_none")]
    output_config: Option<AnthropicOutputConfig>,
    /// DanyWhere: `{"type": "adaptive"}` with an effort, for the models that
    /// think only when asked to.
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking: Option<Value>,
}

impl Limited for AnthropicMessagesRequest {
    fn limit(&self) -> Option<AnswerLimit> {
        Some(self.limit)
    }

    fn lower_to(&mut self, most: u64) {
        self.max_tokens = self.max_tokens.min(most);
    }
}

/// DanyWhere: the Messages request for `prompt`, whose answer holds a text
/// of `answer_bytes`, with `effort` if one is chosen; whether the model needs
/// adaptive thinking asked for, and the longest answer the endpoint said it
/// allows, come from `memory`.
pub(super) fn anthropic_request(
    memory: &danywhere_core::post_process_effort::EffortMemory,
    provider: &PostProcessProvider,
    model: &str,
    prompt: String,
    answer_bytes: usize,
    effort: Option<&str>,
) -> AnthropicMessagesRequest {
    let limit = answer_limits::for_anthropic(model, answer_bytes, effort.is_some())
        .within(memory.answer_limit(provider, model));
    let thinking = effort
        .filter(|_| {
            danywhere_core::post_process_effort::wants_adaptive_thinking(memory, provider, model)
        })
        .map(|_| serde_json::json!({ "type": "adaptive" }));
    AnthropicMessagesRequest {
        model: model.to_string(),
        max_tokens: limit.tokens,
        limit,
        messages: vec![ChatMessage {
            role: "user".to_string(),
            content: prompt,
        }],
        output_config: effort.map(|effort| AnthropicOutputConfig {
            effort: effort.to_string(),
        }),
        thinking,
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct AnthropicMessagesResponse {
    content: Vec<AnthropicContentBlock>,
    pub(super) stop_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum AnthropicContentBlock {
    Text {
        text: String,
    },
    /// Thinking and any other non-text blocks
    #[serde(other)]
    Other,
}

impl AnthropicMessagesResponse {
    pub(super) fn into_text(self) -> Option<String> {
        let text: String = self
            .content
            .into_iter()
            .filter_map(|block| match block {
                AnthropicContentBlock::Text { text } => Some(text),
                AnthropicContentBlock::Other => None,
            })
            .collect();
        (!text.is_empty()).then_some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::{anthropic_format_provider, provider, request_json};
    use super::*;

    #[test]
    fn requests_explicitly_disable_streaming() {
        let json = request_json(ReasoningParams::default());
        assert_eq!(json["stream"], false);
    }

    #[test]
    fn default_reasoning_params_serialize_to_no_fields() {
        let json = request_json(ReasoningParams::default());
        assert!(json.get("reasoning_effort").is_none());
        assert!(json.get("reasoning").is_none());
        assert!(json.get("thinking").is_none());
    }

    #[test]
    fn custom_provider_uses_top_level_reasoning_effort() {
        let params = reasoning_disable_params(&provider("custom", "http://localhost:11434/v1"));
        let json = request_json(params);
        assert_eq!(json["reasoning_effort"], "none");
        assert!(json.get("reasoning").is_none());
        assert!(json.get("thinking").is_none());
    }

    #[test]
    fn openrouter_uses_nested_reasoning_object() {
        let params =
            reasoning_disable_params(&provider("openrouter", "https://openrouter.ai/api/v1"));
        let json = request_json(params);
        assert!(json.get("reasoning_effort").is_none());
        assert_eq!(json["reasoning"]["effort"], "none");
        assert_eq!(json["reasoning"]["exclude"], true);
        assert!(json.get("thinking").is_none());
    }

    #[test]
    fn deepseek_base_url_uses_thinking_disabled() {
        let params = reasoning_disable_params(&provider("custom", "https://api.deepseek.com"));
        let json = request_json(params);
        assert!(json.get("reasoning_effort").is_none());
        assert!(json.get("reasoning").is_none());
        assert_eq!(json["thinking"]["type"], "disabled");
    }

    #[test]
    fn anthropic_request_carries_required_max_tokens() {
        let request = anthropic_request(
            &danywhere_core::post_process_effort::EffortMemory::new(),
            &anthropic_format_provider("https://example.com/v1"),
            "claude-haiku",
            "hi".to_string(),
            2,
            None,
        );
        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(json["max_tokens"], 4096);
        assert_eq!(json["messages"][0]["role"], "user");
        assert!(json.get("stream").is_none());
        assert!(json.get("reasoning_effort").is_none());
    }

    #[test]
    fn anthropic_response_keeps_only_text_blocks() {
        let response: AnthropicMessagesResponse = serde_json::from_str(
            r#"{"content":[{"type":"thinking","thinking":"hmm"},{"type":"text","text":"Hello"},{"type":"text","text":" world"}]}"#,
        )
        .unwrap();
        assert_eq!(response.into_text().as_deref(), Some("Hello world"));

        let empty: AnthropicMessagesResponse = serde_json::from_str(r#"{"content":[]}"#).unwrap();
        assert_eq!(empty.into_text(), None);
    }

    #[test]
    fn an_anthropic_effort_goes_into_output_config_with_room_to_think() {
        let anthropic = PostProcessProvider {
            id: "anthropic".to_string(),
            ..anthropic_format_provider("https://api.anthropic.com/v1")
        };
        let json = serde_json::to_value(anthropic_request(
            &danywhere_core::post_process_effort::EffortMemory::new(),
            &anthropic,
            "claude-sonnet-5-5",
            "hi".to_string(),
            2,
            Some("xhigh"),
        ))
        .unwrap();
        assert_eq!(json["output_config"]["effort"], "xhigh");
        assert_eq!(json["thinking"]["type"], "adaptive");
        assert_eq!(json["max_tokens"], 16_000);
        assert_eq!(json["messages"][0]["content"], "hi");

        // Opus 4.5 takes an effort, but no adaptive thinking.
        let json = serde_json::to_value(anthropic_request(
            &danywhere_core::post_process_effort::EffortMemory::new(),
            &anthropic,
            "claude-opus-4-5",
            "hi".to_string(),
            2,
            Some("low"),
        ))
        .unwrap();
        assert_eq!(json["output_config"]["effort"], "low");
        assert!(json.get("thinking").is_none());

        // Nothing known about a proxy's model: only the effort.
        let json = serde_json::to_value(anthropic_request(
            &danywhere_core::post_process_effort::EffortMemory::new(),
            &anthropic_format_provider("https://example.com/v1"),
            "my-proxy-model",
            "hi".to_string(),
            2,
            Some("high"),
        ))
        .unwrap();
        assert_eq!(json["output_config"]["effort"], "high");
        assert!(json.get("thinking").is_none());
    }

    #[test]
    fn the_anthropic_models_default_sends_what_was_sent_before() {
        let json = serde_json::to_value(anthropic_request(
            &danywhere_core::post_process_effort::EffortMemory::new(),
            &anthropic_format_provider("https://api.anthropic.com/v1"),
            "claude-sonnet-5-5",
            "hi".to_string(),
            2,
            None,
        ))
        .unwrap();
        let mut keys: Vec<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, vec!["max_tokens", "messages", "model"]);
        assert_eq!(json["max_tokens"], 4096);
    }
}

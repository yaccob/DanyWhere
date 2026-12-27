//! Which requests are tried, in which order: the one with the chosen effort
//! or with reasoning switched off first, the plain one after it for an
//! endpoint that refuses those fields, one of them once more after a short
//! rate limit, and once more with a smaller answer limit where a long text's
//! was refused. What an endpoint refused is remembered in the
//! request's `EffortMemory` (`danywhere_core::post_process_effort`), so the
//! next request with the same memory skips it.

use super::body::{
    anthropic_request, effort_params, reasoning_disable_params, AnthropicMessagesRequest, Limited,
    ReasoningParams,
};
use super::transport::{
    report_reqwest_error, sanitized_url, sanitized_url_for_log, ProviderClient,
};
use super::ReasoningRequest;
use danywhere_core::answer_limits::Lowered;
use danywhere_core::log_without_words::words_left_out;
use danywhere_core::post_process_effort::{
    effort_rejection_key, endpoint_key, is_known_rejected, remember_rejection, EffortMemory,
};
use danywhere_core::post_process_failure::STATUS_ERROR_PREFIX;
use danywhere_core::settings::PostProcessProvider;
use log::{debug, info};
use reqwest::header::HeaderMap;
use serde::Serialize;
use std::time::Duration;

/// DanyWhere: what to send, in order: each body with the key under which a
/// refusal of its reasoning fields is remembered (none for the last, plain
/// one). See [`post_until_accepted`].
#[derive(Debug, PartialEq)]
pub(super) struct Plan<B> {
    pub(super) attempts: Vec<(B, Option<String>)>,
    /// The first body carries the chosen effort.
    tries_effort: bool,
    /// The chosen effort was refused before, so it isn't tried again.
    effort_skipped: bool,
}

impl<B> Plan<B> {
    fn plain(body: B) -> Self {
        Self {
            attempts: vec![(body, None)],
            tries_effort: false,
            effort_skipped: false,
        }
    }

    /// Whether the answer to body `used` came without the chosen effort.
    pub(super) fn effort_ignored(&self, used: usize) -> bool {
        self.effort_skipped || (self.tries_effort && used > 0)
    }

    pub(super) fn map<C>(self, mut body: impl FnMut(B) -> C) -> Plan<C> {
        Plan {
            attempts: self
                .attempts
                .into_iter()
                .map(|(b, key)| (body(b), key))
                .collect(),
            tries_effort: self.tries_effort,
            effort_skipped: self.effort_skipped,
        }
    }
}

/// `effort` and the plain body after it, unless the endpoint refused the
/// effort before, as `memory` has it; `fallback` when no effort is chosen.
fn with_effort<B>(
    memory: &EffortMemory,
    provider: &PostProcessProvider,
    model: &str,
    effort: Option<&str>,
    effort_body: impl FnOnce(&str) -> B,
    plain: B,
    fallback: impl FnOnce(B) -> Plan<B>,
) -> Plan<B> {
    let Some(level) = effort else {
        return fallback(plain);
    };
    let key = effort_rejection_key(provider, model, level);
    if is_known_rejected(memory, &key) {
        return Plan {
            effort_skipped: true,
            ..Plan::plain(plain)
        };
    }
    Plan {
        attempts: vec![(effort_body(level), Some(key)), (plain, None)],
        tries_effort: true,
        effort_skipped: false,
    }
}

/// The reasoning fields for an OpenAI-compatible request: the chosen effort,
/// or else Handy's reasoning-disable fields where asked for, each followed by
/// a plain request in case the endpoint refuses them; what was refused
/// before comes from the request's `effort_memory`.
pub(super) fn reasoning_attempts(
    provider: &PostProcessProvider,
    model: &str,
    reasoning: &ReasoningRequest,
) -> Plan<ReasoningParams> {
    let memory = &reasoning.effort_memory;
    with_effort(
        memory,
        provider,
        model,
        reasoning.effort.as_deref(),
        |level| effort_params(provider, level),
        ReasoningParams::default(),
        |plain| {
            let key = endpoint_key(provider, model);
            if reasoning.disable_by_default && !is_known_rejected(memory, &key) {
                Plan {
                    attempts: vec![
                        (reasoning_disable_params(provider), Some(key)),
                        (plain, None),
                    ],
                    tries_effort: false,
                    effort_skipped: false,
                }
            } else {
                Plan::plain(plain)
            }
        },
    )
}

/// The Messages requests for `prompt`, whose answer holds a text of
/// `answer_bytes`: with the chosen effort, then without;
/// what was refused before comes from `memory`.
pub(super) fn anthropic_attempts(
    memory: &EffortMemory,
    provider: &PostProcessProvider,
    model: &str,
    prompt: String,
    answer_bytes: usize,
    effort: Option<&str>,
) -> Plan<AnthropicMessagesRequest> {
    with_effort(
        memory,
        provider,
        model,
        effort,
        |level| {
            let prompt = prompt.clone();
            anthropic_request(memory, provider, model, prompt, answer_bytes, Some(level))
        },
        anthropic_request(memory, provider, model, prompt.clone(), answer_bytes, None),
        Plan::plain,
    )
}

// DanyWhere: the endpoints' refusals are remembered in the request's
// `EffortMemory` (`post_process_effort`: `endpoint_key`,
// `is_known_rejected`, `remember_rejection`).

/// DanyWhere: the longest wait a rate limit's `retry-after` may ask for
/// before the one retry (sidecar note
/// `2026-11-26_2250_nachbearbeitung-einstieg-umsetzung`, section 2: Groq's
/// free plan allows 8000 tokens a minute; a longer wait becomes the notice
/// "rate-limited").
const MAX_RATE_LIMIT_WAIT: Duration = Duration::from_secs(15);

/// DanyWhere: the wait a 429's `retry-after` asks for, in seconds (a date is
/// not read).
fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    let value = headers
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim();
    let seconds: f64 = value.parse().ok()?;
    (seconds.is_finite() && seconds >= 0.0).then(|| Duration::from_secs_f64(seconds))
}

/// DanyWhere: sends the plan's bodies in turn until one is not refused with
/// 400/422, the answer endpoints give to fields they don't take. When a later
/// body gets through, the keys of the refused ones are remembered in
/// `memory`, so the next request skips them. Returns the response and which body it answers.
///
/// DanyWhere (2026-11-26): a rate limit (`post_process_failure`'s
/// `rate-limited`) whose `retry-after` is at most [`MAX_RATE_LIMIT_WAIT`] is
/// waited for and sent once more; any other 429 (no credit, ChatGPT's plan
/// limit, OpenRouter's busy free model or its limits) is not.
///
/// DanyWhere: an answer limit that grew with a long text and that the
/// endpoint refuses as too high goes out once more with the endpoint's own
/// (`AnswerLimit::after_refusal`), in this body and in those after it; the
/// reasoning fields weren't what it refused, so they stay. A limit it named
/// as its own is remembered for `endpoint` (`endpoint_key`) once it takes it.
pub(super) async fn post_until_accepted<B: Serialize + Limited>(
    memory: &EffortMemory,
    endpoint: &str,
    client: &ProviderClient,
    url: &str,
    plan: &mut Plan<B>,
    what: &str,
) -> Result<(reqwest::Response, usize), String> {
    let mut used = 0;
    let mut rate_limit_retried = false;
    let mut lowered: Option<Lowered> = None;
    loop {
        let Some((body, _)) = plan.attempts.get(used) else {
            return Err("No request to send".to_string());
        };
        let context = if used == 0 {
            "HTTP request failed"
        } else {
            "HTTP retry failed"
        };
        let response = client
            .post(url)
            .json(body)
            .send()
            .await
            .map_err(|e| report_reqwest_error(context, &e))?;
        let status = response.status();
        debug!(
            "{} response received with status {} over {:?} from {}",
            what,
            status,
            response.version(),
            sanitized_url(response.url())
        );

        // DanyWhere: one retry after a short rate limit.
        if status.as_u16() == 429 && !rate_limit_retried {
            if let Some(wait) =
                retry_after(response.headers()).filter(|wait| *wait <= MAX_RATE_LIMIT_WAIT)
            {
                let error_text = response.text().await.unwrap_or_else(|e| {
                    report_reqwest_error("Failed to read API error response", &e)
                });
                let error = format!("{}{}: {}", STATUS_ERROR_PREFIX, status, error_text);
                if danywhere_core::post_process_failure::classify_llm_error(&error, true)
                    != danywhere_core::post_process_failure::FailureReason::RateLimited
                {
                    return Err(error);
                }
                info!(
                    "{} was rate limited (status {}); retrying once in {:?}",
                    what, status, wait
                );
                tokio::time::sleep(wait).await;
                rate_limit_retried = true;
                continue;
            }
        }

        // What a 400/422 refused: the answer limit of a long text, or the
        // reasoning fields.
        let more_to_try = used + 1 < plan.attempts.len();
        let grown = body.limit().filter(|_| lowered.is_none());
        if matches!(status.as_u16(), 400 | 422) && (more_to_try || grown.is_some()) {
            let error_text = response.text().await.unwrap_or_else(|e| {
                report_reqwest_error("Failed to read reasoning rejection response", &e)
            });
            if let Some(next) = grown.and_then(|limit| limit.after_refusal(&error_text)) {
                info!(
                    "Endpoint refused the answer limit (status {status}); asking once more with {} tokens",
                    next.tokens
                );
                for (body, _) in &mut plan.attempts {
                    body.lower_to(next.tokens);
                }
                lowered = Some(next);
                continue;
            }
            if !more_to_try {
                return Err(format!("{STATUS_ERROR_PREFIX}{status}: {error_text}"));
            }
            // A 400/422 on a request carrying reasoning fields is almost
            // always the endpoint rejecting those fields — retry without
            // them.
            // DanyWhere: what it said, without its words: they may repeat
            // the request (`log_without_words`).
            info!(
                "Endpoint rejected the request's reasoning fields (status {}): {}. Retrying without them",
                status,
                words_left_out(&error_text)
            );
            used += 1;
            continue;
        }

        if let Some(own) = lowered.filter(|next| next.endpoint_s_own && status.is_success()) {
            memory.remember_answer_limit(endpoint.to_string(), own.tokens);
        }
        if status.is_success() && used > 0 {
            info!(
                "Retry without the reasoning fields succeeded; '{}' will skip them from now on",
                sanitized_url_for_log(url)
            );
            for key in plan.attempts[..used]
                .iter()
                .filter_map(|(_, key)| key.clone())
            {
                remember_rejection(memory, key);
            }
        }
        return Ok((response, used));
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::{effort, provider, request_json};
    use super::*;
    use danywhere_core::post_process_effort::{rejected_efforts, remember_effort_rejection};
    use reqwest::header::HeaderValue;
    use serde_json::Value;

    #[test]
    fn rejection_memo_is_keyed_by_base_url_and_model() {
        let deepseek = provider("custom", "https://api.deepseek.com/");
        let key = endpoint_key(&deepseek, "deepseek-chat");
        assert_eq!(key, "https://api.deepseek.com|deepseek-chat");
        let memory = EffortMemory::new();
        assert!(!is_known_rejected(&memory, &key));
        remember_rejection(&memory, key.clone());
        assert!(is_known_rejected(&memory, &key));
        // A different model on the same endpoint is tracked separately
        assert!(!is_known_rejected(
            &memory,
            &endpoint_key(&deepseek, "other-model")
        ));
    }

    // ---- DanyWhere: the effort (`post_process_effort`) ------------------

    fn first_attempt(
        provider: &PostProcessProvider,
        model: &str,
        reasoning: &ReasoningRequest,
    ) -> Value {
        request_json(
            reasoning_attempts(provider, model, reasoning).attempts[0]
                .0
                .clone(),
        )
    }

    #[test]
    fn an_effort_goes_into_the_field_the_provider_understands() {
        for (id, base_url) in [
            ("openai", "https://api.openai.com/v1"),
            ("groq", "https://api.groq.com/openai/v1"),
            ("cerebras", "https://api.cerebras.ai/v1"),
            ("zai", "https://api.z.ai/api/paas/v4"),
            (
                "bedrock_mantle",
                "https://bedrock-mantle.us-east-1.api.aws/v1",
            ),
            ("custom", "https://api.deepseek.com"),
            ("custom", "http://localhost:11434/v1"),
        ] {
            let json = first_attempt(&provider(id, base_url), "m", &effort("high"));
            assert_eq!(json["reasoning_effort"], "high", "{id} {base_url}");
            assert!(json.get("reasoning").is_none(), "{id}");
            assert!(json.get("thinking").is_none(), "{id}");
        }
        let json = first_attempt(
            &provider("openrouter", "https://openrouter.ai/api/v1"),
            "m",
            &effort("xhigh"),
        );
        assert!(json.get("reasoning_effort").is_none());
        assert_eq!(json["reasoning"]["effort"], "xhigh");
        assert_eq!(json["reasoning"]["exclude"], true);
    }

    #[test]
    fn an_effort_wins_over_switching_reasoning_off() {
        let reasoning = ReasoningRequest {
            disable_by_default: true,
            effort: Some("low".to_string()),
            ..Default::default()
        };
        let json = first_attempt(
            &provider("custom", "https://api.deepseek.com"),
            "m",
            &reasoning,
        );
        assert_eq!(json["reasoning_effort"], "low");
        assert!(json.get("thinking").is_none());
    }

    #[test]
    fn the_models_default_sends_what_was_sent_before() {
        let custom = provider("custom", "http://127.0.0.1:9/default-before");
        let plan = reasoning_attempts(
            &custom,
            "m",
            &ReasoningRequest {
                disable_by_default: true,
                effort: None,
                ..Default::default()
            },
        );
        assert_eq!(
            plan.attempts,
            vec![
                (
                    reasoning_disable_params(&custom),
                    Some(endpoint_key(&custom, "m"))
                ),
                (ReasoningParams::default(), None),
            ]
        );
        assert!(!plan.effort_ignored(1));
        let plan = reasoning_attempts(
            &provider("openai", "https://api.openai.com/v1"),
            "gpt-5",
            &ReasoningRequest::default(),
        );
        assert_eq!(plan.attempts, vec![(ReasoningParams::default(), None)]);
    }

    #[test]
    fn a_refused_effort_is_followed_by_the_plain_request() {
        let custom = provider("custom", "http://127.0.0.1:9/effort-plan");
        let plan = reasoning_attempts(&custom, "m", &effort("xhigh"));
        assert_eq!(plan.attempts.len(), 2);
        assert_eq!(plan.attempts[1], (ReasoningParams::default(), None));
        assert!(!plan.effort_ignored(0));
        assert!(plan.effort_ignored(1));
    }

    #[test]
    fn an_effort_refused_before_is_not_sent_again() {
        let custom = provider("custom", "http://127.0.0.1:9/effort-known");
        let memory = EffortMemory::new();
        let effort = |level: &str| ReasoningRequest {
            effort_memory: memory.clone(),
            ..effort(level)
        };
        remember_effort_rejection(&memory, &custom, "m", "xhigh");
        assert_eq!(
            rejected_efforts(&memory, &custom, "m"),
            vec!["xhigh".to_string()]
        );
        let plan = reasoning_attempts(&custom, "m", &effort("xhigh"));
        assert_eq!(plan.attempts, vec![(ReasoningParams::default(), None)]);
        assert!(plan.effort_ignored(0));
        // Another level, or another model, is tried.
        assert!(reasoning_attempts(&custom, "m", &effort("high")).tries_effort);
        assert!(reasoning_attempts(&custom, "n", &effort("xhigh")).tries_effort);
    }

    #[test]
    fn retry_after_is_read_in_seconds() {
        let header = |value: &str| {
            let mut headers = HeaderMap::new();
            headers.insert("retry-after", HeaderValue::from_str(value).unwrap());
            headers
        };
        assert_eq!(retry_after(&header("8")), Some(Duration::from_secs(8)));
        assert_eq!(
            retry_after(&header("7.5")),
            Some(Duration::from_millis(7500))
        );
        assert_eq!(retry_after(&header("Wed, 21 Oct 2026 07:28:00 GMT")), None);
        assert_eq!(retry_after(&header("-1")), None);
        assert_eq!(retry_after(&HeaderMap::new()), None);
    }
}

//! DanyWhere: how long an answer a request to a provider asks for
//! (`max_tokens`), where the request has to name a limit or where the
//! provider's own default would cut a long dictation off. It grows with the
//! text the answer has to hold; a short dictation keeps the limit it always
//! had. DanyWhere's own models have theirs in
//! `llm_timeouts::local_answer_limit` and `llm_timeouts::server_answer_limit`.
//!
//! Only the tokens an answer uses are paid for, so the count is careful.
//!
//! What the providers document (each read 2026-12-26):
//!
//! - Anthropic requires `max_tokens`. A model writes at most 128K tokens,
//!   the 4.5 models and Sonnet 4 64K, Opus 4 and 4.1 32K
//!   (platform.claude.com, "Models overview"). "Claude API errors", "Long
//!   requests", advises streaming for requests over 10 minutes: a request
//!   here ends after 10 minutes at most (`llm_timeouts::MAX_SECS`).
//! - Cerebras: "If you don't set it, a default of approximately 16K output
//!   tokens is used", reasoning included (inference-docs.cerebras.ai, "Chat
//!   Completions").
//! - DeepSeek: "When not set, the default is 8K in non-thinking mode, 64K in
//!   thinking mode" (api-docs.deepseek.com, "Create Chat Completion").
//! - Z.AI's default is 65,536 (docs.z.ai, `guides/overview/concept-param`). The others
//!   name no default of their own, so they are asked for no limit.

use crate::settings::PostProcessProvider;

/// Anthropic's limit for a short dictation without an effort.
const ANTHROPIC_USUAL: u64 = 4096;

/// Anthropic's limit for a short dictation with an effort, where thinking
/// counts towards it: Claude Haiku 5.5 used up to 2137 output tokens for
/// short dictations at `xhigh` (qa/2026-11-15_1450), so one at `max` could
/// pass 4096.
const ANTHROPIC_USUAL_WITH_EFFORT: u64 = 16_000;

/// What Cerebras allows an answer whose request names no limit.
const CEREBRAS_DEFAULT: u64 = 16_000;

/// What DeepSeek allows an answer without thinking whose request names no
/// limit.
const DEEPSEEK_DEFAULT: u64 = 8_000;

/// The longest answer a request asks for, in tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnswerLimit {
    pub tokens: u64,
    /// What a short dictation gets: the least this can be, unless the model
    /// writes less.
    usual: u64,
}

impl AnswerLimit {
    /// `usual`, or more where a text of `answer_bytes` and `room` tokens
    /// beside it (thinking, the answer's JSON) need more.
    fn growing(usual: u64, room: u64, answer_bytes: usize) -> Self {
        Self {
            tokens: usual.max(tokens_for(answer_bytes) + room),
            usual,
        }
    }

    /// This limit, or `known`, the endpoint's own where one is remembered
    /// (`EffortMemory::answer_limit`); never less than the usual one.
    pub fn within(self, known: Option<u64>) -> Self {
        let most = known.map_or(u64::MAX, |known| known.max(self.usual));
        Self {
            tokens: self.tokens.min(most),
            ..self
        }
    }

    /// What to ask with once more after the endpoint refused this limit
    /// with `error`: what the question leaves of the context where that is
    /// too small for both, the limit the endpoint names as its own, else
    /// the usual one. `None` where the limit didn't grow or `error` is
    /// about something else.
    pub fn after_refusal(&self, error: &str) -> Option<Lowered> {
        let words = letters_of(error);
        let says = |names: &[&str]| names.iter().any(|name| words.contains(name));
        if self.tokens <= self.usual || !says(&LIMIT_NAMES) || says(&["promptistoolong"]) {
            return None;
        }
        let lowered = |tokens| Lowered {
            tokens,
            endpoint_s_own: false,
        };
        let numbers = numbers_in(error);
        if says(&CONTEXT_NAMES) {
            // Never less than was asked for before the limit grew.
            let left = left_of_the_context(&numbers, self.tokens).unwrap_or(0);
            return Some(lowered(left.max(self.usual)));
        }
        Some(match named_limit(&numbers, self.tokens) {
            Some(tokens) => Lowered {
                tokens,
                // One below the usual limit isn't remembered: a short
                // dictation is asked for as ever.
                endpoint_s_own: tokens >= self.usual,
            },
            None => lowered(self.usual),
        })
    }
}

/// What a refused limit gives way to ([`AnswerLimit::after_refusal`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lowered {
    pub tokens: u64,
    /// The endpoint named it as its own, so it holds for the next request
    /// too; what a question left of the context doesn't.
    pub endpoint_s_own: bool,
}

/// How a refusal names the answer's limit, in the letters of
/// [`letters_of`]: `max_tokens`, `maxTokens`, `max_completion_tokens`, "the
/// maximum tokens you requested" (Bedrock), "output tokens".
const LIMIT_NAMES: [&str; 8] = [
    "maxtokens",
    "maximumtokens",
    "maxnewtokens",
    "outputtokens",
    "completiontokens",
    CONTEXT_NAMES[0],
    CONTEXT_NAMES[1],
    CONTEXT_NAMES[2],
];

/// How a refusal names the context that question and answer share.
const CONTEXT_NAMES: [&str; 3] = ["contextlength", "contextlimit", "contextwindow"];

/// The letters of `text` alone, in lower case, so that a name is found
/// however it is written.
fn letters_of(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// The tokens to allow for a text of `bytes` in UTF-8: one for every two
/// bytes, and a quarter more for a text the model writes a little longer.
/// Anthropic's current tokenizer takes about 2.5 characters a token
/// ("Models overview"), fewer in Hungarian; a Russian character has two
/// bytes and a Japanese one three.
fn tokens_for(bytes: usize) -> u64 {
    let counted = bytes.div_ceil(2) as u64;
    (counted * 5).div_ceil(4)
}

/// The numbers in `text`, also those written "64,000", "64_000" or "64K".
/// A number that is part of a name (a model's, a request's id) doesn't
/// count.
fn numbers_in(text: &str) -> Vec<u64> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ',')))
        .flat_map(|word| match grouped(word.trim_matches(',')) {
            Some(number) => vec![number],
            None => word.split(',').filter_map(plain_number).collect(),
        })
        .collect()
}

/// "64,000" or "64_000": groups of three digits after a first one of one to
/// three.
fn grouped(word: &str) -> Option<u64> {
    let mut groups = word.split([',', '_']);
    let first = groups
        .next()
        .filter(|first| (1..=3).contains(&first.len()))?;
    let rest: Vec<&str> = groups.collect();
    if rest.is_empty() || rest.iter().any(|group| group.len() != 3) {
        return None;
    }
    format!("{first}{}", rest.concat()).parse().ok()
}

/// "64000" or "64K", the latter as the smaller of its two readings.
fn plain_number(word: &str) -> Option<u64> {
    match word.strip_suffix(['k', 'K']) {
        Some(thousands) => thousands.parse::<u64>().ok()?.checked_mul(1000),
        None => word.parse().ok(),
    }
}

/// The greatest of `numbers` that is a limit below `refused`, as in
/// "max_tokens: 90000 > 64000, which is the maximum allowed …". Those too
/// small to be a model's output limit don't count.
fn named_limit(numbers: &[u64], refused: u64) -> Option<u64> {
    numbers
        .iter()
        .copied()
        .filter(|number| (1024..refused).contains(number))
        .max()
}

/// What the question leaves of the context, by the `numbers` of a refusal
/// that names both, as in "188240 + 90000 > 200000" or "maximum context
/// length is 32768 tokens. However, you requested 50000 tokens (10000 in
/// the messages, 40000 in the completion)".
fn left_of_the_context(numbers: &[u64], refused: u64) -> Option<u64> {
    let mut others: Vec<u64> = numbers
        .iter()
        .copied()
        .filter(|number| *number != refused)
        .collect();
    others.sort_unstable();
    others.dedup();
    // The sum of question and answer says nothing new.
    let sum = others.iter().copied().find(|sum| {
        sum.checked_sub(refused)
            .is_some_and(|question| others.contains(&question))
    });
    others.retain(|number| Some(*number) != sum);
    let context = others.pop()?;
    let question = others.pop()?;
    let left = context - question;
    (left < refused).then_some(left)
}

/// The most `model` writes in one answer, as Anthropic documents it; a model
/// it doesn't name gets the most any of them writes, and an endpoint that
/// refuses that names its own.
fn anthropic_most(model: &str) -> u64 {
    let model = model.to_lowercase().replace('.', "-");
    let is_one_of = |names: &[&str]| names.iter().any(|name| model.contains(name));
    if is_one_of(&["opus-4-1", "opus-4-0", "opus-4-2025"]) {
        32_000
    } else if is_one_of(&[
        "opus-4-5",
        "sonnet-4-5",
        "haiku-4-5",
        "sonnet-4-0",
        "sonnet-4-2025",
    ]) {
        64_000
    } else {
        128_000
    }
}

/// The limit of a request in Anthropic's format to `model`, for an answer
/// that holds a text of `answer_bytes`. The current models think without an
/// effort too, so a text never takes the room for it: three quarters of the
/// usual limit stay beside it.
pub fn for_anthropic(model: &str, answer_bytes: usize, with_effort: bool) -> AnswerLimit {
    let usual = if with_effort {
        ANTHROPIC_USUAL_WITH_EFFORT
    } else {
        ANTHROPIC_USUAL
    };
    let grown = AnswerLimit::growing(usual, usual / 4 * 3, answer_bytes);
    AnswerLimit {
        tokens: grown.tokens.min(anthropic_most(model)),
        ..grown
    }
}

/// The limit of a request in OpenAI's format to `provider`, for an answer
/// that holds a text of `answer_bytes`; `None` where the provider's own
/// default is enough, or isn't known. `thinking_off`: the request switches
/// the model's thinking off.
pub fn past_the_default(
    provider: &PostProcessProvider,
    answer_bytes: usize,
    with_effort: bool,
    thinking_off: bool,
) -> Option<AnswerLimit> {
    let (default, room) = if provider.id == "cerebras" {
        // Thinking counts towards it, more so with an effort.
        let room = if with_effort { 12_000 } else { 4_000 };
        (CEREBRAS_DEFAULT, room)
    } else if thinking_off
        && provider
            .base_url
            .to_lowercase()
            .contains("api.deepseek.com")
    {
        (DEEPSEEK_DEFAULT, 256)
    } else {
        return None;
    };
    let limit = AnswerLimit::growing(default, room, answer_bytes);
    (limit.tokens > default).then_some(limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::default_post_process_providers;

    fn provider(id: &str, base_url: Option<&str>) -> PostProcessProvider {
        let mut provider = default_post_process_providers()
            .into_iter()
            .find(|provider| provider.id == id)
            .unwrap_or_else(|| panic!("the factory has no provider {id}"));
        if let Some(base_url) = base_url {
            provider.base_url = base_url.to_string();
        }
        provider
    }

    #[test]
    fn a_short_dictation_keeps_the_usual_limit() {
        // About a minute and a half without an effort, seven with one.
        for bytes in [0, 1, 920, 1638] {
            let limit = for_anthropic("claude-haiku-5-5", bytes, false);
            assert_eq!(limit.tokens, 4096, "{bytes} bytes");
        }
        assert!(for_anthropic("claude-haiku-5-5", 1700, false).tokens > 4096);
        for bytes in [0, 920, 6400] {
            let limit = for_anthropic("claude-haiku-5-5", bytes, true);
            assert_eq!(limit.tokens, 16_000, "{bytes} bytes");
        }
        assert!(for_anthropic("claude-haiku-5-5", 6500, true).tokens > 16_000);
    }

    #[test]
    fn the_limit_holds_the_text_and_room_to_think() {
        // An hour of Russian: 90 000 bytes, at most 45 000 tokens.
        assert_eq!(
            for_anthropic("claude-opus-5-5", 90_000, false).tokens,
            56_250 + 3072
        );
        assert_eq!(
            for_anthropic("claude-opus-5-5", 90_000, true).tokens,
            56_250 + 12_000
        );
    }

    #[test]
    fn the_limit_stays_within_what_the_model_writes() {
        for (model, most) in [
            ("claude-fable-5-2", 128_000),
            ("claude-opus-5-5", 128_000),
            ("claude-sonnet-4-6", 128_000),
            ("anthropic.claude-haiku-5-5", 128_000),
            ("a-model-of-my-own", 128_000),
            ("claude-opus-4-5-20251101", 64_000),
            ("claude-sonnet-4-5", 64_000),
            ("claude-haiku-4.5", 64_000),
            ("claude-sonnet-4-20250514", 64_000),
            ("claude-opus-4-1-20250805", 32_000),
            ("claude-opus-4-20250514", 32_000),
        ] {
            for effort in [false, true] {
                let limit = for_anthropic(model, 10_000_000, effort);
                assert_eq!(limit.tokens, most, "{model}");
            }
        }
    }

    #[test]
    fn only_a_default_too_small_for_the_text_is_replaced() {
        let cerebras = provider("cerebras", None);
        assert_eq!(past_the_default(&cerebras, 19_200, false, false), None);
        let hour = past_the_default(&cerebras, 55_200, false, false).unwrap();
        assert_eq!(hour.tokens, 34_500 + 4_000);
        assert_eq!(past_the_default(&cerebras, 6_400, true, false), None);
        assert!(past_the_default(&cerebras, 7_000, true, false).is_some());

        let deepseek = provider("custom", Some("https://api.deepseek.com"));
        assert_eq!(past_the_default(&deepseek, 12_000, false, true), None);
        let hour = past_the_default(&deepseek, 55_200, false, true).unwrap();
        assert_eq!(hour.tokens, 34_500 + 256);
        // Thinking, its default is 64K.
        assert_eq!(past_the_default(&deepseek, 55_200, true, false), None);

        for id in default_post_process_providers()
            .into_iter()
            .map(|provider| provider.id)
            .filter(|id| id != "cerebras")
        {
            for thinking_off in [false, true] {
                assert_eq!(
                    past_the_default(&provider(&id, None), 200_000, false, thinking_off),
                    None,
                    "{id}"
                );
            }
        }
    }

    /// The tokens asked for after a refusal.
    fn asked_next(limit: &AnswerLimit, error: &str) -> Option<u64> {
        limit.after_refusal(error).map(|lowered| lowered.tokens)
    }

    #[test]
    fn a_refused_limit_gives_way_to_the_one_the_endpoint_names() {
        let limit = AnswerLimit {
            tokens: 90_000,
            usual: 4096,
        };
        for (error, next) in [
            (
                "max_tokens: 90000 > 64000, which is the maximum allowed number of output tokens for claude-haiku-4-5-20251001",
                Some(64_000),
            ),
            (
                r#"{"error":{"message":"max_tokens must be at most 8192"},"request_id":"req_0112345"}"#,
                Some(8192),
            ),
            (
                "`max_completion_tokens` must be less than or equal to `40960`",
                Some(40_960),
            ),
            // The context, not a limit of the answer's own.
            (
                "input length and `max_tokens` exceed context limit: 188240 + 90000 > 200000",
                Some(11_760),
            ),
            ("max_tokens is too large", Some(4096)),
            // A date in a model's name, and numbers too small.
            ("max_tokens is too large for m-2025-07-15 (400)", Some(4096)),
            ("reasoning_effort is not supported, at most 64000", None),
            ("", None),
        ] {
            assert_eq!(asked_next(&limit, error), next, "{error}");
        }
        // What didn't grow isn't the length's fault, as before.
        let usual = AnswerLimit {
            tokens: 4096,
            usual: 4096,
        };
        assert_eq!(asked_next(&usual, "max_tokens: 4096 > 2048"), None);
    }

    /// Bedrock's words, a gateway's and others that don't write
    /// `max_tokens`: a dictation of ten minutes passed at the usual limit
    /// there before the limit grew.
    #[test]
    fn a_refusal_in_other_words_is_one_of_the_limit_too() {
        let limit = AnswerLimit {
            tokens: 8_822,
            usual: 4096,
        };
        for (error, next) in [
            (
                "The maximum tokens you requested exceeds the model limit of 8192. Try again with a maximum tokens value that is lower than 8192.",
                Some(8192),
            ),
            ("maxTokens must be at most 8192", Some(8192)),
            ("Max tokens: 8822 is above 5000", Some(5000)),
            ("At most 4096 output tokens are allowed", Some(4096)),
            ("max_new_tokens is too large", Some(4096)),
            // The prompt itself is too long: no limit helps.
            ("prompt is too long: 210000 tokens > 200000 maximum", None),
            ("Input is too long for requested model.", None),
        ] {
            assert_eq!(asked_next(&limit, error), next, "{error}");
        }
    }

    #[test]
    fn a_named_limit_is_read_as_people_write_it() {
        let limit = AnswerLimit {
            tokens: 90_000,
            usual: 4096,
        };
        for (error, next) in [
            ("max_tokens must not exceed 64,000", 64_000),
            ("max_tokens must not exceed 64_000.", 64_000),
            ("max_tokens (90,000) is above the maximum of 8,192", 8192),
            ("max_tokens is limited to 64K for this model", 64_000),
            (r#"{"param":"max_tokens","ctx":{"le":8192,"ge":1}}"#, 8192),
        ] {
            assert_eq!(asked_next(&limit, error), Some(next), "{error}");
        }
    }

    /// The question and the answer together don't fit the context: what the
    /// question leaves of it is asked for, not the context itself, which
    /// would be refused again.
    #[test]
    fn a_context_too_small_leaves_the_answer_what_the_question_does() {
        let limit = AnswerLimit {
            tokens: 40_000,
            usual: 4096,
        };
        for (error, next) in [
            (
                "input length and `max_tokens` exceed context limit: 188240 + 40000 > 200000, decrease input length or `max_tokens` and try again",
                11_760,
            ),
            (
                "'max_tokens' or 'max_completion_tokens' is too large: 40000. This model's maximum context length is 32768 tokens and your request has 10000 input tokens (40000 > 32768 - 10000).",
                22_768,
            ),
            (
                "This model's maximum context length is 32768 tokens. However, you requested 50000 tokens (10000 in the messages, 40000 in the completion). Please reduce the length of the messages or completion.",
                22_768,
            ),
            // Only the context is named: no telling what is left of it.
            ("max_tokens exceeds the context window of 32768 tokens", 4096),
            // Hardly anything is left: never less than was asked for before
            // the limit grew.
            (
                "input length and `max_tokens` exceed context limit: 198000 + 40000 > 200000",
                4096,
            ),
        ] {
            assert_eq!(asked_next(&limit, error), Some(next), "{error}");
        }
    }
}

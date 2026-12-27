//! Dictations of 16, 30 and 60 minutes, post-processed by providers that
//! keep to an answer limit: the one a request names, else their own
//! default. One that ends an answer at the limit gives what fits and says
//! so, as the real ones do.

use super::*;
use danywhere_llm::http_stub::{Asked, HttpStub, Reply};

/// A language with the bytes of UTF-8 a minute of dictation takes in it, and
/// a sentence of it. Hungarian, Russian and Japanese take more tokens for a
/// word than German.
const LANGUAGES: [(&str, usize, &str); 4] = [
    (
        "German",
        920,
        "Wir treffen uns am Nachmittag und besprechen den Entwurf. ",
    ),
    (
        "Hungarian",
        1000,
        "Délután találkozunk, és megbeszéljük a tervezetet. ",
    ),
    (
        "Russian",
        1500,
        "Мы встретимся после обеда и обсудим новый проект договора. ",
    ),
    (
        "Japanese",
        900,
        "午後に集まって、新しい契約の案について話し合います。",
    ),
];

const MINUTES: [usize; 3] = [16, 30, 60];

/// A dictation of `minutes` in the language, about as long as one is.
fn dictated((_, bytes_a_minute, sentence): (&str, usize, &str), minutes: usize) -> String {
    let mut text = String::new();
    let mut number = 1;
    while text.len() < bytes_a_minute * minutes {
        text.push_str(&format!("{number}: {sentence}"));
        number += 1;
    }
    text.trim_end().to_string()
}

/// `text` as the model writes it: nothing lost, and to be told from what
/// was dictated.
fn written(text: &str) -> String {
    text.replace(": ", ". ")
}

/// The tokens of `text`, counted high: one for every two bytes.
/// Anthropic's current tokenizer takes about 2.5 characters a token
/// ("1M tokens is roughly 555k words or 2.5M Unicode characters",
/// platform.claude.com, "Models overview", read 2026-12-26).
fn tokens(text: &str) -> u64 {
    text.len().div_ceil(2) as u64
}

#[derive(Clone, Copy)]
enum Format {
    Anthropic,
    OpenAi { schema: bool },
}

/// A provider's limits.
#[derive(Clone, Copy)]
struct Limits {
    /// How long an answer may get where the request names no limit.
    default: u64,
    /// The most a request may ask for; more is refused with a 400.
    most: u64,
    /// What the model thinks first, which counts towards the limit.
    thinks: u64,
}

fn answer_to(asked: &Asked, format: Format, limits: Limits, answer: &str) -> Reply {
    let named = asked.json()["max_tokens"].as_u64();
    if let Some(named) = named.filter(|named| *named > limits.most) {
        let message = format!(
            "max_tokens: {named} > {}, which is the maximum allowed number of output tokens for this model",
            limits.most
        );
        let body = serde_json::json!({
            "type": "error",
            "error": { "type": "invalid_request_error", "message": message },
        });
        return Reply::status(400, body.to_string());
    }
    let room = named.unwrap_or(limits.default);
    let whole = tokens(answer) + limits.thinks <= room;
    let mut fits = answer.len();
    if !whole {
        fits = (room.saturating_sub(limits.thinks) * 2) as usize;
        while !answer.is_char_boundary(fits) {
            fits -= 1;
        }
    }
    let content = &answer[..fits];
    let body = match format {
        Format::Anthropic => serde_json::json!({
            "content": [{ "type": "text", "text": content }],
            "stop_reason": if whole { "end_turn" } else { "max_tokens" },
        }),
        Format::OpenAi { schema } => {
            let content = if schema && asked.json().get("response_format").is_some() {
                serde_json::json!({ "parts": [content] }).to_string()
            } else {
                content.to_string()
            };
            serde_json::json!({
                "choices": [{
                    "message": { "role": "assistant", "content": content },
                    "finish_reason": if whole { "stop" } else { "length" },
                }],
            })
        }
    };
    Reply::status(200, body.to_string())
}

/// The way a dictation takes: a provider, its model and the profile's
/// effort.
struct Way {
    provider: &'static str,
    model: &'static str,
    effort: Option<&'static str>,
    /// What stands in the provider's address after the host.
    path: &'static str,
    format: Format,
    limits: Limits,
}

impl Way {
    fn settings(&self, stub: &HttpStub) -> AppSettings {
        let mut settings = post_process_settings(&stub.base_url());
        let id = self.provider.to_string();
        settings.post_process_provider_id = id.clone();
        let provider = settings
            .post_process_providers
            .iter_mut()
            .find(|provider| provider.id == id)
            .expect("the factory has the provider");
        provider.base_url = format!("{}{}", stub.url(), self.path);
        if matches!(self.format, Format::Anthropic) {
            provider.api_format = danywhere_core::settings::PostProcessApiFormat::Anthropic;
        }
        settings
            .post_process_models
            .insert(id.clone(), self.model.to_string());
        settings
            .post_process_api_keys
            .insert(id.clone(), "sk-test".to_string());
        if let Some(effort) = self.effort {
            settings.post_process_efforts.insert(id, effort.to_string());
        }
        settings
    }

    /// What comes of the dictation `text`, and what the provider was asked.
    fn post_process(&self, text: &str) -> (PostProcessOutcome, Vec<Asked>) {
        let stub = HttpStub::start();
        let (format, limits, answer) = (self.format, self.limits, written(text));
        stub.exchange()
            .answer_by(move |asked| answer_to(asked, format, limits, &answer));
        let outcome = run_post_process(&self.settings(&stub), text);
        (outcome, stub.exchange().asked())
    }

    /// The dictations that didn't arrive post-processed as a whole, after
    /// `requests` at most, and what came of them.
    fn failures(&self, requests: usize) -> Vec<String> {
        let mut failures = Vec::new();
        for language in LANGUAGES {
            for minutes in MINUTES {
                let text = dictated(language, minutes);
                let (outcome, asked) = self.post_process(&text);
                let limit = asked
                    .first()
                    .map(|asked| asked.json()["max_tokens"].clone());
                let came = match outcome {
                    PostProcessOutcome::Done { text: done, .. } if done == written(&text) => {
                        if asked.len() <= requests {
                            continue;
                        }
                        format!("whole, but after {} requests", asked.len())
                    }
                    PostProcessOutcome::Done { text: done, .. } => {
                        format!("{} of {} bytes", done.len(), text.len())
                    }
                    PostProcessOutcome::Failed(failure) => format!("{:?}", failure.reason),
                    PostProcessOutcome::Skipped | PostProcessOutcome::LetGo => {
                        "nothing".to_string()
                    }
                };
                failures.push(format!(
                    "{} {minutes} min: {came} (limit named: {limit:?})",
                    language.0
                ));
            }
        }
        failures
    }
}

fn assert_all_arrive(way: &Way, requests: usize) {
    let failures = way.failures(requests);
    assert!(
        failures.is_empty(),
        "{} of {} dictations: {failures:#?}",
        failures.len(),
        LANGUAGES.len() * MINUTES.len()
    );
}

/// Output limits: platform.claude.com, "Models overview" (read 2026-12-26):
/// 128K for the models from 4.6 on, 64K for the 4.5 ones.
fn anthropic(model: &'static str, effort: Option<&'static str>, most: u64, thinks: u64) -> Way {
    Way {
        provider: "anthropic",
        model,
        effort,
        path: "/v1",
        format: Format::Anthropic,
        limits: Limits {
            default: 0,
            most,
            thinks,
        },
    }
}

#[test]
fn a_long_dictation_arrives_from_anthropic() {
    assert_all_arrive(&anthropic("claude-haiku-5-5", None, 128_000, 2_000), 1);
}

#[test]
fn a_long_dictation_arrives_from_anthropic_with_an_effort() {
    assert_all_arrive(
        &anthropic("claude-sonnet-5-5", Some("high"), 128_000, 10_000),
        1,
    );
}

#[test]
fn a_long_dictation_arrives_from_a_claude_with_a_smaller_output_limit() {
    assert_all_arrive(&anthropic("claude-haiku-4-5", None, 64_000, 0), 1);
}

/// A model behind an address of one's own in Anthropic's format, whose
/// limit nobody knows before it refuses more.
#[test]
fn a_long_dictation_arrives_from_a_custom_address_in_anthropics_format() {
    let way = Way {
        provider: "custom",
        ..anthropic("house-model", None, 50_000, 0)
    };
    assert_all_arrive(&way, 2);
}

/// inference-docs.cerebras.ai, "Chat Completions" (read 2026-12-26): "If you
/// don't set it, a default of approximately 16K output tokens is used."
#[test]
fn a_long_dictation_arrives_from_cerebras() {
    let way = Way {
        provider: "cerebras",
        model: "gpt-oss-120b",
        effort: None,
        path: "/v1",
        format: Format::OpenAi { schema: true },
        limits: Limits {
            default: 16_000,
            most: 128_000,
            thinks: 1_000,
        },
    };
    assert_all_arrive(&way, 1);
}

/// api-docs.deepseek.com, "Create Chat Completion" (read 2026-12-26): "When
/// not set, the default is 8K in non-thinking mode, 64K in thinking mode".
#[test]
fn a_long_dictation_arrives_from_deepseek() {
    let way = Way {
        provider: "custom",
        model: "deepseek-flash",
        effort: None,
        path: "/api.deepseek.com/v1",
        format: Format::OpenAi { schema: false },
        limits: Limits {
            default: 8_000,
            most: 384_000,
            thinks: 0,
        },
    };
    assert_all_arrive(&way, 1);
}

/// The providers whose own default is the model's output limit, or whose
/// documentation names no smaller one, are asked for no limit, as before.
#[test]
fn a_long_dictation_arrives_from_a_provider_without_a_small_default() {
    for (provider, schema) in [
        ("openai", true),
        ("zai", true),
        ("openrouter", true),
        ("groq", false),
        ("gemini", true),
        ("huggingface", false),
        ("ollama_cloud", false),
        ("custom", false),
    ] {
        let way = Way {
            provider,
            model: "some-model",
            effort: None,
            path: "/v1",
            format: Format::OpenAi { schema },
            limits: Limits {
                default: 65_536,
                most: 65_536,
                thinks: 0,
            },
        };
        assert_all_arrive(&way, 1);
        let (_, asked) = way.post_process(&dictated(LANGUAGES[0], 60));
        assert!(asked[0].json().get("max_tokens").is_none(), "{provider}");
    }
}

/// Where the model can't write the whole text, none of it goes in cut off:
/// the text stays as dictated, and the reason says why.
#[test]
fn an_answer_the_model_cannot_finish_is_never_taken() {
    let way = Way {
        provider: "custom",
        ..anthropic("small-model", None, 8_192, 0)
    };
    let text = dictated(LANGUAGES[0], 60);
    let (outcome, asked) = way.post_process(&text);
    let PostProcessOutcome::Failed(failure) = outcome else {
        panic!("an answer cut off was taken");
    };
    assert_eq!(failure.reason, FailureReason::Truncated);
    let limits: Vec<_> = asked
        .iter()
        .map(|asked| asked.json()["max_tokens"].as_u64())
        .collect();
    assert_eq!(limits.len(), 2, "{limits:?}");
    assert_eq!(limits[1], Some(8_192), "once more, with the model's own");
}

/// Asked with a schema, it isn't asked again without one: the same limit
/// would cut that answer off too, after as long a wait.
#[test]
fn an_answer_cut_off_after_a_schema_is_not_asked_for_again() {
    let way = Way {
        provider: "gemini",
        model: "some-model",
        effort: None,
        path: "/v1",
        format: Format::OpenAi { schema: true },
        limits: Limits {
            default: 1_024,
            most: 1_024,
            thinks: 0,
        },
    };
    let (outcome, asked) = way.post_process(&dictated(LANGUAGES[0], 30));
    let PostProcessOutcome::Failed(failure) = outcome else {
        panic!("an answer cut off was taken");
    };
    assert_eq!(failure.reason, FailureReason::Truncated);
    assert_eq!(asked.len(), 1);
    assert!(asked[0].json().get("response_format").is_some());
}

/// platform.claude.com, "Handling stop reasons": an answer that fills the
/// context window ends there with a reason of its own.
#[test]
fn an_answer_that_ends_at_the_context_window_is_never_taken() {
    let stub = HttpStub::start();
    stub.exchange().answer_by(|_| {
        let body = serde_json::json!({
            "content": [{ "type": "text", "text": "1. Wir treffen uns" }],
            "stop_reason": "model_context_window_exceeded",
        });
        Reply::status(200, body.to_string())
    });
    let way = anthropic("claude-haiku-4-5", None, 64_000, 0);
    let settings = way.settings(&stub);
    assert_eq!(
        run_post_process(&settings, "1: Wir treffen uns am Nachmittag."),
        failed(&settings, FailureReason::Truncated)
    );
}

/// A short dictation's request is what it was: one, with the limit it had.
#[test]
fn a_short_dictation_is_asked_for_as_before() {
    let text = dictated(LANGUAGES[0], 1);
    for (effort, limit) in [(None, 4096), (Some("high"), 16000)] {
        let (_, asked) = anthropic("claude-sonnet-5-5", effort, 128_000, 0).post_process(&text);
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].json()["max_tokens"], limit, "{effort:?}");
    }
}

use super::{
    is_blank_transcription, non_blank_post_processed_text, post_process_transcription,
    post_process_within_time_limit, strip_invisible_chars, PostProcessOutcome, SentRequest,
};
use danywhere_core::llm_test_server::{
    http_server, http_server_answering, http_server_calling, Reply,
};
use danywhere_core::post_process_failure::{FailureReason, PostProcessFailure};
use danywhere_core::prompt_frame::IMPROVE_TRANSCRIPTIONS;
use danywhere_core::reply_check::strip_think_block;
use danywhere_core::settings::{get_default_settings, AppSettings};
use std::time::Duration;

// DanyWhere: a post-processing through a DanyWhere server, in a file of
// its own (`actions/tests/through_server.rs`).
mod through_server;
// DanyWhere: the context a request took counts as sent as the request
// goes out (`actions/tests/context_sent.rs`).
mod context_sent;
// DanyWhere: a provider's error answer stays out of the log
// (`actions/tests/log_without_words.rs`).
mod log_without_words;
// DanyWhere: a post-processing that gave no text keeps its step for
// History (`actions/tests/failed_step.rs`).
mod failed_step;
// DanyWhere: an answer that would lose text inserts the text as it was
// (`actions/tests/lost_text.rs`).
mod lost_text;
// DanyWhere: an old entry's kept selection in its redo
// (`actions/tests/kept_selection.rs`).
mod kept_selection;
// DanyWhere: an answer that is only the spoken instruction leaves the text
// as heard (`actions/tests/command_echo.rs`).
mod command_echo;
// DanyWhere: the topics of this file's tests, each in a file of its own
// beside it; the helpers stay here.
// The time limit and the local model's answer limit.
mod time_limits;
// Dictations of up to an hour at providers that keep to an answer limit.
mod long_dictations;
// The word lists and the earlier dictations in the request.
mod context_in_request;
// The effort and the provider's limits.
mod provider_limits;
// The fixed form of the request (`llm_request`).
mod fixed_form;
// The prompt library: the active prompts in one request.
mod prompt_library;
// The setup, the keys and what a reply comes to.
mod setup_and_replies;
// The factory prompt, the run with the settings given and blank replies.
mod processing;
// A kept selection as the last piece of the context.
mod kept_selection_piece;
// The spoken instruction in the request.
mod spoken_instruction;
// What History's step keeps of a post-processing.
mod history_step;
// Anthropic's models at OpenRouter.
mod claude_at_openrouter;

impl PostProcessOutcome {
    /// The text of a post-processing that was done; `None` for any
    /// other outcome.
    fn text(&self) -> Option<&str> {
        match self {
            PostProcessOutcome::Done { text, .. } => Some(text),
            _ => None,
        }
    }
}

// DanyWhere: the shortcuts that sent context up to 0.2.5
// (`send_context`) start no action any more.
#[test]
fn neither_retired_context_shortcut_has_an_action() {
    for id in [
        danywhere_core::send_context::RETIRED_BINDING,
        danywhere_core::send_context::RETIRED_TOGGLE_BINDING,
    ] {
        assert!(!super::ACTION_MAP.contains_key(id), "{id}");
    }
}

/// Settings that run unstructured post-processing against `base_url`.
fn post_process_settings(base_url: &str) -> AppSettings {
    let mut settings = get_default_settings();
    let provider = settings
        .post_process_providers
        .iter_mut()
        .find(|provider| provider.id == settings.post_process_provider_id)
        .expect("the default provider exists");
    provider.base_url = base_url.to_string();
    provider.supports_structured_output = false;
    let provider_id = provider.id.clone();
    settings
        .post_process_models
        .insert(provider_id.clone(), "model".to_string());
    // DanyWhere: the provider needs a key (`post_process_setup`).
    settings
        .post_process_api_keys
        .insert(provider_id, "sk-test".to_string());
    // DanyWhere: the first prompt of the library is the active one.
    settings.post_process_prompt_order =
        danywhere_core::prompt_library::default_order(&settings.post_process_prompts);
    if let Some(first) = settings.post_process_prompt_order.first_mut() {
        first.active = true;
    }
    // DanyWhere: set up through the setup, so a missing part is named
    // as such (`post_process_setup::missing_reason`).
    settings.post_process_setup.finished = true;
    settings
}

/// Answers one chat completion request with `body`, and returns its URL.
fn serve_once(body: &'static str) -> String {
    serve_once_with("200 OK", body)
}

/// DanyWhere: the outcome of a post-processing with `settings` that
/// failed for `reason`.
fn failed(settings: &AppSettings, reason: FailureReason) -> PostProcessOutcome {
    PostProcessOutcome::Failed(PostProcessFailure::new(settings, reason))
}

/// Answers one chat completion request with `status` and `body`, and
/// returns its URL (`llm_test_server::http_server`: only a request below its
/// own path, each connection on a thread of its own).
fn serve_once_with(status: &'static str, body: &'static str) -> String {
    let (url, _requests) = http_server(vec![Reply::whole(status, "application/json", body)]);
    url
}

/// Accepts one request and never answers it, until the returned sender
/// is dropped. Returns the URL and that sender (`llm_test_server`'s
/// `http_server_answering`: only a request below its own path).
fn serve_never() -> (String, std::sync::mpsc::Sender<()>) {
    let (hold, release) = std::sync::mpsc::channel::<()>();
    let release = std::sync::Mutex::new(release);
    let url = http_server_answering(move |_| {
        // Keep the connection open without a reply.
        let _ = release.lock().map(|release| release.recv());
        None
    });
    (url, hold)
}

fn run_post_process(settings: &AppSettings, transcription: &str) -> PostProcessOutcome {
    run_post_process_with(settings, transcription, None)
}

/// DanyWhere: [`run_post_process`] with a spoken instruction.
fn run_post_process_with(
    settings: &AppSettings,
    transcription: &str,
    spoken_instruction: Option<&str>,
) -> PostProcessOutcome {
    danywhere_core::runtime::block_on(post_process_transcription(
        settings,
        transcription,
        spoken_instruction,
        None,
    ))
    .outcome
}

fn marker_block() -> danywhere_core::dictation_context::ContextBlock {
    danywhere_core::dictation_context::ContextBlock {
        text_parts: Vec::new(),
        system: "SYSTEM-MARKER".to_string(),
        legacy: "LEGACY-MARKER".to_string(),
        entry_ids: vec![1],
        earlier: Vec::new(),
        word_replacements: Vec::new(),
        pieces: Vec::new(),
        kept_selection: None,
    }
}

/// Like [`serve_once`], and hands over the request it got, head and body.
fn serve_once_capturing(body: &'static str) -> (String, std::sync::mpsc::Receiver<String>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let url = http_server_calling(
        vec![Reply::whole("200 OK", "application/json", body)],
        move |request| {
            let _ = tx.send(format!("{}\r\n\r\n{}", request.head, request.body));
        },
    );
    (url, rx)
}

// DanyWhere: the effort (`post_process_effort`), on the request that
// leaves the computer.

/// Answers one request per entry of `responses` (status line, body), in
/// turn, and hands over each request's JSON body (`llm_test_server`'s
/// `llm_server`).
fn serve_in_turn(
    responses: Vec<(&'static str, &'static str)>,
) -> (String, std::sync::mpsc::Receiver<serde_json::Value>) {
    danywhere_core::llm_test_server::llm_server(responses)
}

fn settings_with_effort(base_url: &str, effort: &str) -> AppSettings {
    let mut settings = post_process_settings(base_url);
    let provider_id = settings.post_process_provider_id.clone();
    settings
        .post_process_efforts
        .insert(provider_id, effort.to_string());
    settings
}

// DanyWhere (lead, 2026-11-26): a structured request that fails for a
// limit is not sent once more without the schema; only a schema the
// provider doesn't take falls back to the single message.

const OUT_OF_QUOTA: &str = r#"{"error":{"message":"You exceeded your current quota, please check your plan and billing details.","type":"insufficient_quota","param":null,"code":"insufficient_quota"}}"#;
const TOKENS_PER_MINUTE: &str = r#"{"error":{"message":"Rate limit reached for model `openai/gpt-oss-120b` in organization `org_test` service tier `on_demand` on tokens per minute (TPM): Limit 8000, Used 5959, Requested 3039. Please try again in 22.5s.","type":"tokens","code":"rate_limit_exceeded"}}"#;
const PLAN_USED_UP: &str = r#"{"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"You have reached your plan's usage limit."}}"#;
const SCHEMA_REFUSED: &str = r#"{"error":{"message":"Invalid parameter: 'response_format' of type 'json_schema' is not supported with this model.","type":"invalid_request_error","param":"response_format","code":null}}"#;

/// [`post_process_settings`] with structured output.
fn structured_settings(base_url: &str) -> AppSettings {
    let mut settings = post_process_settings(base_url);
    let id = settings.post_process_provider_id.clone();
    if let Some(provider) = settings
        .post_process_providers
        .iter_mut()
        .find(|provider| provider.id == id)
    {
        provider.supports_structured_output = true;
    }
    settings
}

/// DanyWhere: settings that post-process through OpenRouter at
/// `site` (a fake server: requests to `{site}/api/v1/…`), connected
/// through the sign-in on the free tier, with the single message.
fn openrouter_free_settings(site: &str) -> AppSettings {
    let mut settings = post_process_settings(site);
    settings.post_process_provider_id = "openrouter".to_string();
    let provider = settings
        .post_process_providers
        .iter_mut()
        .find(|provider| provider.id == "openrouter")
        .expect("OpenRouter is a provider");
    provider.base_url = format!("{site}/api/v1");
    provider.supports_structured_output = false;
    settings.post_process_models.insert(
        "openrouter".to_string(),
        "nvidia/nemotron-3.5-super-vl:free".to_string(),
    );
    settings
        .post_process_api_keys
        .insert("openrouter".to_string(), "sk-or-v1-test".to_string());
    settings.openrouter_connection =
        Some(danywhere_core::post_process_setup::OpenRouterConnection {
            free_tier: true,
            limit_usd: Some(10.0),
            free_models: vec!["nvidia/nemotron-3.5-super-vl:free".to_string()],
            checked_at: 1_795_300_000,
            paid_only: false,
            free_only: false,
        });
    settings
}

/// OpenRouter's own rate limit, which doesn't say which limit.
const OPENROUTER_RATE_429: &str = r#"{"error":{"code":429,"message":"Rate limit exceeded","metadata":{"error_type":"rate_limit_exceeded"}}}"#;
/// A free model busy at its provider (2026-11-26).
const OPENROUTER_BUSY_429: &str = r#"{"error":{"message":"Provider returned error","code":429,"metadata":{"raw":"nvidia/nemotron-3.5-super-vl:free is temporarily rate-limited upstream.","provider_name":"Nvidia","limit_source":"upstream_provider_shared_pool"}}}"#;
/// `GET /api/v1/key` with no free request left today, and with some.
const KEY_NONE_LEFT: &str = r#"{"data":{"label":"sk-or-v1-abc...xyz","limit":10,"limit_remaining":10,"usage":0,"is_free_tier":true,"free_model_daily_requests":{"used":50,"limit":50,"remaining":0}}}"#;
const KEY_SOME_LEFT: &str = r#"{"data":{"label":"sk-or-v1-abc...xyz","limit":10,"limit_remaining":10,"usage":0,"is_free_tier":true,"free_model_daily_requests":{"used":43,"limit":50,"remaining":7}}}"#;

// DanyWhere: the fixed frame (`prompt_frame`), checked on the request
// that leaves the computer.

const POLISHED: &str = r#"{"choices":[{"message":{"content":"polished"}}]}"#;
const POLISHED_STRUCTURED: &str =
    r#"{"choices":[{"message":{"content":"{\"parts\":[\"polished\"]}"}}]}"#;
/// [`POLISHED_STRUCTURED`] after the schema of a prompt with `${output}`,
/// which brings its own form along (`prompt_frame`).
const POLISHED_IN_ITS_FIELD: &str =
    r#"{"choices":[{"message":{"content":"{\"transcription\":\"polished\"}"}}]}"#;

/// [`post_process_settings`] with `prompt` as the active prompt's text.
fn settings_with_prompt(base_url: &str, prompt: &str, structured: bool) -> AppSettings {
    let mut settings = post_process_settings(base_url);
    settings.post_process_prompts[0].prompt = prompt.to_string();
    for provider in settings.post_process_providers.iter_mut() {
        provider.supports_structured_output = structured;
    }
    settings
}

/// Post-processes `transcription` and returns the request's messages as
/// (role, content).
fn sent_messages(
    prompt: &str,
    structured: bool,
    transcription: &str,
    context: Option<&danywhere_core::dictation_context::ContextBlock>,
) -> Vec<(String, String)> {
    sent_messages_with(prompt, structured, transcription, None, context)
}

/// DanyWhere: [`sent_messages`] with a spoken instruction.
fn sent_messages_with(
    prompt: &str,
    structured: bool,
    transcription: &str,
    spoken_instruction: Option<&str>,
    context: Option<&danywhere_core::dictation_context::ContextBlock>,
) -> Vec<(String, String)> {
    let (url, request) = serve_once_capturing(if !structured {
        POLISHED
    } else if danywhere_core::prompt_frame::uses_output_placeholder(prompt) {
        POLISHED_IN_ITS_FIELD
    } else {
        POLISHED_STRUCTURED
    });
    let settings = settings_with_prompt(&url, prompt, structured);
    let outcome = danywhere_core::runtime::block_on(post_process_transcription(
        &settings,
        transcription,
        spoken_instruction,
        context,
    ))
    .outcome;
    assert_eq!(outcome.text(), Some("polished"));
    let request = request.recv_timeout(Duration::from_secs(5)).unwrap();
    let body = &request[request.find("\r\n\r\n").unwrap() + 4..];
    let json: serde_json::Value = serde_json::from_str(body).unwrap();
    json["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["role"].as_str().unwrap().to_string(),
                m["content"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn message(role: &str, content: &str) -> (String, String) {
    (role.to_string(), content.to_string())
}

/// The messages the fixed form (`llm_request`) sends for `prompt` and
/// `text`: one message without a schema, a system part and a message
/// with one.
fn fixed_messages(
    prompt: &str,
    structured: bool,
    text: &str,
    said: Option<&str>,
    block: Option<&danywhere_core::dictation_context::ContextBlock>,
) -> Vec<(String, String)> {
    let settings = settings_with_prompt("http://127.0.0.1:9", prompt, structured);
    let (system, user, one_message) = form_of(&settings, text, said, block);
    if structured {
        vec![message("system", &system), message("user", &user)]
    } else {
        vec![message("user", &one_message)]
    }
}

// DanyWhere: the prompt library (`prompt_library`): all active prompts
// go in one request, in their order.

/// [`post_process_settings`] with `prompts` (id, name, text) as the
/// library and `order` (id, active) as the profile's order.
fn settings_with_library(
    base_url: &str,
    prompts: &[(&str, &str, &str)],
    order: &[(&str, bool)],
) -> AppSettings {
    let mut settings = post_process_settings(base_url);
    settings.post_process_prompts = prompts
        .iter()
        .map(|(id, name, text)| danywhere_core::settings::LLMPrompt {
            id: id.to_string(),
            name: name.to_string(),
            prompt: text.to_string(),
        })
        .collect();
    settings.post_process_prompt_order = order
        .iter()
        .map(|(id, active)| danywhere_core::prompt_library::PromptOrderEntry::new(id, *active))
        .collect();
    settings
}

/// The messages of the one request `settings` makes for "hello".
fn messages_of(
    settings: &AppSettings,
    request: std::sync::mpsc::Receiver<String>,
) -> Vec<(String, String)> {
    let outcome = run_post_process(settings, "hello");
    assert_eq!(outcome.text(), Some("polished"));
    let request = request.recv_timeout(Duration::from_secs(5)).unwrap();
    let body = &request[request.find("\r\n\r\n").unwrap() + 4..];
    let json: serde_json::Value = serde_json::from_str(body).unwrap();
    json["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["role"].as_str().unwrap().to_string(),
                m["content"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

const LIBRARY: [(&str, &str, &str); 3] = [
    ("a", "Diktat", "Clean it up."),
    ("b", "Absätze", "Add paragraphs."),
    ("c", "Mail", "Make an email of it."),
];

/// `settings` (from [`post_process_settings`]) post-processing with the
/// custom provider at the same address, with the same model, no key.
fn on_own_server(mut settings: AppSettings) -> AppSettings {
    let from = settings
        .active_post_process_provider()
        .cloned()
        .expect("a provider");
    let custom = settings
        .post_process_provider_mut("custom")
        .expect("the custom provider");
    custom.base_url = from.base_url;
    custom.supports_structured_output = false;
    settings.post_process_provider_id = "custom".to_string();
    settings
        .post_process_models
        .insert("custom".to_string(), "model".to_string());
    settings
}

/// `process_transcription_with_settings` with `settings`; the context is
/// answered with `block`. Also returns the instructions it was asked
/// for.
fn process_with(
    settings: &AppSettings,
    transcription: &str,
    post_process: bool,
    block: Option<danywhere_core::dictation_context::ContextBlock>,
) -> (
    danywhere_core::post_processing::ProcessedTranscription,
    Vec<String>,
) {
    process_with_instruction(settings, transcription, None, post_process, block)
}

/// DanyWhere: [`process_with`] with a spoken instruction.
fn process_with_instruction(
    settings: &AppSettings,
    transcription: &str,
    spoken_instruction: Option<&str>,
    post_process: bool,
    block: Option<danywhere_core::dictation_context::ContextBlock>,
) -> (
    danywhere_core::post_processing::ProcessedTranscription,
    Vec<String>,
) {
    process_in_language(
        settings,
        transcription,
        spoken_instruction,
        post_process,
        None,
        block,
    )
}

/// DanyWhere: [`process_with_instruction`] for a dictation the speech
/// recognition heard in `language`.
fn process_in_language(
    settings: &AppSettings,
    transcription: &str,
    spoken_instruction: Option<&str>,
    post_process: bool,
    language: Option<&str>,
    block: Option<danywhere_core::dictation_context::ContextBlock>,
) -> (
    danywhere_core::post_processing::ProcessedTranscription,
    Vec<String>,
) {
    let asked = std::sync::Mutex::new(Vec::new());
    let processed = danywhere_core::runtime::block_on(super::process_transcription_with_settings(
        None,
        settings,
        transcription,
        spoken_instruction,
        post_process,
        language,
        |instructions| {
            asked.lock().unwrap().push(instructions.to_string());
            block
        },
    ));
    (processed, asked.into_inner().unwrap())
}

/// DanyWhere: settings that post-process with DanyWhere's local model
/// `model`, its file on disk, the factory prompt active.
fn local_model_settings(model: &str) -> AppSettings {
    use crate::local_llm::{BASE_URL, PROVIDER_ID};
    let mut settings = post_process_settings("http://127.0.0.1:1");
    if settings.post_process_provider(PROVIDER_ID).is_none() {
        let mut local = settings
            .active_post_process_provider()
            .cloned()
            .expect("the default provider");
        local.id = PROVIDER_ID.to_string();
        local.base_url = BASE_URL.to_string();
        settings.post_process_providers.push(local);
    }
    settings.post_process_provider_id = PROVIDER_ID.to_string();
    settings
        .post_process_models
        .insert(PROVIDER_ID.to_string(), model.to_string());
    settings.post_process_prompt_order =
        vec![danywhere_core::prompt_library::PromptOrderEntry::new(
            "default_improve_transcriptions",
            true,
        )];
    settings.local_models = danywhere_core::post_process_setup::LocalModels::fixed(true);
    settings
}

/// Never contacted: nothing listens there.
const NOWHERE: &str = "http://127.0.0.1:9";

// DanyWhere: the selection an entry from a build before kept, which a redo
// sends as the last piece of the context with its application
// (`dictation_context::redo_query`), checked on the request that leaves the
// computer: no request names `selected_text` any more.

const COFFEE: &str = "Hättest du nächste Woche Zeit für einen Kaffee? Dienstag oder Donnerstag?";
const CURT: &str = "Die Unterlagen fehlen immer noch. Schick sie mir bis morgen, sonst kann ich den Antrag nicht abgeben.";

/// The context block of one piece `text` from `app`, without earlier
/// dictations, as a redo builds it for a kept selection
/// (`collected_context::context_found_with_pieces`).
fn piece_block(app: Option<&str>, text: &str) -> danywhere_core::dictation_context::ContextBlock {
    danywhere_core::collected_context::with_pieces(
        None,
        vec![danywhere_core::collected_context::ContextPiece {
            text: text.to_string(),
            app: app.map(str::to_string),
        }],
        "",
        None,
    )
    .expect("a block")
}

/// The block of a dictation `spoken` with the text piece `piece` after it,
/// two parts of the text.
fn two_parts_block(spoken: &str, piece: &str) -> danywhere_core::dictation_context::ContextBlock {
    use danywhere_core::context_collection::{PartKind, TextPart};
    danywhere_core::collected_context::with_text_parts(
        None,
        vec![
            TextPart {
                kind: PartKind::Spoken,
                text: spoken.to_string(),
            },
            TextPart {
                kind: PartKind::Piece { app: None },
                text: piece.to_string(),
            },
        ],
    )
    .expect("a block")
}

// DanyWhere: the spoken instruction (`prompt_frame`, qa note
// 2026-11-26_1720), checked on the request that leaves the computer.

const SAID: &str = "übersetze das ins Polnische";

/// The block [`SAID`] gives in a request with a prompt with `${output}`,
/// which keeps its own form.
fn said_block() -> String {
    danywhere_core::prompt_frame::with_spoken_instruction("", Some(SAID))
        .trim_start()
        .to_string()
}

/// The section of the spoken instruction [`SAID`] in the system part of
/// `settings`' request for `text`, as History keeps it.
fn spoken_section_of(settings: &AppSettings, text: &str) -> String {
    let (system, _, _) = form_of(settings, text, Some(SAID), None);
    danywhere_core::llm_request::spoken_section(&system)
        .expect("its section")
        .to_string()
}

/// The messages of a request sent for `settings`, as (role, content).
fn messages_in(request: &str) -> Vec<(String, String)> {
    let body = &request[request.find("\r\n\r\n").unwrap() + 4..];
    let json: serde_json::Value = serde_json::from_str(body).unwrap();
    json["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["role"].as_str().unwrap().to_string(),
                m["content"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

/// Two active prompts, a word list and the context block, as in the
/// note's example of a request, sent in one message or with a system
/// prompt: the settings and the messages that went out.
fn messages_of_the_example(structured: bool) -> (AppSettings, Vec<(String, String)>) {
    let (url, request) = serve_once_capturing(if structured {
        POLISHED_STRUCTURED
    } else {
        POLISHED
    });
    let mut settings = settings_with_library(&url, &LIBRARY, &[("a", true), ("b", true)]);
    for provider in settings.post_process_providers.iter_mut() {
        provider.supports_structured_output = structured;
    }
    // Only a term near the text goes along (`known_terms_choice`).
    settings.custom_words = vec!["BeThLi".to_string(), "Mareck".to_string()];
    let outcome = danywhere_core::runtime::block_on(post_process_transcription(
        &settings,
        "hallo Marek",
        Some(SAID),
        Some(&marker_block()),
    ))
    .outcome;
    assert_eq!(outcome.text(), Some("polished"));
    let messages = messages_in(&request.recv_timeout(Duration::from_secs(5)).unwrap());
    (settings, messages)
}

/// Fails unless each of `parts` is in `text`, in this order.
fn assert_in_order(text: &str, parts: &[&str]) {
    let mut last = 0;
    for part in parts {
        let at = text[last..]
            .find(part)
            .unwrap_or_else(|| panic!("{part:?} missing or out of order in {text}"));
        last += at + part.len();
    }
}

// DanyWhere (review of 2026-11-26, finding 2): in a profile without an
// active prompt a spoken instruction works alone, from the fixed frame
// and its block (F4 i, F5 i); without one it stays "no prompt".

/// [`post_process_settings`] at `base_url` with no prompt active, sent
/// in one message or with a system prompt.
fn without_an_active_prompt(base_url: &str, structured: bool) -> AppSettings {
    let mut settings = settings_with_library(
        base_url,
        &LIBRARY,
        &[("a", false), ("b", false), ("c", false)],
    );
    for provider in settings.post_process_providers.iter_mut() {
        provider.supports_structured_output = structured;
    }
    settings
}

/// The messages of the one request a profile without an active prompt
/// makes for `transcription` with the spoken instruction [`SAID`].
fn instructed_messages(structured: bool, transcription: &str) -> Vec<(String, String)> {
    let (url, request) = serve_once_capturing(if structured {
        POLISHED_STRUCTURED
    } else {
        POLISHED
    });
    let settings = without_an_active_prompt(&url, structured);
    assert_eq!(
        run_post_process_with(&settings, transcription, Some(SAID)).text(),
        Some("polished")
    );
    messages_in(&request.recv_timeout(Duration::from_secs(5)).unwrap())
}

// DanyWhere (user, 2026-12-06): History's ✨ step keeps the request word
// for word as it went out, so "Show what was sent" shows all of it: the
// frame, the prompts in their tags, the known terms, the context, the
// spoken instruction and the transcript in its tags.

/// The example of [`messages_of_the_example`] at `url`: two active
/// prompts and a word list, sent with a system prompt or in one message.
fn example_settings(url: &str, structured: bool) -> AppSettings {
    let mut settings = settings_with_library(url, &LIBRARY, &[("a", true), ("b", true)]);
    for provider in settings.post_process_providers.iter_mut() {
        provider.supports_structured_output = structured;
    }
    // Only a term near the text goes along (`known_terms_choice`).
    settings.custom_words = vec!["BeThLi".to_string(), "Mareck".to_string()];
    settings
}

/// The request the fixed form makes of a dictation `text` with `settings`'
/// prompts and word lists, `said` and `block`'s earlier dictations and
/// pieces: the system part and the message with a schema, and the one
/// message without (`llm_request`).
fn form_of(
    settings: &AppSettings,
    text: &str,
    said: Option<&str>,
    block: Option<&danywhere_core::dictation_context::ContextBlock>,
) -> (String, String, String) {
    use danywhere_core::llm_request::{self, Answering, Contents, Part, PartKind};
    let prompts: Vec<String> = danywhere_core::prompt_library::requested(settings)
        .iter()
        .map(|prompt| prompt.prompt.clone())
        .collect();
    let mut parts = Vec::new();
    if !text.trim().is_empty() {
        parts.push(Part {
            kind: PartKind::Spoken,
            text,
        });
    }
    let pieces = block.map_or_else(Vec::new, |block| block.pieces.clone());
    // The terms near the parts and the spoken instruction, as the flow
    // chooses them.
    let texts: Vec<&str> = parts.iter().map(|part| part.text).chain(said).collect();
    let terms = danywhere_core::known_terms_choice::chosen(
        &danywhere_core::word_lists::merged_vocabulary(settings),
        &texts,
    );
    let contents = Contents {
        id: llm_request::id_of(settings),
        prompts: &prompts,
        terms: &terms,
        replaced: block.map_or(&[], |block| block.word_replacements.as_slice()),
        earlier: block.map_or(&[], |block| block.earlier.as_slice()),
        parts: &parts,
        last_text: &[],
        pieces: &pieces,
        instruction: said,
    };
    let (system, user) = llm_request::build(&contents, Answering::Entries);
    (
        system,
        user,
        llm_request::one_message(&contents, Answering::Text),
    )
}

/// A block with an earlier dictation, as History gives it for entry 1.
fn earlier_block() -> danywhere_core::dictation_context::ContextBlock {
    danywhere_core::dictation_context::ContextBlock {
        earlier: vec!["Gestern schrieb Marek.".to_string()],
        ..marker_block()
    }
}

/// `messages` with the spoken instruction's block moved from its place
/// right before the transcript to right after the prompts, before the
/// known terms and the context block: the other place the probe
/// compared, where the note had first put it.
fn with_block_after_the_prompts(messages: &mut [serde_json::Value]) {
    let open = "\n\n<spoken_instruction>\n";
    let close = "</spoken_instruction>";
    let index = messages
        .iter()
        .position(|m| {
            m["content"]
                .as_str()
                .is_some_and(|content| content.contains(open))
        })
        .expect("a message with the block");
    let content = messages[index]["content"].as_str().unwrap().to_string();
    let start = content.find(open).unwrap();
    let end = content.find(close).unwrap() + close.len();
    let block = &content[start + 2..end];
    let rest = format!("{}{}", &content[..start], &content[end..]);
    let after_prompts = ["\n\n<known_terms>", "\n\nContext: The following texts"]
        .iter()
        .filter_map(|marker| rest.find(marker))
        .min()
        .unwrap_or(start);
    let moved = format!(
        "{}\n\n{block}{}",
        &rest[..after_prompts],
        &rest[after_prompts..]
    );
    messages[index]["content"] = serde_json::Value::String(moved);
}

#[test]
fn every_default_shortcut_has_an_action() {
    for id in danywhere_core::settings::get_default_settings()
        .bindings
        .keys()
    {
        assert!(
            super::ACTION_MAP.contains_key(id),
            "no action for default shortcut '{id}'"
        );
    }
}

#[test]
fn blank_transcription_is_detected() {
    assert!(is_blank_transcription(""));
    assert!(is_blank_transcription("   "));
    assert!(is_blank_transcription("\t\n  \r\n"));
}

#[test]
fn non_blank_transcription_is_kept() {
    assert!(!is_blank_transcription("hello"));
    assert!(!is_blank_transcription("  hello  "));
}

#[test]
fn blank_post_processed_text_is_rejected() {
    for text in ["", "   ", "\t\n\r\n", "\u{00A0}\u{2003}"] {
        assert_eq!(non_blank_post_processed_text(text.to_string()), None);
    }
}

#[test]
fn cleaned_empty_post_processed_text_is_rejected() {
    for text in [
        "\u{200B}\u{200C}\u{200D}\u{FEFF}",
        "<think>reasoning only</think>",
        "<think>reasoning only</think>\n\u{200B} ",
    ] {
        let text = strip_invisible_chars(strip_think_block(text));
        assert_eq!(non_blank_post_processed_text(text), None);
    }
}

#[test]
fn non_blank_post_processed_text_is_preserved() {
    for text in ["Cleaned text.", "  정리된 문장입니다.\n", "0"] {
        assert_eq!(
            non_blank_post_processed_text(text.to_string()),
            Some(text.to_string())
        );
    }
}

#[test]
fn leading_think_block_is_stripped() {
    assert_eq!(
        strip_think_block("<think>pondering...</think>Cleaned text."),
        "Cleaned text."
    );
    assert_eq!(
        strip_think_block("  \n<think>multi\nline</think>\n  Cleaned text."),
        "Cleaned text."
    );
}

#[test]
fn content_without_think_block_is_unchanged() {
    assert_eq!(strip_think_block("Cleaned text."), "Cleaned text.");
    assert_eq!(
        strip_think_block("Mentions <think> mid-sentence."),
        "Mentions <think> mid-sentence."
    );
    // Unclosed block: leave untouched rather than guess
    assert_eq!(
        strip_think_block("<think>never closed"),
        "<think>never closed"
    );
}

// DanyWhere: Anthropic's models at OpenRouter are asked as at Anthropic
// (`claude_at_openrouter`): one message with everything in it, no system
// message, no schema, and nothing about thinking unless the profile chose
// an effort. Every other model there is asked as before.

/// Settings that post-process with `model` at OpenRouter at `url`, with a
/// key entered by hand (nothing added to the request), OpenRouter taking
/// the schema as the factory says, and the prompt "Fix the grammar.".
fn openrouter_settings(url: &str, model: &str) -> AppSettings {
    let mut settings = settings_with_prompt(url, "Fix the grammar.", true);
    settings.post_process_provider_id = "openrouter".to_string();
    let openrouter = settings
        .post_process_providers
        .iter_mut()
        .find(|provider| provider.id == "openrouter")
        .expect("OpenRouter is a provider");
    openrouter.base_url = url.to_string();
    settings
        .post_process_models
        .insert("openrouter".to_string(), model.to_string());
    settings
        .post_process_api_keys
        .insert("openrouter".to_string(), "sk-or-v1-test".to_string());
    settings.openrouter_connection = None;
    settings
}

/// The JSON body of the one request a post-processing of "hello" with
/// `settings` sends, answered with `answer`.
fn openrouter_body(
    settings: impl Fn(&str) -> AppSettings,
    answer: &'static str,
) -> serde_json::Value {
    let (url, bodies) = serve_in_turn(vec![("200 OK", answer)]);
    let settings = settings(&url);
    assert_eq!(
        run_post_process(&settings, "hello").text(),
        Some("polished")
    );
    let body = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(
        bodies.recv_timeout(Duration::from_millis(200)).is_err(),
        "a second request"
    );
    body
}

/// The one message the fixed form sends for "hello" to a provider without
/// a schema (`fixed_messages`).
fn the_one_message() -> serde_json::Value {
    let messages = fixed_messages("Fix the grammar.", false, "hello", None, None);
    assert_eq!(messages.len(), 1);
    serde_json::json!([{"role": "user", "content": messages[0].1}])
}

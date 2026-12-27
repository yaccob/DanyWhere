use super::*;
use danywhere_core::dictation_context::context_from_parts;
use danywhere_core::post_process_job::{JobContext, JobPrompt};
use danywhere_core::runtime::block_on;
use danywhere_core::settings::LOCAL_MODEL_PROVIDER_ID;
use std::collections::VecDeque;
use std::sync::Mutex;

mod allocated;
mod collected;
mod command_echo;
mod context_names;
mod earlier_numbers;
mod last_text;
mod memory;
mod noted;
mod parts;
mod prompt_along;
mod reach;
mod request_fragment;
mod request_path;
mod self_talk;
mod terms;
mod unanswered;
mod unchanged;

/// What a model was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Asked {
    Structured {
        system: String,
        user: String,
        answer_limit: Option<u64>,
    },
    Single {
        message: String,
        answer_limit: Option<u64>,
    },
}

/// A model that answers what a test scripted, in turn, and keeps what
/// it was asked.
struct Scripted {
    provider: &'static str,
    structured: bool,
    answers: Mutex<VecDeque<Result<Answer, AskError>>>,
    asked: Mutex<Vec<Asked>>,
    /// The schemas of its structured requests, in turn.
    schemas: Mutex<Vec<serde_json::Value>>,
    /// How long it takes over each answer.
    takes: Duration,
    /// Its requests carry every term (`Model::every_term`).
    every_term: bool,
    /// What the flow told it couldn't be used (`Model::answer_unusable`).
    unusable: Mutex<Vec<String>>,
}

impl Scripted {
    fn new(
        provider: &'static str,
        structured: bool,
        answers: Vec<Result<Answer, AskError>>,
    ) -> Self {
        Self {
            provider,
            structured,
            answers: Mutex::new(answers.into()),
            asked: Mutex::new(Vec::new()),
            schemas: Mutex::new(Vec::new()),
            takes: Duration::ZERO,
            every_term: false,
            unusable: Mutex::new(Vec::new()),
        }
    }

    /// The same, asked with every term of the word lists, not only those
    /// near the text.
    fn with_every_term(self) -> Self {
        Self {
            every_term: true,
            ..self
        }
    }

    fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }

    fn schemas(&self) -> Vec<serde_json::Value> {
        self.schemas.lock().unwrap().clone()
    }

    fn unusable(&self) -> Vec<String> {
        self.unusable.lock().unwrap().clone()
    }

    async fn answer(&self, asked: Asked) -> Result<Answer, AskError> {
        self.asked.lock().unwrap().push(asked);
        if !self.takes.is_zero() {
            tokio::time::sleep(self.takes).await;
        }
        self.answers
            .lock()
            .unwrap()
            .pop_front()
            .expect("an answer scripted for every request")
    }
}

impl Model for Scripted {
    fn provider_id(&self) -> &str {
        self.provider
    }

    fn structured(&self) -> bool {
        self.structured
    }

    fn every_term(&self) -> bool {
        self.every_term
    }

    fn answer_unusable(&self, answer: &str) {
        self.unusable.lock().unwrap().push(answer.to_string());
    }

    async fn ask_structured(
        &self,
        system: String,
        user: String,
        schema: serde_json::Value,
        answer_limit: Option<u64>,
    ) -> Result<Answer, AskError> {
        self.schemas.lock().unwrap().push(schema);
        self.answer(Asked::Structured {
            system,
            user,
            answer_limit,
        })
        .await
    }

    async fn ask(&self, message: String, answer_limit: Option<u64>) -> Result<Answer, AskError> {
        self.answer(Asked::Single {
            message,
            answer_limit,
        })
        .await
    }
}

const CLEAN: &str = "Correct the punctuation.";
const SPOKEN: &str = "heute ist ein schöner tag";
const WRITTEN: &str = "Heute ist ein schöner Tag.";

/// An answer after the schema, with `text` as its one entry.
fn json(text: &str) -> Result<Answer, AskError> {
    entries(&[text])
}

/// An answer after the schema with `texts` as its entries.
fn entries(texts: &[&str]) -> Result<Answer, AskError> {
    Ok(Answer {
        content: Some(serde_json::json!({ llm_request::PARTS_FIELD: texts }).to_string()),
        effort_ignored: false,
        form: AnswerForm::Json,
    })
}

/// An answer after the old schema of a prompt with `${output}`, with
/// `text` in its field.
fn json_field(text: &str) -> Result<Answer, AskError> {
    Ok(Answer {
        content: Some(serde_json::json!({ TRANSCRIPTION_FIELD: text }).to_string()),
        effort_ignored: false,
        form: AnswerForm::Json,
    })
}

/// The id the tests' requests carry.
const ID: &str = "t3st1d";

/// [`CLEAN`] as the prompts of a request.
fn clean_prompts() -> &'static [String] {
    static PROMPTS: std::sync::LazyLock<Vec<String>> =
        std::sync::LazyLock::new(|| vec![CLEAN.to_string()]);
    &PROMPTS
}

/// An answer that is the text itself.
fn text(text: &str) -> Result<Answer, AskError> {
    Ok(Answer {
        content: Some(text.to_string()),
        effort_ignored: false,
        form: AnswerForm::Text,
    })
}

fn nothing() -> Result<Answer, AskError> {
    Ok(Answer {
        content: None,
        effort_ignored: false,
        form: AnswerForm::Json,
    })
}

/// A dictation with the one prompt [`CLEAN`] and nothing else.
fn dictation(text: &str) -> Request<'_> {
    Request {
        text,
        instruction: None,
        instructions: CLEAN,
        prompts: clean_prompts(),
        id: ID,
        known_terms: &[],
        context: None,
        time_limit: None,
    }
}

/// The fixed form of a dictation `text` with [`CLEAN`] and nothing
/// else.
fn spoken_form(text: &str, answering: llm_request::Answering) -> (String, String) {
    let parts = [llm_request::Part {
        kind: llm_request::PartKind::Spoken,
        text,
    }];
    llm_request::build(
        &llm_request::Contents {
            id: ID,
            prompts: clean_prompts(),
            terms: &[],
            replaced: &[],
            earlier: &[],
            parts: &parts,
            last_text: &[],
            pieces: &[],
            instruction: None,
        },
        answering,
    )
}

fn done(outcome: Outcome) -> Done {
    match outcome {
        Outcome::Done(done) => done,
        other => panic!("no text came back: {other:?}"),
    }
}

fn structured(asked: &[Asked], at: usize) -> (String, String) {
    match &asked[at] {
        Asked::Structured { system, user, .. } => (system.clone(), user.clone()),
        other => panic!("not asked with a schema: {other:?}"),
    }
}

fn single(asked: &[Asked], at: usize) -> String {
    match &asked[at] {
        Asked::Single { message, .. } => message.clone(),
        other => panic!("not asked as one message: {other:?}"),
    }
}

#[test]
fn a_dictation_goes_out_in_the_fixed_frame_and_its_text_comes_back() {
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    let done = done(block_on(run(&dictation(SPOKEN), &model)));
    assert_eq!(done.text, WRITTEN);
    let (system, user) = spoken_form(SPOKEN, llm_request::Answering::Entries);
    assert!(system.contains(CLEAN), "{system}");
    assert!(user.contains(SPOKEN), "{user}");
    assert_eq!(
        model.asked(),
        vec![Asked::Structured {
            system: system.clone(),
            user: user.clone(),
            answer_limit: None
        }]
    );
    assert_eq!(
        done.request,
        SentRequest {
            system: Some(system),
            user,
            context_entry_ids: Vec::new()
        }
    );
    assert_eq!(done.prompt, CLEAN);
    assert!(!done.effort_refused);
}

/// Anthropic gets everything in one message without a system part,
/// as before the fixed form (user, 2026-12-16: with a system part
/// Haiku did worse); with an instruction and several parts the
/// message asks for an empty line between two parts, the list's
/// request never does.
#[test]
fn anthropic_gets_one_message_that_keeps_several_parts_apart() {
    const KEEP_APART: &str = "Where the command keeps the parts apart, as translating them does, put an empty line between two parts.";
    const SAID: &str = "übersetz das ins Englische";
    use danywhere_core::context_collection::{PartKind, TextPart};
    let block = ContextBlock {
        text_parts: vec![
            TextPart {
                kind: PartKind::Spoken,
                text: SPOKEN.to_string(),
            },
            TextPart {
                kind: PartKind::Piece {
                    app: Some("Mail".to_string()),
                },
                text: "Der markierte Satz.".to_string(),
            },
        ],
        system: String::new(),
        legacy: String::new(),
        entry_ids: Vec::new(),
        earlier: Vec::new(),
        word_replacements: Vec::new(),
        pieces: Vec::new(),
        kept_selection: None,
    };
    let request = Request {
        instruction: Some(SAID),
        context: Some(&block),
        ..dictation(SPOKEN)
    };
    let model = Scripted::new("anthropic", false, vec![text(WRITTEN)]);
    let done = done(block_on(run(&request, &model)));
    assert_eq!(done.text, WRITTEN);
    let message = single(&model.asked(), 0);
    let parts = [
        llm_request::Part {
            kind: llm_request::PartKind::Spoken,
            text: SPOKEN,
        },
        llm_request::Part {
            kind: llm_request::PartKind::Selected { app: Some("Mail") },
            text: "Der markierte Satz.",
        },
    ];
    let contents = llm_request::Contents {
        id: ID,
        prompts: clean_prompts(),
        terms: &[],
        replaced: &[],
        earlier: &[],
        parts: &parts,
        last_text: &[],
        pieces: &[],
        instruction: Some(SAID),
    };
    assert_eq!(
        message,
        llm_request::one_message(&contents, llm_request::Answering::Text)
    );
    assert!(
        message.contains(&format!("{KEEP_APART} Decide silently before you answer.")),
        "{message}"
    );
    assert_eq!(done.request.system, None);
    // The same request to a model with a schema: the list, without it.
    let model = Scripted::new(
        "openai",
        true,
        vec![entries(&[WRITTEN, "The marked sentence."])],
    );
    done_text(block_on(run(&request, &model)));
    let (system, user) = structured(&model.asked(), 0);
    assert!(
        !system.contains(KEEP_APART) && !user.contains(KEEP_APART),
        "{system}"
    );
}

#[test]
fn a_model_that_takes_no_schema_gets_one_message() {
    let model = Scripted::new("anthropic", false, vec![text(WRITTEN)]);
    let done = done(block_on(run(&dictation(SPOKEN), &model)));
    assert_eq!(done.text, WRITTEN);
    let asked = model.asked();
    assert_eq!(asked.len(), 1);
    let message = single(&asked, 0);
    assert!(message.contains(CLEAN), "{message}");
    assert!(message.contains(SPOKEN), "{message}");
    assert_eq!(
        done.request,
        SentRequest {
            system: None,
            user: message,
            context_entry_ids: Vec::new()
        }
    );
}

#[test]
fn a_request_whose_schema_was_not_taken_is_asked_again_as_one_message() {
    let model = Scripted::new(
        "custom",
        true,
        vec![
            Err(AskError::Failed(FailureReason::Status(400))),
            text(WRITTEN),
        ],
    );
    let done = done(block_on(run(&dictation(SPOKEN), &model)));
    assert_eq!(done.text, WRITTEN);
    let asked = model.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    structured(&asked, 0);
    // History keeps the request that gave the text.
    assert_eq!(done.request.system, None);
    assert_eq!(done.request.user, single(&asked, 1));
}

#[test]
fn a_reason_the_one_message_would_meet_too_is_not_asked_again() {
    for reason in [
        FailureReason::TooLongForLocalModel,
        FailureReason::PlanLimit,
        FailureReason::FreeBusy,
        FailureReason::FreeDailyLimit,
        FailureReason::NoCredit,
        FailureReason::KeyLimit,
        FailureReason::RateLimited,
        FailureReason::SignInExpired,
        FailureReason::PlanNotEligible,
    ] {
        assert!(ends_without_fallback(&reason), "{reason:?}");
        let model = Scripted::new(
            "openrouter",
            true,
            vec![Err(AskError::Failed(reason.clone()))],
        );
        assert_eq!(
            block_on(run(&dictation(SPOKEN), &model)),
            Outcome::Failed(reason)
        );
        assert_eq!(model.asked().len(), 1);
    }
    assert!(!ends_without_fallback(&FailureReason::Status(400)));
    assert!(!ends_without_fallback(&FailureReason::Unavailable));
    // A model that can't answer at all isn't asked again either, whatever
    // the reason.
    let model = Scripted::new(
        "apple_intelligence",
        true,
        vec![Err(AskError::Final(FailureReason::Unavailable))],
    );
    assert_eq!(
        block_on(run(&dictation(SPOKEN), &model)),
        Outcome::Failed(FailureReason::Unavailable)
    );
    assert_eq!(model.asked().len(), 1);
}

#[test]
fn the_one_message_s_failure_is_the_post_processing_s() {
    let model = Scripted::new(
        "anthropic",
        false,
        vec![Err(AskError::Failed(FailureReason::KeyRefused))],
    );
    assert_eq!(
        block_on(run(&dictation(SPOKEN), &model)),
        Outcome::Failed(FailureReason::KeyRefused)
    );
    // After a schema that wasn't taken, too.
    let model = Scripted::new(
        "custom",
        true,
        vec![
            Err(AskError::Failed(FailureReason::Status(400))),
            Err(AskError::Failed(FailureReason::Unreachable)),
        ],
    );
    assert_eq!(
        block_on(run(&dictation(SPOKEN), &model)),
        Outcome::Failed(FailureReason::Unreachable)
    );
    assert_eq!(model.asked().len(), 2);
}

/// How the providers' client and the app's start of the local model
/// word the failures of a request to it (`client.rs`, `helper.rs`, the
/// app's `local_llm`), with the reason the flow is told: the one
/// `classify_provider_error` gives, as the app and the server find it.
fn local_failure(error: &str) -> AskError {
    AskError::Failed(
        danywhere_core::post_process_failure::classify_provider_error(
            LOCAL_MODEL_PROVIDER_ID,
            error,
            true,
        ),
    )
}

// A failure the one message would meet as well: the helper that didn't
// start, a file that goes, no connection, the helper's own error, a
// timeout. Each was asked twice, and the helper started twice.
#[test]
fn the_local_model_that_can_t_run_is_asked_once() {
    for (error, reason) in [
        (
            "The local model's server ended while it was loading",
            FailureReason::Other(
                "The local model's server ended while it was loading".to_string(),
            ),
        ),
        (
            "The local model's server did not answer within 1 s",
            FailureReason::Other(
                "The local model's server did not answer within 1 s".to_string(),
            ),
        ),
        (
            "The local model is being deleted or was deleted",
            FailureReason::Other(
                "The local model is being deleted or was deleted".to_string(),
            ),
        ),
        (
            "HTTP request failed (kind: request, connect, url: http://127.0.0.1:9/v1/chat/completions): caused by: error sending request -> client error (Connect) -> tcp connect error -> Connection refused (os error 111)",
            FailureReason::Unreachable,
        ),
        (
            "API request failed with status 500 Internal Server Error: ",
            FailureReason::Status(500),
        ),
        (
            "API request failed with status 503 Service Unavailable: {}",
            FailureReason::Status(503),
        ),
        (
            "HTTP request failed (kind: request, timeout, url: http://127.0.0.1:9/v1/chat/completions): caused by: operation timed out",
            FailureReason::Timeout,
        ),
    ] {
        let model = Scripted::new(
            LOCAL_MODEL_PROVIDER_ID,
            true,
            vec![Err(local_failure(error)), text(WRITTEN)],
        );
        assert_eq!(
            block_on(run(&dictation(SPOKEN), &model)),
            Outcome::Failed(reason),
            "{error}"
        );
        let asked = model.asked();
        assert_eq!(asked.len(), 1, "{error}: {asked:?}");
        structured(&asked, 0);
    }
}

// What the schema can be the cause of: the helper refused the request
// (400, 422) for another reason than its length.
#[test]
fn the_local_model_that_refused_the_schema_is_asked_as_one_message() {
    for error in [
        r#"API request failed with status 400 Bad Request: {"error":{"message":"response_format is not supported","type":"invalid_request_error","param":"response_format","code":null}}"#,
        r#"API request failed with status 422 Unprocessable Entity: {"error":{"message":"The schema can't be compiled to a grammar.","type":"invalid_request_error","param":null,"code":null}}"#,
    ] {
        let model = Scripted::new(
            LOCAL_MODEL_PROVIDER_ID,
            true,
            vec![Err(local_failure(error)), text(WRITTEN)],
        );
        let done = done(block_on(run(&dictation(SPOKEN), &model)));
        assert_eq!(done.text, WRITTEN, "{error}");
        let asked = model.asked();
        assert_eq!(asked.len(), 2, "{error}: {asked:?}");
        assert_eq!(done.request.user, single(&asked, 1));
    }
}

/// Every reason a structured request can fail with, once: the match in
/// [`asked_again`] has no wildcard, so a new reason must be placed.
fn every_reason() -> Vec<FailureReason> {
    vec![
        FailureReason::NotSetUp,
        FailureReason::NoProvider,
        FailureReason::NoModel,
        FailureReason::NoPrompt,
        FailureReason::NoApiKey,
        FailureReason::NoSignIn,
        FailureReason::KeyRefused,
        FailureReason::NoCredit,
        FailureReason::FreeDailyLimit,
        FailureReason::KeyLimit,
        FailureReason::FreeBusy,
        FailureReason::PlanLimit,
        FailureReason::PlanNotEligible,
        FailureReason::SignInExpired,
        FailureReason::RateLimited,
        FailureReason::ModelNotFound,
        FailureReason::Unreachable,
        FailureReason::Timeout,
        FailureReason::Status(400),
        FailureReason::Status(422),
        FailureReason::Status(404),
        FailureReason::Status(500),
        FailureReason::Status(503),
        FailureReason::EmptyReply,
        FailureReason::Truncated,
        FailureReason::ImplausibleReply,
        FailureReason::TooLongForLocalModel,
        FailureReason::Unavailable,
        FailureReason::LocalModelMissing,
        FailureReason::ServerDidNotPostProcess,
        FailureReason::ProfileGone,
        FailureReason::Other("Insufficient Memory".to_string()),
        FailureReason::Unknown,
    ]
}

/// Whether a structured request that failed for `reason` is asked again
/// as one message: (for a provider in the cloud, for the model of
/// DanyWhere's own).
fn asked_again(reason: &FailureReason) -> (bool, bool) {
    match reason {
        // A limit, an ended sign-in, a plan that may not be used, a
        // dictation too long for the model: the one message meets it too.
        // An answer cut off would be cut off at the same limit again.
        // A model without memory meets it as well; it is asked the same
        // request once more after a pause instead (`tests/memory.rs`), and
        // so is not in `every_reason`.
        FailureReason::TooLittleMemory
        | FailureReason::TooLongForLocalModel
        | FailureReason::Truncated
        | FailureReason::PlanLimit
        | FailureReason::FreeBusy
        | FailureReason::FreeDailyLimit
        | FailureReason::NoCredit
        | FailureReason::KeyLimit
        | FailureReason::RateLimited
        | FailureReason::SignInExpired
        | FailureReason::PlanNotEligible => (false, false),
        // Only a request the helper refused may have failed for its
        // schema.
        FailureReason::Status(status) => (true, matches!(status, 400 | 422)),
        // A provider answered, and the one message may get another
        // answer.
        FailureReason::NoApiKey
        | FailureReason::KeyRefused
        | FailureReason::ModelNotFound
        | FailureReason::EmptyReply
        | FailureReason::ImplausibleReply => (true, false),
        // Nobody answered, or nothing was asked: no connection, its
        // time-out, an answer that broke off or a raw error, a setup
        // that lacks a part. The one message would wait as long again
        // for the same.
        FailureReason::NotSetUp
        | FailureReason::NoProvider
        | FailureReason::NoModel
        | FailureReason::NoPrompt
        | FailureReason::NoSignIn
        | FailureReason::Unreachable
        | FailureReason::Timeout
        | FailureReason::Unavailable
        | FailureReason::LocalModelMissing
        | FailureReason::ServerDidNotPostProcess
        | FailureReason::ProfileGone
        | FailureReason::Other(_)
        | FailureReason::Unknown => (false, false),
    }
}

#[test]
fn which_failure_is_asked_again_as_one_message_for_each_kind_of_model() {
    for reason in every_reason() {
        let (cloud, own) = asked_again(&reason);
        for (provider, again) in [
            ("openai", cloud),
            ("openrouter", cloud),
            ("custom", cloud),
            (LOCAL_MODEL_PROVIDER_ID, own),
        ] {
            let model = Scripted::new(
                provider,
                true,
                vec![Err(AskError::Failed(reason.clone())), text(WRITTEN)],
            );
            let outcome = block_on(run(&dictation(SPOKEN), &model));
            let asked = model.asked().len();
            if again {
                assert_eq!(asked, 2, "{provider}, {reason:?}");
                assert_eq!(done(outcome).text, WRITTEN, "{provider}, {reason:?}");
            } else {
                assert_eq!(asked, 1, "{provider}, {reason:?}");
                assert_eq!(outcome, Outcome::Failed(reason.clone()), "{provider}");
            }
        }
    }
}

#[test]
fn no_speech_and_no_instruction_is_skipped_and_nobody_is_asked() {
    for silence in ["", "   ", "\t\n"] {
        let model = Scripted::new("openai", true, Vec::new());
        assert_eq!(block_on(run(&dictation(silence), &model)), Outcome::Skipped);
        let blank_instruction = Request {
            instruction: Some("  "),
            ..dictation(silence)
        };
        assert_eq!(block_on(run(&blank_instruction, &model)), Outcome::Skipped);
        assert!(model.asked().is_empty());
    }
}

#[test]
fn a_spoken_instruction_is_work_to_do_alone() {
    // No speech and no prompt: the instruction and the frame.
    let model = Scripted::new("openai", true, vec![json("Leider kann ich nicht kommen.")]);
    let request = Request {
        instruction: Some("schreib eine kurze Absage"),
        instructions: "",
        ..dictation("")
    };
    let done = done(block_on(run(&request, &model)));
    assert_eq!(done.text, "Leider kann ich nicht kommen.");
    let asked = model.asked();
    let (system, _) = structured(&asked, 0);
    assert!(system.contains("schreib eine kurze Absage"), "{system}");
    // History's prompt has the instruction's block.
    assert!(
        done.prompt.contains("schreib eine kurze Absage"),
        "{}",
        done.prompt
    );
}

#[test]
fn without_a_prompt_and_an_instruction_nobody_is_asked() {
    let blank = ["  \n".to_string()];
    for (instructions, prompts) in [("", &[][..]), ("  \n", &blank[..])] {
        let model = Scripted::new("openai", true, Vec::new());
        let request = Request {
            instructions,
            prompts,
            ..dictation(SPOKEN)
        };
        assert_eq!(
            block_on(run(&request, &model)),
            Outcome::Failed(FailureReason::NoPrompt)
        );
        assert!(model.asked().is_empty());
    }
}

#[test]
fn an_answer_that_is_blank_or_none_is_an_empty_reply() {
    for answer in [json(""), json("  \n"), json("\u{200B}"), nothing()] {
        let model = Scripted::new("openai", true, vec![answer]);
        assert_eq!(
            block_on(run(&dictation(SPOKEN), &model)),
            Outcome::Failed(FailureReason::EmptyReply)
        );
    }
    for answer in [text(" "), nothing()] {
        let model = Scripted::new("anthropic", false, vec![answer]);
        assert_eq!(
            block_on(run(&dictation(SPOKEN), &model)),
            Outcome::Failed(FailureReason::EmptyReply)
        );
    }
}

#[test]
fn an_answer_that_is_no_text_is_an_implausible_reply() {
    let long = "eins zwei drei vier fünf sechs sieben acht neun zehn elf zwölf dreizehn \
                vierzehn fünfzehn sechzehn siebzehn achtzehn neunzehn zwanzig";
    let model = Scripted::new("openai", true, vec![json("…")]);
    assert_eq!(
        block_on(run(&dictation(long), &model)),
        Outcome::Failed(FailureReason::ImplausibleReply)
    );
}

#[test]
fn an_answer_without_the_list_is_asked_for_again_as_one_message() {
    // A model that passes over the schema, as some behind OpenRouter do.
    let passed_over = || {
        Ok(Answer {
            content: Some(WRITTEN.to_string()),
            effort_ignored: false,
            form: AnswerForm::Json,
        })
    };
    let model = Scripted::new("openrouter", true, vec![passed_over(), text(WRITTEN)]);
    let done = done(block_on(run(&dictation(SPOKEN), &model)));
    assert_eq!(done.text, WRITTEN);
    let asked = model.asked();
    assert_eq!(asked.len(), 2);
    let (system, user) = spoken_form(SPOKEN, llm_request::Answering::Text);
    assert_eq!(single(&asked, 1), format!("{system}\n\n{user}"));

    // A failure of the second is the post-processing's.
    let model = Scripted::new(
        "openrouter",
        true,
        vec![
            passed_over(),
            Err(AskError::Failed(FailureReason::RateLimited)),
        ],
    );
    assert_eq!(
        block_on(run(&dictation(SPOKEN), &model)),
        Outcome::Failed(FailureReason::RateLimited)
    );

    // DanyWhere's own model writes by the schema's grammar: asked again it
    // would take as long again for the same.
    let model = Scripted::new(LOCAL_MODEL_PROVIDER_ID, true, vec![passed_over()]);
    assert_eq!(
        block_on(run(&dictation(SPOKEN), &model)),
        Outcome::Failed(FailureReason::ImplausibleReply)
    );
    assert_eq!(model.asked().len(), 1);

    // A list of the wrong length is an answer, only not one that fits:
    // with an instruction, two entries for one part.
    let model = Scripted::new("openrouter", true, vec![entries(&["Heute.", "Morgen."])]);
    let commanded = Request {
        instruction: Some("mach zwei sätze daraus"),
        ..dictation(SPOKEN)
    };
    assert_eq!(
        block_on(run(&commanded, &model)),
        Outcome::Failed(FailureReason::ImplausibleReply)
    );
    assert_eq!(model.asked().len(), 1);
    // Without one, one part in several entries is that part's paragraphs,
    // as OpenRouter's schema can't say how many entries it takes.
    let model = Scripted::new("openrouter", true, vec![entries(&["Heute.", "Morgen."])]);
    assert_eq!(
        done_text(block_on(run(&dictation(SPOKEN), &model))),
        "Heute.\n\nMorgen."
    );
    assert_eq!(model.asked().len(), 1);
}

/// Only a schema that can't say how many entries the list has
/// (`llm_request::Counts::LeftOut`) lets one part come back in several
/// entries; where the schema said one at most (`maxItems`), a list of two
/// doesn't fit the request, fails the post-processing and is kept for
/// History, whatever the model.
#[test]
fn one_part_in_several_entries_fits_only_a_schema_that_left_the_count_out() {
    for provider in ["openai", "sharplight", "gemini", LOCAL_MODEL_PROVIDER_ID] {
        assert_eq!(
            llm_request::counts_at(provider),
            llm_request::Counts::InSchema,
            "{provider}"
        );
        let model = Scripted::new(provider, true, vec![entries(&["Heute ist", "ein Tag."])]);
        assert_eq!(
            block_on(run(&dictation(SPOKEN), &model)),
            Outcome::Failed(FailureReason::ImplausibleReply),
            "{provider}"
        );
        assert_eq!(model.asked().len(), 1, "{provider}");
        assert_eq!(
            model.unusable(),
            vec![r#"{"parts":["Heute ist","ein Tag."]}"#.to_string()],
            "{provider}"
        );
    }
    for provider in ["openrouter", "cerebras", "bedrock_mantle"] {
        assert_eq!(
            llm_request::counts_at(provider),
            llm_request::Counts::LeftOut,
            "{provider}"
        );
        let model = Scripted::new(provider, true, vec![entries(&["Heute ist", "ein Tag."])]);
        assert_eq!(
            done_text(block_on(run(&dictation(SPOKEN), &model))),
            "Heute ist\n\nein Tag.",
            "{provider}"
        );
        assert!(model.unusable().is_empty(), "{provider}");
    }
}

#[test]
fn a_provider_without_answer_schemas_gets_one_message_from_the_start() {
    // Its stored settings say that it takes a structured request.
    let model = Scripted::new("zai", true, vec![text(WRITTEN)]);
    assert_eq!(
        done_text(block_on(run(&dictation(SPOKEN), &model))),
        WRITTEN
    );
    let (system, user) = spoken_form(SPOKEN, llm_request::Answering::Text);
    assert_eq!(single(&model.asked(), 0), format!("{system}\n\n{user}"));
}

#[test]
fn the_known_terms_follow_the_instructions() {
    let terms = ["DanyWhere".to_string(), "Sharplight".to_string()];
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    let request = Request {
        known_terms: &terms,
        ..dictation("ich teste dany where mit sharp light")
    };
    let done = done(block_on(run(&request, &model)));
    let (system, _) = structured(&model.asked(), 0);
    let instructions = system
        .find("name=\"instructions\"")
        .expect("the instructions");
    let terms_at = system
        .find("name=\"known_terms\"")
        .expect("the known terms");
    assert!(instructions < terms_at, "{system}");
    assert!(
        system.contains("<data>\nDanyWhere\nSharplight\n</data>"),
        "{system}"
    );
    // History's prompt is the prompts' instructions, without the terms.
    assert_eq!(done.prompt, CLEAN);
}

/// The earlier dictations and a piece, the selection an entry from a build
/// before kept, say (`ContextQuery::kept_selection`), go along in both
/// forms; neither names `selected_text`.
#[test]
fn the_context_and_a_piece_go_along_in_both_forms_of_the_request() {
    let earlier = ["Gestern war es kalt.".to_string()];
    let mut block = context_from_parts(&earlier, &[], CLEAN).expect("a block");
    block.entry_ids = vec![7, 8];
    block.pieces = vec![ContextPiece {
        text: "der markierte Satz".to_string(),
        app: Some("Mail".to_string()),
    }];
    let request = Request {
        context: Some(&block),
        ..dictation(SPOKEN)
    };
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    let done_structured = done(block_on(run(&request, &model)));
    let (system, user) = structured(&model.asked(), 0);
    assert!(system.contains("Gestern war es kalt."), "{system}");
    assert!(user.contains("der markierte Satz"), "{user}");
    assert!(!system.contains("selected_text") && !user.contains("selected_text"));
    assert_eq!(done_structured.request.context_entry_ids, vec![7, 8]);

    let model = Scripted::new("anthropic", false, vec![text(WRITTEN)]);
    let done_single = done(block_on(run(&request, &model)));
    let message = single(&model.asked(), 0);
    assert!(message.contains("Gestern war es kalt."), "{message}");
    assert!(message.contains("der markierte Satz"), "{message}");
    assert!(!message.contains("selected_text"), "{message}");
    assert_eq!(done_single.request.context_entry_ids, vec![7, 8]);
}

#[test]
fn only_a_model_the_runner_holds_itself_gets_an_answer_limit() {
    let model = Scripted::new(LOCAL_MODEL_PROVIDER_ID, true, vec![json(WRITTEN)]);
    done(block_on(run(&dictation(SPOKEN), &model)));
    let limit = llm_timeouts::local_answer_limit(RequestSize::of_dictation(SPOKEN, None, None));
    assert!(limit > 0);
    assert_eq!(
        model.asked(),
        vec![Asked::Structured {
            system: structured(&model.asked(), 0).0,
            user: structured(&model.asked(), 0).1,
            answer_limit: Some(limit)
        }]
    );
    assert_eq!(
        answer_limit(LOCAL_MODEL_PROVIDER_ID, SPOKEN, None, None),
        Some(limit)
    );
    for provider in ["openai", "anthropic", "custom", ""] {
        assert_eq!(answer_limit(provider, SPOKEN, None, None), None);
    }
    // As one message, too.
    let model = Scripted::new(LOCAL_MODEL_PROVIDER_ID, false, vec![text(WRITTEN)]);
    done(block_on(run(&dictation(SPOKEN), &model)));
    assert_eq!(
        model.asked(),
        vec![Asked::Single {
            message: single(&model.asked(), 0),
            answer_limit: Some(limit)
        }]
    );
}

#[test]
fn a_model_that_takes_longer_than_the_limit_is_given_up() {
    let mut model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    model.takes = Duration::from_secs(30);
    let limit = Duration::from_millis(50);
    let request = Request {
        time_limit: Some(limit),
        ..dictation(SPOKEN)
    };
    assert_eq!(block_on(run(&request, &model)), Outcome::TimedOut(limit));
    // One that answers within its limit is a text like any other.
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    let request = Request {
        time_limit: Some(Duration::from_secs(30)),
        ..dictation(SPOKEN)
    };
    assert_eq!(done(block_on(run(&request, &model))).text, WRITTEN);
}

#[test]
fn the_answer_s_field_is_its_text_and_anything_else_is_taken_as_it_is() {
    assert_eq!(text_of(r#"{"transcription":"Hallo Welt."}"#), "Hallo Welt.");
    assert_eq!(
        text_of("<think>Punkt setzen.</think>\n{\"transcription\":\"Hallo Welt.\"}"),
        "Hallo Welt."
    );
    assert_eq!(
        text_of("{\"transcription\":\"Hal\u{200B}lo\u{FEFF} Welt.\"}"),
        "Hallo Welt."
    );
    // No such field, or no JSON at all: the answer as it is.
    assert_eq!(
        text_of(r#"{"text":"Hallo Welt."}"#),
        r#"{"text":"Hallo Welt."}"#
    );
    assert_eq!(text_of("Hallo Welt."), "Hallo Welt.");
    assert_eq!(text_of("<think>hm</think>Hallo Welt."), "Hallo Welt.");
}

#[test]
fn an_answer_that_is_the_text_itself_is_not_read_as_json() {
    let model = Scripted::new(
        "apple_intelligence",
        true,
        vec![text("Hal\u{200B}lo Welt.")],
    );
    assert_eq!(
        done(block_on(run(&dictation("hallo welt"), &model))).text,
        "Hallo Welt."
    );
}

#[test]
fn the_effort_a_model_refused_comes_back_with_its_text() {
    let refused = |form| {
        Ok(Answer {
            content: Some(match form {
                AnswerForm::Json => {
                    serde_json::json!({ llm_request::PARTS_FIELD: [WRITTEN] }).to_string()
                }
                AnswerForm::Text => WRITTEN.to_string(),
            }),
            effort_ignored: true,
            form,
        })
    };
    let model = Scripted::new("openai", true, vec![refused(AnswerForm::Json)]);
    assert!(done(block_on(run(&dictation(SPOKEN), &model))).effort_refused);
    let model = Scripted::new("anthropic", false, vec![refused(AnswerForm::Text)]);
    assert!(done(block_on(run(&dictation(SPOKEN), &model))).effort_refused);
    // The answer that gave the text counts, not the one before it.
    let model = Scripted::new(
        "custom",
        true,
        vec![
            Err(AskError::Failed(FailureReason::Status(400))),
            text(WRITTEN),
        ],
    );
    assert!(!done(block_on(run(&dictation(SPOKEN), &model))).effort_refused);
}

fn job() -> Job {
    Job {
        text: SPOKEN.to_string(),
        instruction: Some("mach es förmlich".to_string()),
        prompts: vec![
            JobPrompt {
                name: "Clean Up".to_string(),
                text: CLEAN.to_string(),
            },
            JobPrompt {
                name: "Formal".to_string(),
                text: "Write formally.".to_string(),
            },
        ],
        // Near the text: "schöner tag".
        known_terms: vec!["Schönertag".to_string()],
        context: Some(JobContext {
            parts: Vec::new(),
            earlier: vec!["Gestern war es kalt.".to_string()],
            word_replacements: Vec::new(),
            pieces: Vec::new(),
            older_selection: None,
        }),
        effort: None,
        openrouter_way: None,
        time_limit_ms: 0,
        name_check: None,
        request_id: Some(ID.to_string()),
    }
}

#[test]
fn a_job_runs_as_the_values_it_carries() {
    let job = job();
    // The same values, resolved by hand as the app resolves a profile.
    let prompts = [
        LLMPrompt {
            id: "prompt_1".to_string(),
            name: "Clean Up".to_string(),
            prompt: CLEAN.to_string(),
        },
        LLMPrompt {
            id: "prompt_2".to_string(),
            name: "Formal".to_string(),
            prompt: "Write formally.".to_string(),
        },
    ];
    let instructions = prompt_library::request_instructions(&prompts.iter().collect::<Vec<_>>());
    let block = context_from_parts(&["Gestern war es kalt.".to_string()], &[], &instructions);
    let prompts = vec![CLEAN.to_string(), "Write formally.".to_string()];
    let by_hand = Request {
        text: SPOKEN,
        instruction: Some("mach es förmlich"),
        instructions: &instructions,
        prompts: &prompts,
        id: ID,
        known_terms: &job.known_terms,
        context: block.as_ref(),
        time_limit: None,
    };
    let asked_by_job = Scripted::new("openai", true, vec![json(WRITTEN)]);
    let asked_by_hand = Scripted::new("openai", true, vec![json(WRITTEN)]);
    let of_job = block_on(run_job(&job, &asked_by_job));
    assert_eq!(of_job, block_on(run(&by_hand, &asked_by_hand)));
    assert_eq!(asked_by_job.asked(), asked_by_hand.asked());
    // And what the job carries is in what was asked.
    let (system, user) = structured(&asked_by_job.asked(), 0);
    for part in [
        CLEAN,
        "Write formally.",
        "Schönertag",
        "Gestern war es kalt.",
        "mach es förmlich",
    ] {
        assert!(system.contains(part), "{part} is missing in: {system}");
    }
    assert!(user.contains(SPOKEN), "{user}");
    let done = done(of_job);
    assert_eq!(done.text, WRITTEN);
    assert!(done.prompt.contains("mach es förmlich"), "{}", done.prompt);
}

#[test]
fn a_job_s_time_limit_is_its_request_s_and_none_is_none() {
    let mut job = job();
    let values = JobValues::of(&job);
    assert_eq!(values.request(&job).time_limit, None);
    job.time_limit_ms = 60_000;
    assert_eq!(
        values.request(&job).time_limit,
        Some(Duration::from_secs(60))
    );
    let mut model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    model.takes = Duration::from_secs(30);
    job.time_limit_ms = 50;
    assert_eq!(
        block_on(run_job(&job, &model)),
        Outcome::TimedOut(Duration::from_millis(50))
    );
}

#[test]
fn a_job_without_prompts_and_context_is_its_text_alone() {
    let job = Job {
        text: SPOKEN.to_string(),
        ..Job::default()
    };
    let values = JobValues::of(&job);
    let request = values.request(&job);
    assert_eq!(request.instructions, "");
    assert!(request.context.is_none());
    let model = Scripted::new("openai", true, Vec::new());
    assert_eq!(
        block_on(run_job(&job, &model)),
        Outcome::Failed(FailureReason::NoPrompt)
    );
}

/// The system message `job` is asked with, by a model of `provider`
/// that takes a schema.
fn system_of(job: &Job, provider: &'static str) -> String {
    let model = Scripted::new(provider, true, vec![json(WRITTEN)]);
    done(block_on(run_job(job, &model)));
    structured(&model.asked(), 0).0
}

/// `job` as its warm-up carries it: the recording still runs, so there
/// is no text yet, and with it none of what belongs to one dictation.
fn before_its_dictation(job: &Job) -> Job {
    Job {
        text: String::new(),
        instruction: None,
        context: None,
        ..job.clone()
    }
}

// DanyWhere: a spoken instruction goes the same way to every provider
// (303 a; user, 2026-12-12: "dass das, was wir getestet haben, dann über
// jeden Weg auch zur Verfügung steht"). Every provider of the factory's
// list, the ones the list doesn't hold (a Sharplight server's chat
// models, as `sharplight_post_process.rs` names them) and one that no
// list knows yet, with a schema and as one message: each request is the
// fixed form (`llm_request`), with the instruction's section in the
// system part and once more at the end of the message, and only the
// schema's counts differ by provider. A provider added later is in the
// factory's list, and so in this test.
// User, 2026-12-12, 312 a: a Sharplight server, asked for no limit,
// ends every answer at 1024 tokens (measured that day); DanyWhere's own
// models get the limit that grows with the dictation on every way.
#[test]
fn every_own_model_gets_the_answer_limit_and_no_provider_does() {
    let long = "x".repeat(9200);
    let limit = llm_timeouts::local_answer_limit(RequestSize::of_dictation(&long, None, None));
    assert!(limit > 2048, "{limit}");
    let request = dictation(&long);
    for id in [
        LOCAL_MODEL_PROVIDER_ID,
        danywhere_core::sharplight_server::POST_PROCESS_PROVIDER_ID,
    ] {
        assert_eq!(answer_limit(id, &long, None, None), Some(limit), "{id}");
        for structured in [true, false] {
            let answer = if structured {
                json(WRITTEN)
            } else {
                text(WRITTEN)
            };
            let model = Scripted::new(id, structured, vec![answer]);
            done(block_on(run(&request, &model)));
            let asked = model.asked();
            assert!(
                matches!(
                    asked.as_slice(),
                    [Asked::Structured { answer_limit: Some(l), .. }]
                        | [Asked::Single { answer_limit: Some(l), .. }] if *l == limit
                ),
                "{id} structured={structured}: {asked:?}"
            );
        }
    }
    let mut providers: Vec<String> = danywhere_core::settings::default_post_process_providers()
        .into_iter()
        .map(|provider| provider.id)
        .filter(|id| id != LOCAL_MODEL_PROVIDER_ID)
        .collect();
    providers.push("a_provider_added_later".to_string());
    for id in providers {
        assert_eq!(answer_limit(&id, &long, None, None), None, "{id}");
    }
}

#[test]
fn every_provider_gets_the_same_request_for_a_spoken_instruction() {
    let mut providers: Vec<String> = danywhere_core::settings::default_post_process_providers()
        .into_iter()
        .map(|provider| provider.id)
        .collect();
    for id in [
        LOCAL_MODEL_PROVIDER_ID,
        "sharplight",
        "a_provider_added_later",
    ] {
        if !providers.iter().any(|known| known == id) {
            providers.push(id.to_string());
        }
    }
    for id in ["openrouter", "anthropic", "chatgpt", "openai", "custom"] {
        assert!(
            providers.iter().any(|known| known == id),
            "{id} missing in {providers:?}"
        );
    }
    let said = "übersetz das bitte auf Englisch";
    let request = Request {
        instruction: Some(said),
        ..dictation(SPOKEN)
    };
    let parts = [llm_request::Part {
        kind: llm_request::PartKind::Spoken,
        text: SPOKEN,
    }];
    let contents = llm_request::Contents {
        id: ID,
        prompts: clean_prompts(),
        terms: &[],
        replaced: &[],
        earlier: &[],
        parts: &parts,
        last_text: &[],
        pieces: &[],
        instruction: Some(said),
    };
    let (expected_system, expected_user) =
        llm_request::build(&contents, llm_request::Answering::Entries);
    let section = llm_request::spoken_section(&expected_system).expect("its section");
    assert!(section.contains(said), "{section}");
    for id in providers {
        // The scripted model names its provider for the whole test run.
        let id: &'static str = Box::leak(id.into_boxed_str());
        if llm_request::takes_schema(id) {
            let model = Scripted::new(id, true, vec![json(WRITTEN)]);
            let done = done(block_on(run(&request, &model)));
            let (system, user) = structured(&model.asked(), 0);
            assert_eq!(system, expected_system, "{id}");
            assert_eq!(user, expected_user, "{id}");
            // The schema of a spoken instruction: one entry up to one per
            // part, the counts only where the provider takes them.
            let schema = &model.schemas()[0];
            assert_eq!(
                *schema,
                llm_request::answer_schema(1, true, llm_request::counts_at(id)),
                "{id}"
            );
            // History's prompt has the section that went out.
            assert_eq!(done.prompt, format!("{CLEAN}\n\n{section}"), "{id}");
        }
        // As one message, the same request without the sentence on
        // entries, and its answer is the text itself.
        let model = Scripted::new(id, false, vec![text(WRITTEN)]);
        assert_eq!(done_text(block_on(run(&request, &model))), WRITTEN);
        let message = single(&model.asked(), 0);
        assert_eq!(
            message,
            llm_request::one_message(&contents, llm_request::Answering::Text),
            "{id}"
        );
        assert_eq!(
            message,
            format!("{expected_system}\n\n{expected_user}")
                .replace(" Return the result as one entry.", ""),
            "{id}"
        );
    }
}

fn done_text(outcome: Outcome) -> String {
    done(outcome).text
}

// A helper keeps what it has read only as far as the next request
// begins with the same words: a start that differs by one character
// reads the whole prompt again after the recording.
#[test]
fn the_warm_up_is_word_for_word_what_the_job_s_system_message_begins_with() {
    // Two prompts; after the recording a text, a term near it and a
    // context besides. A spoken instruction puts its precedence before the
    // prompts: see the next test.
    let asked = Job {
        instruction: None,
        ..job()
    };
    let start = warm_up_system(&before_its_dictation(&asked)).expect("a start to read");
    for provider in [LOCAL_MODEL_PROVIDER_ID, "openai"] {
        let system = system_of(&asked, provider);
        assert!(
            system.starts_with(&start),
            "{provider}: the request doesn't begin with the warm-up:\n{start}\n---\n{system}"
        );
        assert!(system.len() > start.len(), "{provider}: {system}");
    }
    // The form's beginning with the id and both prompts are in it …
    for part in [
        "You process a text that is inserted into another program.",
        "Every section of this request carries the id t3st1d;",
        CLEAN,
        "Write formally.",
    ] {
        assert!(start.contains(part), "{part} is missing in: {start}");
    }
    // … and nothing of the one dictation, whatever the job carries, nor
    // the terms, which go along only near its text.
    assert_eq!(warm_up_system(&asked).as_deref(), Some(start.as_str()));
    for part in [
        "Schönertag",
        SPOKEN,
        "mach es förmlich",
        "Gestern war es kalt.",
        "dany wer",
    ] {
        assert!(!start.contains(part), "{part} is in: {start}");
    }
}

#[test]
fn the_warm_up_of_one_prompt_without_terms_is_the_start_too() {
    let asked = Job {
        instruction: None,
        prompts: vec![JobPrompt {
            name: "Clean Up".to_string(),
            text: CLEAN.to_string(),
        }],
        known_terms: Vec::new(),
        ..job()
    };
    let start = warm_up_system(&before_its_dictation(&asked)).expect("a start to read");
    assert!(
        start.ends_with(&format!(
            "<section id=\"{ID}\" name=\"instructions\" role=\"instruction\">\n<rule>Carry out these instructions on the text.</rule>\n<data>\n{CLEAN}\n</data>\n</section>"
        )),
        "the form's beginning and the one prompt, nothing else: {start}"
    );
    assert_eq!(start.matches("<section ").count(), 1, "{start}");
    for provider in [LOCAL_MODEL_PROVIDER_ID, "openai"] {
        let system = system_of(&asked, provider);
        assert!(system.starts_with(&start), "{provider}: {system}");
    }
}

// DanyWhere: a spoken instruction adds its role to the explanation of
// the roles, right after the form's first paragraph: a dictation with
// one follows the warm-up up to there, and the model reads on from
// there after the recording; one without, word for word.
#[test]
fn a_spoken_instruction_s_request_follows_the_warm_up_up_to_the_roles() {
    let asked = job();
    assert!(asked.instruction.is_some());
    let start = warm_up_system(&before_its_dictation(&asked)).expect("a start to read");
    let first_paragraph = &start[..start.find("\n\n").expect("paragraphs")];
    assert!(first_paragraph.contains(ID), "{first_paragraph}");
    for provider in [LOCAL_MODEL_PROVIDER_ID, "sharplight", "openai"] {
        let system = system_of(&asked, provider);
        assert!(
            system.starts_with(&format!(
                "{first_paragraph}\n\nWhat the roles mean:\n- instruction: "
            )),
            "{provider}: {system}"
        );
        assert!(system.contains("\n- command: "), "{provider}: {system}");
        assert!(!system.starts_with(&start), "{provider}: {system}");
    }
}

// DanyWhere: the words of a dictation that resemble a term go to no
// post-processing (user, 2026-12-16: the hint pushed a model to write a
// term in place of a right name, and mended nothing more). An app of an
// older build still sends them in its job: the request is the one
// without them, on every way the job takes, so a dictation with terms
// follows its whole warm-up.
#[test]
fn the_misheard_words_an_older_app_sends_go_into_no_request() {
    let mut wire = serde_json::to_value(Job {
        instruction: None,
        ..job()
    })
    .expect("a job writes");
    wire["misheard"] = serde_json::json!([{"heard": "dany wer", "term": "DanyWhere"}]);
    let from_older_app: Job = serde_json::from_value(wire.clone()).expect("an older job reads");
    wire.as_object_mut().expect("an object").remove("misheard");
    let without: Job = serde_json::from_value(wire).expect("a job reads");
    assert!(!from_older_app.known_terms.is_empty());
    let start = warm_up_system(&before_its_dictation(&from_older_app)).expect("a start to read");
    for provider in [LOCAL_MODEL_PROVIDER_ID, "sharplight", "openai"] {
        let system = system_of(&from_older_app, provider);
        assert_eq!(system, system_of(&without, provider), "{provider}");
        assert!(system.starts_with(&start), "{provider}: {system}");
        assert!(!system.contains("(DanyWhere?)"), "{provider}: {system}");
        assert!(
            !system.contains("may have been misheard"),
            "{provider}: {system}"
        );
    }
    // A prompt with `${output}` brings its own form, without them too.
    let own_form = |job: &Job| Job {
        prompts: vec![JobPrompt {
            name: "Own".to_string(),
            text: "Fix this: ${output}".to_string(),
        }],
        ..job.clone()
    };
    let model = Scripted::new("openai", true, vec![json_field(WRITTEN)]);
    done(block_on(run_job(&own_form(&from_older_app), &model)));
    let asked = format!("{:?}", model.asked());
    assert!(asked.contains("Schönertag"), "{asked}");
    assert!(!asked.contains("Possibly misheard"), "{asked}");
    assert!(!asked.contains("dany wer"), "{asked}");
}

#[test]
fn a_job_without_a_prompt_has_nothing_to_read_ahead() {
    let job = Job {
        prompts: Vec::new(),
        ..job()
    };
    assert_eq!(warm_up_system(&job), None);
    // Nor has one whose prompts are blank.
    let job = Job {
        prompts: vec![JobPrompt {
            name: "Empty".to_string(),
            text: "  \n".to_string(),
        }],
        ..job
    };
    assert_eq!(warm_up_system(&job), None);
    assert_eq!(warm_up_system(&Job::default()), None);
}

// Such a prompt goes without the frame, and its text stands where the
// placeholder is: nothing of it is fixed before the dictation.
#[test]
fn a_prompt_with_the_placeholder_has_nothing_to_read_ahead() {
    let job = Job {
        prompts: vec![JobPrompt {
            name: "Own".to_string(),
            text: "Clean this up: ${output}".to_string(),
        }],
        ..job()
    };
    assert_eq!(warm_up_system(&job), None);
}

/// An answer that is no text (`reply_check`) fails the post-processing, as
/// a list that doesn't fit the request does, and is told as unusable for
/// History; one that went in, or an empty one, tells nothing.
#[test]
fn an_answer_that_is_no_text_is_kept_for_history() {
    let dictated = "ich schicke dir den vertrag morgen früh";
    let model = Scripted::new("openai", true, vec![json("…")]);
    assert_eq!(
        block_on(run(&dictation(dictated), &model)),
        Outcome::Failed(FailureReason::ImplausibleReply)
    );
    assert_eq!(model.unusable(), vec!["…".to_string()]);
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    done_text(block_on(run(&dictation(SPOKEN), &model)));
    assert_eq!(model.unusable(), Vec::<String>::new());
    let model = Scripted::new("openai", false, vec![text("   ")]);
    assert_eq!(
        block_on(run(&dictation(SPOKEN), &model)),
        Outcome::Failed(FailureReason::EmptyReply)
    );
    assert_eq!(model.unusable(), Vec::<String>::new());
}

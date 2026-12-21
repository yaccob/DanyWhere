//! DanyWhere: a dictation's post-processing through a DanyWhere server
//! (`actions::on_server`, `danywhere_core::post_process_place`): where it
//! runs by the settings and the server's offer, what the server is handed,
//! what History keeps, and what follows a server that didn't run it.

use std::future::Future;
use std::net::TcpListener;
use std::pin::Pin;
use std::time::Duration;

use danywhere_core::dictation_context::ContextBlock;
use danywhere_core::history_versions::{SentRequest, ServerPart, StepServer};
use danywhere_core::openrouter_way::OpenRouterWay;
use danywhere_core::post_process_failure::{FailureReason, PostProcessFailure};
use danywhere_core::post_process_job::{Job, JobContext, JobDone, JobModel, JobPrompt, JobRequest};
use danywhere_core::post_process_place::testing::FakeServer;
use danywhere_core::post_process_place::{
    ServerFallback, ServerJobError, ServerOffer, ServerPostProcess, ServerPostProcessing,
};
use danywhere_core::post_process_setup::OpenRouterConnection;
use danywhere_core::post_processing::ProcessedTranscription;
use danywhere_core::server_protocol::{ErrorCode, OfferedLlm, PostProcessOffer};
use danywhere_core::settings::{AppSettings, Secret};

use super::super::on_server::{attempt, warm_up, AtServer, Attempt, Dictation, WarmUp};
use super::command_echo::{HEARD, TWO_SENTENCES};
use super::{
    marker_block, post_process_settings, serve_once, settings_with_effort, POLISHED, SAID,
};

pub(super) const SERVER: &str = "trooper-frankfurt";
pub(super) const GEMMA: &str = "gemma-4-12b";

fn own() -> JobModel {
    JobModel::Own {
        id: GEMMA.to_string(),
    }
}

/// What the server of these tests offers: one model of its own, and the
/// providers `forwards` handed on.
fn offer(forwards: &[&str]) -> PostProcessOffer {
    PostProcessOffer {
        models: vec![OfferedLlm {
            id: GEMMA.to_string(),
        }],
        forwards: forwards.iter().map(|id| id.to_string()).collect(),
        queue: 8,
        request_bytes: 262_144,
        knows: PostProcessOffer::known_requirements(),
    }
}

/// A server with an open session that offers [`GEMMA`] and hands on to the
/// default provider of the tests' settings.
pub(super) fn connected() -> FakeServer {
    let server = FakeServer::default();
    server.connected(SERVER, offer(&["openai"]));
    server
}

/// What a server gives back for a job that ran well: nothing in it is what
/// this computer would have built, so a test sees where a value came from.
fn done(text: &str) -> JobDone {
    JobDone {
        text: text.to_string(),
        request: JobRequest {
            system: Some("SERVER-SYSTEM".to_string()),
            user: "SERVER-USER".to_string(),
        },
        prompt: "SERVER-PROMPT".to_string(),
        effort_refused: false,
        waited_ms: 12,
        ms: 340,
    }
}

/// Settings that post-process against `url` from this computer, with a
/// DanyWhere server set and the application's setting `setting` for it.
pub(super) fn settings_at(url: &str, setting: ServerPostProcessing) -> AppSettings {
    let mut settings = post_process_settings(url);
    settings.server_address = "wss://server.example:8443".to_string();
    settings.server_post_processing = setting;
    settings
}

pub(super) fn model_setting() -> ServerPostProcessing {
    ServerPostProcessing::Model {
        id: GEMMA.to_string(),
    }
}

/// A provider's address that nothing may ask: [`Untouched::check`] fails
/// when anything connected to it.
pub(super) struct Untouched(TcpListener);

impl Untouched {
    pub(super) fn new() -> (String, Self) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        (url, Self(listener))
    }

    fn check(&self) {
        self.0.set_nonblocking(true).unwrap();
        match self.0.accept() {
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            other => panic!("something asked the profile's provider: {other:?}"),
        }
    }
}

/// Post-processes `text` with `settings` through `server`, with `block` as
/// its context.
pub(super) fn process(
    server: &dyn ServerPostProcess,
    settings: &AppSettings,
    text: &str,
    instruction: Option<&str>,
    block: Option<ContextBlock>,
) -> ProcessedTranscription {
    danywhere_core::runtime::block_on(super::super::process_transcription_through(
        Some(server),
        None,
        None,
        settings,
        text,
        instruction,
        true,
        None,
        |_| block,
        None,
    ))
}

/// The limit a dictation of `text` gets with `settings`.
fn limit_of(
    settings: &AppSettings,
    text: &str,
    instruction: Option<&str>,
    block: Option<&ContextBlock>,
) -> Duration {
    danywhere_core::llm_timeouts::post_process_timeout_for(
        settings,
        danywhere_core::llm_timeouts::RequestSize::of_dictation(text, instruction, block),
    )
}

fn step(name: Option<&str>, part: ServerPart, sent: bool) -> StepServer {
    StepServer {
        name: name.map(str::to_string),
        part,
        sent,
        with_key: false,
        unsure: false,
    }
}

/// [`step`], of a job that carried the profile's API key to the server.
fn step_with_key(name: Option<&str>, part: ServerPart) -> StepServer {
    StepServer {
        with_key: true,
        ..step(name, part, true)
    }
}

#[test]
fn as_it_comes_the_server_is_never_asked() {
    let url = serve_once(POLISHED);
    let settings = settings_at(&url, ServerPostProcessing::Off);
    let server = connected();
    let processed = process(&server, &settings, "hello", None, None);
    assert_eq!(processed.final_text, "polished");
    assert!(server.ran().is_empty());
    assert_eq!(processed.post_process_details.server, None);
    assert!(!processed.post_process_server_fallback);
}

#[test]
fn a_model_of_the_servers_own_post_processes_the_dictation() {
    let (url, provider) = Untouched::new();
    let settings = settings_at(&url, model_setting());
    let server = connected();
    server.answers(Ok(done("Server text.")));
    let processed = process(&server, &settings, "hello", None, Some(marker_block()));

    assert_eq!(processed.final_text, "Server text.");
    assert_eq!(
        processed.post_processed_text.as_deref(),
        Some("Server text.")
    );
    assert_eq!(processed.post_process_failure, None);
    assert!(!processed.post_process_server_fallback);
    // The server got the job for its model, once.
    let ran = server.ran();
    assert_eq!(ran.len(), 1);
    assert_eq!(ran[0].0, own());
    assert_eq!(ran[0].1.text, "hello");
    // History's step says what computed, and where.
    let details = processed.post_process_details;
    assert_eq!(
        details.server,
        Some(step(Some(SERVER), ServerPart::Ran, true))
    );
    assert_eq!(details.provider, None);
    assert_eq!(details.model.as_deref(), Some(GEMMA));
    // The request as the server sent it, and its instructions as it framed
    // them; the earlier entries are this computer's to know.
    assert_eq!(
        details.request,
        Some(SentRequest {
            system: Some("SERVER-SYSTEM".to_string()),
            user: "SERVER-USER".to_string(),
            context_entry_ids: vec![1],
        })
    );
    assert_eq!(
        processed.post_process_prompt.as_deref(),
        Some("SERVER-PROMPT")
    );
    assert_eq!(processed.context_entry_ids, vec![1]);
    // Nothing went to the profile's provider.
    provider.check();
}

/// The server's own model, or the provider it hands the job on to,
/// answers a dictation with only its spoken instruction (`reply_check`,
/// rule 6): the text goes in as heard, with the notice of a failed
/// post-processing.
#[test]
fn a_server_answering_with_the_instruction_leaves_the_text_as_heard() {
    for setting in [model_setting(), ServerPostProcessing::Forward] {
        let (url, provider) = Untouched::new();
        let settings = settings_at(&url, setting.clone());
        let server = connected();
        server.answers(Ok(done(HEARD)));
        let processed = process(&server, &settings, TWO_SENTENCES, Some(HEARD), None);
        assert_eq!(processed.final_text, TWO_SENTENCES, "{setting:?}");
        assert_eq!(processed.post_processed_text, None, "{setting:?}");
        assert_eq!(
            processed.post_process_failure,
            Some(PostProcessFailure::new(
                &settings,
                FailureReason::ImplausibleReply
            )),
            "{setting:?}"
        );
        assert_eq!(server.ran().len(), 1, "{setting:?}");
        provider.check();
    }
}

#[test]
fn the_job_carries_what_the_request_from_this_computer_would() {
    let (url, _provider) = Untouched::new();
    let mut settings = settings_at(&url, model_setting());
    settings.custom_words = vec!["BeThLi".to_string()];
    let block = ContextBlock {
        earlier: vec!["Das war vorher.".to_string()],
        pieces: vec![danywhere_core::collected_context::ContextPiece {
            text: "ein Stück".to_string(),
            app: None,
        }],
        ..marker_block()
    };
    let server = connected();
    server.answers(Ok(done("Server text.")));
    // "Bethli" resembles the term, and goes along as no hint.
    let processed = process(
        &server,
        &settings,
        "hallo Bethli",
        Some(SAID),
        Some(block.clone()),
    );
    assert_eq!(processed.final_text, "Server text.");

    let (model, job, limit) = server.ran().remove(0);
    assert_eq!(model, own());
    let prompts: Vec<JobPrompt> = danywhere_core::prompt_library::requested(&settings)
        .iter()
        .map(|prompt| JobPrompt {
            name: prompt.name.clone(),
            text: prompt.prompt.clone(),
        })
        .collect();
    assert!(!prompts.is_empty());
    let expected_limit = limit_of(&settings, "hallo Bethli", Some(SAID), Some(&block));
    assert_eq!(
        job,
        Job {
            text: "hallo Bethli".to_string(),
            instruction: Some(SAID.to_string()),
            prompts,
            known_terms: danywhere_core::word_lists::merged_vocabulary(&settings),
            context: JobContext::of(&block),
            // A model of the server's own is asked for no effort.
            effort: None,
            // And it is no request to OpenRouter.
            openrouter_way: None,
            time_limit_ms: u64::try_from(expected_limit.as_millis()).unwrap(),
            // A post-processing, not a check of the names.
            name_check: None,
            request_id: Some(danywhere_core::llm_request::id_of(&settings).to_string()),
        }
    );
    assert!(job.known_terms.contains(&"BeThLi".to_string()));
    let wire = serde_json::to_value(&job).expect("the job writes");
    assert!(wire.get("misheard").is_none(), "{wire}");
    assert!(job.context.is_some());
    // The server waits as long as the dictation may take.
    assert_eq!(limit, expected_limit);
    // The piece went along, and History says so.
    assert_eq!(processed.pieces_sent, block.pieces);
}

#[test]
fn the_profiles_provider_is_handed_on_with_its_model_its_key_and_its_effort() {
    let (url, provider) = Untouched::new();
    let mut settings = settings_with_effort(&url, "low");
    settings.server_address = "wss://server.example:8443".to_string();
    settings.server_post_processing = ServerPostProcessing::Forward;
    let effort = danywhere_core::post_process_effort::for_request(
        &settings,
        settings.active_post_process_provider().unwrap(),
        "model",
    );
    let server = connected();
    server.answers(Ok(JobDone {
        effort_refused: true,
        ..done("Server text.")
    }));
    let processed = process(&server, &settings, "hello", None, None);

    assert_eq!(processed.final_text, "Server text.");
    let (model, job, _) = server.ran().remove(0);
    assert_eq!(
        model,
        JobModel::Forwarded {
            provider: "openai".to_string(),
            model: "model".to_string(),
            api_key: Secret::new("sk-test"),
        }
    );
    assert_eq!(job.effort, effort);
    // History's step names the provider the server asked, and the server,
    // and keeps that the profile's key went to the server with the job.
    let details = processed.post_process_details;
    assert_eq!(
        details.server,
        Some(step_with_key(Some(SERVER), ServerPart::Ran))
    );
    assert_eq!(details.provider.as_deref(), Some("openai"));
    assert_eq!(details.model.as_deref(), Some("model"));
    // The model that refused the effort is the one the server asked.
    assert_eq!(
        processed.post_process_effort_refused_by.as_deref(),
        Some("model")
    );
    // A job for another provider says no way at OpenRouter.
    assert_eq!(job.openrouter_way, None);
    provider.check();
}

// ---- OpenRouter handed on: the way of its sign-in goes with the job ----
//
// What this computer adds to a request to OpenRouter (the data policy with
// credit, the free models to fall back on) the server has to add as well,
// and only this computer knows what the key's sign-in was for.

const HAIKU: &str = "anthropic/claude-haiku-5.5";
const FREE_MODELS: [&str; 4] = [
    "particle-ai/particle-1:free",
    "nvidia/nemotron-3.5-super-vl:free",
    "google/gemma-4-31b-it:free",
    "google/gemma-4-26b-a4b-it:free",
];

/// What a sign-in with OpenRouter left: for credit (`paid_only`), for the
/// free models (`free_only`), or from before the setup asked (neither), on
/// the free tier or with credit.
fn openrouter_connection(
    paid_only: bool,
    free_only: bool,
    free_tier: bool,
) -> OpenRouterConnection {
    OpenRouterConnection {
        free_tier,
        limit_usd: Some(10.0),
        free_models: if paid_only {
            Vec::new()
        } else {
            FREE_MODELS.iter().map(|model| model.to_string()).collect()
        },
        checked_at: 1_795_300_000,
        paid_only,
        free_only,
    }
}

/// Settings whose profile asks OpenRouter (reached at `url`, so that a
/// request from this computer would show), handed on by the server.
/// `connection` is what the sign-in left; `None`: the key was entered by
/// hand.
fn openrouter_settings(url: &str, connection: Option<OpenRouterConnection>) -> AppSettings {
    let mut settings = settings_at(url, ServerPostProcessing::Forward);
    let openrouter = settings
        .post_process_providers
        .iter_mut()
        .find(|provider| provider.id == "openrouter")
        .expect("the factory's OpenRouter");
    openrouter.base_url = url.to_string();
    settings.post_process_provider_id = "openrouter".to_string();
    settings
        .post_process_models
        .insert("openrouter".to_string(), HAIKU.to_string());
    settings
        .post_process_api_keys
        .insert("openrouter".to_string(), "sk-or-test".to_string());
    settings.openrouter_connection = connection;
    settings
}

/// A server with an open session that hands on to OpenRouter.
fn hands_on_to_openrouter() -> FakeServer {
    let server = FakeServer::default();
    server.connected(SERVER, offer(&["openrouter"]));
    server
}

#[test]
fn a_job_for_openrouter_says_the_way_of_the_profiles_sign_in() {
    let free = OpenRouterWay::Free {
        models: FREE_MODELS[..3]
            .iter()
            .map(|model| model.to_string())
            .collect(),
    };
    let cases = [
        (
            "signed in for credit, before topping up",
            Some(openrouter_connection(true, false, true)),
            OpenRouterWay::Credit,
        ),
        (
            "signed in for credit",
            Some(openrouter_connection(true, false, false)),
            OpenRouterWay::Credit,
        ),
        (
            "signed in for the free models, on an account with credit",
            Some(openrouter_connection(false, true, false)),
            free.clone(),
        ),
        (
            "signed in before the setup asked, on the free tier",
            Some(openrouter_connection(false, false, true)),
            free.clone(),
        ),
        (
            "signed in before the setup asked, with credit",
            Some(openrouter_connection(false, false, false)),
            OpenRouterWay::Credit,
        ),
        ("a key entered by hand", None, OpenRouterWay::ByHand),
    ];
    for (name, connection, way) in cases {
        let (url, provider) = Untouched::new();
        let settings = openrouter_settings(&url, connection);
        let server = hands_on_to_openrouter();
        server.answers(Ok(done("Server text.")));
        let processed = process(&server, &settings, "hello", None, None);
        assert_eq!(processed.final_text, "Server text.", "{name}");

        let (model, job, _) = server.ran().remove(0);
        assert_eq!(
            model,
            JobModel::Forwarded {
                provider: "openrouter".to_string(),
                model: HAIKU.to_string(),
                api_key: Secret::new("sk-or-test"),
            },
            "{name}"
        );
        assert_eq!(job.openrouter_way, Some(way), "{name}");
        // What the server builds from the way is what this computer would
        // have added to its own request, field for field.
        let from_here = crate::post_process_signin::openrouter_account::openrouter_request_fields(
            &settings,
            "openrouter",
        );
        assert_eq!(
            job.openrouter_way
                .as_ref()
                .map(OpenRouterWay::request_fields),
            Some(from_here),
            "{name}"
        );
        // Nothing went to OpenRouter from this computer.
        provider.check();
    }
}

// The rule over all of it, at this end: whatever this computer would send
// with the data policy leaves it with the way that says so.
#[test]
fn a_dictation_this_computer_would_send_with_the_data_policy_says_so_to_the_server() {
    let (url, provider) = Untouched::new();
    let settings = openrouter_settings(&url, Some(openrouter_connection(true, false, true)));
    assert_eq!(
        serde_json::Value::Object(
            crate::post_process_signin::openrouter_account::openrouter_request_fields(
                &settings,
                "openrouter"
            )
        ),
        serde_json::json!({"provider": {"data_collection": "deny"}})
    );
    let server = hands_on_to_openrouter();
    server.answers(Ok(done("Server text.")));
    process(&server, &settings, "hello", None, None);
    let (_, job, _) = server.ran().remove(0);
    assert_eq!(job.openrouter_way, Some(OpenRouterWay::Credit));
    assert_eq!(
        danywhere_core::server_protocol::required_by(&job),
        vec![danywhere_core::server_protocol::OPENROUTER_WAY.to_string()]
    );
    provider.check();
}

// New app, old server: a server of a build before the way refuses the job
// for what it requires. As it comes, the text then goes out as dictated,
// with the notice; the job is not handed over again, and nothing goes to
// OpenRouter from this computer.
#[test]
fn a_server_that_does_not_know_the_way_post_processes_nothing_for_openrouter() {
    let (url, provider) = Untouched::new();
    let settings = openrouter_settings(&url, Some(openrouter_connection(true, false, false)));
    assert_eq!(
        settings.server_post_processing_fallback,
        ServerFallback::KeepText
    );
    let server = hands_on_to_openrouter();
    server.answers(Err(ServerJobError::Refused(ErrorCode::UnmetRequirement)));
    let processed = process(&server, &settings, "hello", None, None);
    assert_eq!(processed.final_text, "hello");
    assert_eq!(processed.post_processed_text, None);
    assert_eq!(
        processed.post_process_failure,
        Some(PostProcessFailure::server_did_not())
    );
    assert_eq!(server.ran().len(), 1);
    provider.check();
}

#[test]
fn a_provider_only_this_computer_can_ask_is_never_handed_on() {
    // The server would hand on to anyone; the profile's provider is one
    // whose address only this computer knows.
    let url = serve_once(POLISHED);
    let mut settings = settings_at(&url, ServerPostProcessing::Forward);
    let custom = settings
        .post_process_providers
        .iter_mut()
        .find(|provider| provider.id == "custom")
        .expect("the factory's provider with an address of one's own");
    custom.base_url = url.clone();
    custom.supports_structured_output = false;
    settings.post_process_provider_id = "custom".to_string();
    settings
        .post_process_models
        .insert("custom".to_string(), "model".to_string());
    let server = FakeServer::default();
    server.connected(SERVER, offer(&["custom", "openai"]));
    let processed = process(&server, &settings, "hello", None, None);
    assert_eq!(processed.final_text, "polished");
    assert!(server.ran().is_empty());
    assert_eq!(processed.post_process_details.server, None);
}

/// What the server does in a case of the two tests below, and what History
/// says of it when the profile's provider took over.
struct NotRunCase {
    name: &'static str,
    server: FakeServer,
    /// How often the server was handed the job.
    handed: usize,
    says: StepServer,
}

fn not_run_cases() -> Vec<NotRunCase> {
    let no_session = FakeServer::default();
    let other_model = FakeServer::default();
    other_model.connected(
        SERVER,
        PostProcessOffer {
            models: vec![OfferedLlm {
                id: "qwen-3.5-9b".to_string(),
            }],
            ..offer(&[])
        },
    );
    let refuses = connected();
    refuses.answers(Err(ServerJobError::Refused(ErrorCode::QueueFull)));
    let loses = connected();
    loses.answers(Err(ServerJobError::Lost { sent: true }));
    // The session was open when the app looked, and gone when the job was
    // to go: the client says that nothing went out.
    let loses_unsent = connected();
    loses_unsent.answers(Err(ServerJobError::Lost { sent: false }));
    // Larger than the server takes: the client doesn't send it.
    let too_large = connected();
    too_large.answers(Err(ServerJobError::NotSent(ErrorCode::RequestTooLarge)));
    vec![
        NotRunCase {
            name: "no session",
            server: no_session,
            handed: 0,
            says: step(None, ServerPart::Unreachable, false),
        },
        NotRunCase {
            name: "the model isn't offered",
            server: other_model,
            handed: 0,
            says: step(Some(SERVER), ServerPart::NotOffered, false),
        },
        NotRunCase {
            name: "the server refuses the job",
            server: refuses,
            handed: 1,
            says: step(Some(SERVER), ServerPart::Failed, true),
        },
        NotRunCase {
            name: "the session ends before the answer",
            server: loses,
            handed: 1,
            // No answer came: the server may have got it, not surely.
            says: step(Some(SERVER), ServerPart::Unreachable, true).sent_unsure(),
        },
        NotRunCase {
            name: "the session is gone when the job is to go",
            server: loses_unsent,
            handed: 1,
            says: step(Some(SERVER), ServerPart::Unreachable, false),
        },
        NotRunCase {
            name: "the job is larger than the server takes",
            server: too_large,
            handed: 1,
            says: step(Some(SERVER), ServerPart::Failed, false),
        },
    ]
}

#[test]
fn as_it_comes_a_server_that_does_not_run_it_leaves_the_text_as_dictated() {
    for case in not_run_cases() {
        let (url, provider) = Untouched::new();
        let settings = settings_at(&url, model_setting());
        assert_eq!(
            settings.server_post_processing_fallback,
            ServerFallback::KeepText
        );
        let processed = process(&case.server, &settings, "hello", None, Some(marker_block()));
        assert_eq!(processed.final_text, "hello", "{}", case.name);
        assert_eq!(processed.post_processed_text, None, "{}", case.name);
        assert_eq!(
            processed.post_process_failure,
            Some(PostProcessFailure::server_did_not()),
            "{}",
            case.name
        );
        assert!(!processed.post_process_server_fallback, "{}", case.name);
        assert_eq!(case.server.ran().len(), case.handed, "{}", case.name);
        // The context left this computer only with a job that was handed
        // over.
        assert_eq!(
            processed.context_entry_ids,
            if case.says.sent { vec![1] } else { Vec::new() },
            "{}",
            case.name
        );
        // Nothing went to another provider.
        provider.check();
    }
}

#[test]
fn with_the_way_back_on_the_profiles_provider_takes_over_and_history_says_why() {
    for case in not_run_cases() {
        let url = serve_once(POLISHED);
        let mut settings = settings_at(&url, model_setting());
        settings.server_post_processing_fallback = ServerFallback::ProfileProvider;
        let processed = process(&case.server, &settings, "hello", None, None);
        assert_eq!(processed.final_text, "polished", "{}", case.name);
        assert_eq!(processed.post_process_failure, None, "{}", case.name);
        assert!(processed.post_process_server_fallback, "{}", case.name);
        assert_eq!(case.server.ran().len(), case.handed, "{}", case.name);
        let details = processed.post_process_details;
        assert_eq!(details.server, Some(case.says), "{}", case.name);
        // What computed: the profile's provider and model.
        assert_eq!(details.provider.as_deref(), Some("openai"), "{}", case.name);
        assert_eq!(details.model.as_deref(), Some("model"), "{}", case.name);
    }
}

#[test]
fn a_job_to_hand_on_that_the_server_got_says_that_the_key_went_with_it() {
    // (User, 2026-12-08: History's line "Sent" says on the way back too
    // that the profile's API key went to the server.) The job to hand on
    // carries the key. A server that got it and didn't get it done has the
    // key all the same; a job that never went out took none along.
    let cases = [
        (
            ServerJobError::Refused(ErrorCode::QueueFull),
            step_with_key(Some(SERVER), ServerPart::Failed),
        ),
        (
            ServerJobError::Lost { sent: true },
            step_with_key(Some(SERVER), ServerPart::Unreachable).sent_unsure(),
        ),
        (
            ServerJobError::Lost { sent: false },
            step(Some(SERVER), ServerPart::Unreachable, false),
        ),
        (
            ServerJobError::NotSent(ErrorCode::RequestTooLarge),
            step(Some(SERVER), ServerPart::Failed, false),
        ),
    ];
    for (answer, says) in cases {
        let url = serve_once(POLISHED);
        let mut settings = settings_at(&url, ServerPostProcessing::Forward);
        settings.server_post_processing_fallback = ServerFallback::ProfileProvider;
        let server = connected();
        server.answers(Err(answer.clone()));
        let processed = process(&server, &settings, "hello", None, None);
        assert_eq!(processed.final_text, "polished", "{answer:?}");
        assert_eq!(server.ran().len(), 1, "{answer:?}");
        assert_eq!(
            processed.post_process_details.server,
            Some(says),
            "{answer:?}"
        );
    }
    // A model of the server's own is asked without a key, whatever becomes
    // of the job: `not_run_cases` says so for each case, and here for one
    // that ran.
    let (url, provider) = Untouched::new();
    let server = connected();
    server.answers(Ok(done("Server text.")));
    let processed = process(
        &server,
        &settings_at(&url, model_setting()),
        "hello",
        None,
        None,
    );
    assert_eq!(
        processed.post_process_details.server,
        Some(step(Some(SERVER), ServerPart::Ran, true))
    );
    provider.check();
}

#[test]
fn the_way_back_needs_a_provider_that_is_set_up() {
    // The user allows the way back, but the profile has no key: there is
    // nobody to go back to, and the notice says the server didn't, not that
    // a key is missing.
    let (url, provider) = Untouched::new();
    let mut settings = settings_at(&url, model_setting());
    settings.server_post_processing_fallback = ServerFallback::ProfileProvider;
    settings.post_process_api_keys.clear();
    let server = FakeServer::default();
    let processed = process(&server, &settings, "hello", None, None);
    assert_eq!(processed.final_text, "hello");
    assert_eq!(
        processed.post_process_failure,
        Some(PostProcessFailure::server_did_not())
    );
    assert!(!processed.post_process_server_fallback);
    provider.check();
}

#[test]
fn a_post_processing_that_failed_on_the_server_has_failed_whatever_the_way_back() {
    for (answer, reason) in [
        (
            ServerJobError::Failed(FailureReason::EmptyReply),
            FailureReason::EmptyReply,
        ),
        (ServerJobError::TimedOut, FailureReason::Timeout),
    ] {
        let (url, provider) = Untouched::new();
        let mut settings = settings_at(&url, model_setting());
        settings.server_post_processing_fallback = ServerFallback::ProfileProvider;
        let server = connected();
        server.answers(Err(answer));
        let processed = process(&server, &settings, "hello", None, None);
        assert_eq!(processed.final_text, "hello", "{reason:?}");
        let limit = limit_of(&settings, "hello", None, None);
        assert_eq!(
            processed.post_process_failure,
            Some(PostProcessFailure::on_server(
                &settings,
                &own(),
                reason.clone(),
                limit
            )),
            "{reason:?}"
        );
        assert!(!processed.post_process_server_fallback, "{reason:?}");
        // It ran, and it is not asked of anyone else.
        assert_eq!(server.ran().len(), 1, "{reason:?}");
        provider.check();
    }
}

#[test]
fn the_servers_own_model_takes_a_profile_that_has_no_provider_set_up() {
    let (url, provider) = Untouched::new();
    let mut settings = settings_at(&url, model_setting());
    // As a new installation: no key, and the setup never finished.
    settings.post_process_api_keys.clear();
    settings.post_process_setup.finished = false;
    let server = connected();
    server.answers(Ok(done("Server text.")));
    let asked = std::sync::Mutex::new(Vec::new());
    let processed = danywhere_core::runtime::block_on(super::super::process_transcription_through(
        Some(&server as &dyn ServerPostProcess),
        None,
        None,
        &settings,
        "hello",
        None,
        true,
        None,
        |instructions| {
            asked.lock().unwrap().push(instructions.to_string());
            Some(marker_block())
        },
        None,
    ));
    assert_eq!(processed.final_text, "Server text.");
    assert_eq!(processed.post_process_failure, None);
    // Its context is built as for any post-processing that will be sent.
    assert_eq!(asked.into_inner().unwrap().len(), 1);
    assert_eq!(processed.context_entry_ids, vec![1]);
    provider.check();
}

#[test]
fn without_a_prompt_and_an_instruction_the_server_is_not_asked() {
    let (url, provider) = Untouched::new();
    let mut settings = settings_at(&url, model_setting());
    for entry in settings.post_process_prompt_order.iter_mut() {
        entry.active = false;
    }
    let server = connected();
    let processed = process(&server, &settings, "hello", None, None);
    assert_eq!(processed.final_text, "hello");
    assert_eq!(
        processed.post_process_failure,
        Some(PostProcessFailure::on_server(
            &settings,
            &own(),
            FailureReason::NoPrompt,
            limit_of(&settings, "hello", None, None)
        ))
    );
    assert!(server.ran().is_empty());
    provider.check();
}

#[test]
fn a_dictation_without_speech_is_skipped_before_any_server() {
    let (url, provider) = Untouched::new();
    let settings = settings_at(&url, model_setting());
    let server = connected();
    let processed = process(&server, &settings, "   ", None, None);
    assert_eq!(processed.final_text, "   ");
    assert_eq!(processed.post_process_failure, None);
    assert!(server.ran().is_empty());
    provider.check();
}

/// A server whose model never answers.
pub(super) struct NeverAnswers;

impl ServerPostProcess for NeverAnswers {
    fn offer(&self) -> Option<ServerOffer> {
        Some(ServerOffer {
            server: SERVER.to_string(),
            post_process: offer(&[]),
        })
    }

    fn offer_within(
        &self,
        _wait: Duration,
    ) -> Pin<Box<dyn Future<Output = Option<ServerOffer>> + Send + '_>> {
        Box::pin(std::future::ready(self.offer()))
    }

    fn run(
        &self,
        _model: JobModel,
        _job: Job,
        _limit: Duration,
    ) -> Pin<Box<dyn Future<Output = Result<JobDone, ServerJobError>> + Send + '_>> {
        Box::pin(std::future::pending())
    }

    fn warm(&self, _model: JobModel, _job: Job) {}
}

#[test]
fn a_server_that_runs_out_of_the_dictation_s_time_is_given_up_and_named() {
    let (url, provider) = Untouched::new();
    let mut settings = settings_at(&url, model_setting());
    settings.server_post_processing_fallback = ServerFallback::ProfileProvider;
    // The shortest limit the settings allow.
    settings.post_process_timeout_secs = 5;
    let limit = limit_of(&settings, "hello", None, None);
    assert_eq!(limit, Duration::from_secs(5));
    let started = std::time::Instant::now();
    // On a thread of its own: a limit that isn't kept fails the test rather
    // than holding it forever. 30 s are far past the limit, for a busy
    // machine, and short of Handy's fixed 60 s.
    let (done, ended) = std::sync::mpsc::channel();
    let asked = settings.clone();
    std::thread::spawn(move || {
        let _ = done.send(process(&NeverAnswers, &asked, "hello", None, None));
    });
    let processed = ended
        .recv_timeout(Duration::from_secs(30))
        .expect("the limit of 5 s ends the post-processing");
    let elapsed = started.elapsed();
    assert_eq!(processed.final_text, "hello");
    // The notice names the server's model, not the profile's provider,
    // which was never asked.
    assert_eq!(
        processed.post_process_failure,
        Some(PostProcessFailure::on_server(
            &settings,
            &own(),
            FailureReason::Timeout,
            limit
        ))
    );
    // Not before the time is up; how long after it depends on how busy the
    // machine is.
    assert!(
        elapsed >= Duration::from_millis(4900),
        "gave up after {elapsed:?}"
    );
    provider.check();
}

#[test]
fn without_a_server_set_the_profile_s_provider_post_processes_as_ever() {
    // The setting is left from a server that was set once; a client still
    // has a session that is about to end.
    for setting in [model_setting(), ServerPostProcessing::Forward] {
        let url = serve_once(POLISHED);
        let mut settings = settings_at(&url, setting);
        settings.server_address = String::new();
        let server = connected();
        let processed = process(&server, &settings, "hello", None, None);
        assert_eq!(processed.final_text, "polished");
        assert_eq!(processed.post_process_failure, None);
        assert!(server.ran().is_empty());
        assert_eq!(processed.post_process_details.server, None);
        assert!(!processed.post_process_server_fallback);
    }
}

#[test]
fn with_the_server_switched_off_the_profile_s_provider_post_processes_as_ever() {
    // The switch "Use Server" of the page Server is off: the address, the
    // key and the setting stay stored, and the link has no session.
    for setting in [model_setting(), ServerPostProcessing::Forward] {
        let url = serve_once(POLISHED);
        let mut settings = settings_at(&url, setting);
        settings.server_enabled = false;
        let server = FakeServer::default();
        let processed = process(&server, &settings, "hello", None, None);
        assert_eq!(processed.final_text, "polished");
        assert_eq!(processed.post_process_failure, None);
        assert!(server.ran().is_empty());
        // History says nothing of a server that wasn't in use.
        assert_eq!(processed.post_process_details.server, None);
        assert!(!processed.post_process_server_fallback);
    }
    // Nor does a session that is about to end get the dictation.
    let url = serve_once(POLISHED);
    let mut settings = settings_at(&url, model_setting());
    settings.server_enabled = false;
    let server = connected();
    let processed = process(&server, &settings, "hello", None, None);
    assert_eq!(processed.final_text, "polished");
    assert!(server.ran().is_empty());
}

// ---- The warm-up at a dictation's start (`model_warmup::start_through`) --

#[test]
fn with_the_server_switched_off_this_computer_warms_up() {
    let url = "http://127.0.0.1:1";
    let mut settings = settings_at(url, model_setting());
    settings.server_enabled = false;
    // No session, as the link has no target; and a session about to end.
    assert_eq!(
        warm_up(Some(&FakeServer::default()), &settings),
        WarmUp::Here
    );
    let server = connected();
    assert_eq!(warm_up(Some(&server), &settings), WarmUp::Here);
    assert!(server.warmed().is_empty());
}

#[test]
fn a_dictation_that_begins_lets_the_servers_own_model_read_ahead() {
    let (url, provider) = Untouched::new();
    let mut settings = settings_at(&url, model_setting());
    settings.custom_words = vec!["BeThLi".to_string()];
    let server = connected();
    assert_eq!(warm_up(Some(&server), &settings), WarmUp::AtServer);

    let warmed = server.warmed();
    assert_eq!(warmed.len(), 1);
    let (model, job) = &warmed[0];
    assert_eq!(model, &own());
    // What a dictation's job will begin with, and no text yet.
    let prompts: Vec<JobPrompt> = danywhere_core::prompt_library::requested(&settings)
        .iter()
        .map(|prompt| JobPrompt {
            name: prompt.name.clone(),
            text: prompt.prompt.clone(),
        })
        .collect();
    assert!(!prompts.is_empty());
    assert_eq!(
        job,
        &Job {
            prompts,
            known_terms: danywhere_core::word_lists::merged_vocabulary(&settings),
            // The computer's id: the warm-up's start is the job's.
            request_id: Some(danywhere_core::llm_request::id_of(&settings).to_string()),
            ..Job::default()
        }
    );
    assert!(job.known_terms.contains(&"BeThLi".to_string()));
    // No job ran, and nothing was loaded for the profile's provider.
    assert!(server.ran().is_empty());
    provider.check();
}

#[test]
fn a_provider_s_model_reads_nothing_ahead_and_its_key_stays_here() {
    let (url, provider) = Untouched::new();
    let settings = settings_at(&url, ServerPostProcessing::Forward);
    let server = connected();
    // The server will hand the dictation on: nothing to load here, and
    // nothing to send before there is a dictation.
    assert_eq!(warm_up(Some(&server), &settings), WarmUp::AtServer);
    assert!(server.warmed().is_empty());
    assert!(server.ran().is_empty());
    provider.check();
}

#[test]
fn where_the_server_does_not_post_process_the_warm_up_follows_the_way_back() {
    let url = "http://127.0.0.1:1";
    // As it comes, and without a server set: this computer's warm-up.
    let off = settings_at(url, ServerPostProcessing::Off);
    let server = connected();
    assert_eq!(warm_up(Some(&server), &off), WarmUp::Here);
    let mut unset = settings_at(url, model_setting());
    unset.server_address = String::new();
    assert_eq!(warm_up(Some(&server), &unset), WarmUp::Here);
    assert!(server.warmed().is_empty());

    // The server was to and can't: nothing warms up, since nothing will go
    // to another provider; with the way back on, this computer's does.
    let mut settings = settings_at(url, model_setting());
    for case in not_run_cases() {
        // A job would be refused or lost only once it is handed over.
        if case.handed > 0 {
            continue;
        }
        settings.server_post_processing_fallback = ServerFallback::KeepText;
        assert_eq!(
            warm_up(Some(&case.server), &settings),
            WarmUp::Nowhere,
            "{}",
            case.name
        );
        settings.server_post_processing_fallback = ServerFallback::ProfileProvider;
        assert_eq!(
            warm_up(Some(&case.server), &settings),
            WarmUp::Here,
            "{}",
            case.name
        );
        assert!(case.server.warmed().is_empty(), "{}", case.name);
    }
    // Without a client at all, as in a run without a window.
    settings.server_post_processing_fallback = ServerFallback::KeepText;
    assert_eq!(warm_up(None, &settings), WarmUp::Nowhere);
}

// ---- Waiting for a session (user, 2026-12-08: as the recognition does) ----

/// A server without a session, where one opens for whoever waits for it: it
/// offers `post_process`.
fn coming(post_process: PostProcessOffer) -> FakeServer {
    let server = FakeServer::default();
    server.comes(SERVER, post_process);
    server
}

#[test]
fn without_a_session_the_post_processing_waits_for_one_and_the_server_runs_it() {
    // The app just started, or the connection went: the session opens while
    // the dictation waits.
    let (url, provider) = Untouched::new();
    let settings = settings_at(&url, model_setting());
    let server = coming(offer(&["openai"]));
    server.answers(Ok(done("Server text.")));
    let processed = process(&server, &settings, "hello", None, None);
    assert_eq!(processed.final_text, "Server text.");
    assert_eq!(processed.post_process_failure, None);
    assert_eq!(server.ran().len(), 1);
    assert_eq!(
        processed.post_process_details.server,
        Some(step(Some(SERVER), ServerPart::Ran, true))
    );
    // Three seconds, as a run of a whole recording waits for one.
    assert_eq!(server.waits(), vec![Duration::from_secs(3)]);
    provider.check();
}

#[test]
fn a_session_that_opens_without_the_model_is_named_and_not_asked() {
    // The session that opens offers another model: the server is there and
    // doesn't offer this one, which is not "no session".
    let other = PostProcessOffer {
        models: vec![OfferedLlm {
            id: "qwen-3.5-9b".to_string(),
        }],
        ..offer(&[])
    };
    let url = serve_once(POLISHED);
    let mut settings = settings_at(&url, model_setting());
    settings.server_post_processing_fallback = ServerFallback::ProfileProvider;
    let server = coming(other);
    let processed = process(&server, &settings, "hello", None, None);
    assert_eq!(processed.final_text, "polished");
    assert!(server.ran().is_empty());
    assert_eq!(
        processed.post_process_details.server,
        Some(step(Some(SERVER), ServerPart::NotOffered, false))
    );
}

#[test]
fn a_server_that_stays_away_is_waited_for_once_and_then_it_is_as_it_was() {
    let (url, provider) = Untouched::new();
    let settings = settings_at(&url, model_setting());
    let server = FakeServer::default();
    let processed = process(&server, &settings, "hello", None, Some(marker_block()));
    // As before the wait: the text as dictated, with the notice, and
    // nothing of the dictation left this computer.
    assert_eq!(processed.final_text, "hello");
    assert_eq!(processed.post_processed_text, None);
    assert_eq!(
        processed.post_process_failure,
        Some(PostProcessFailure::server_did_not())
    );
    assert!(server.ran().is_empty());
    assert_eq!(processed.context_entry_ids, Vec::<i64>::new());
    provider.check();
    // It was given its three seconds, once.
    assert_eq!(server.waits(), vec![Duration::from_secs(3)]);
}

#[test]
fn nobody_waits_for_a_session_where_the_server_is_not_to_post_process() {
    let off = |url: &str| settings_at(url, ServerPostProcessing::Off);
    let switched_off = |url: &str| {
        let mut settings = settings_at(url, model_setting());
        settings.server_enabled = false;
        settings
    };
    let unset = |url: &str| {
        let mut settings = settings_at(url, model_setting());
        settings.server_address = String::new();
        settings
    };
    // A case's settings, made from the address of its provider.
    type SettingsAt<'a> = &'a dyn Fn(&str) -> AppSettings;
    let cases: [(&str, SettingsAt); 3] = [
        ("as it comes", &off),
        ("the server switched off", &switched_off),
        ("no server entered", &unset),
    ];
    for (name, settings) in cases {
        let url = serve_once(POLISHED);
        let server = coming(offer(&["openai"]));
        let processed = process(&server, &settings(&url), "hello", None, None);
        assert_eq!(processed.final_text, "polished", "{name}");
        assert!(server.waits().is_empty(), "{name}");
        // Nobody waited, so the session that was coming never opened.
        assert_eq!(server.offer(), None, "{name}");
        assert!(server.ran().is_empty(), "{name}");
    }
}

#[test]
fn a_wait_for_a_session_is_never_longer_than_the_dictation_may_take() {
    let settings = settings_at("http://127.0.0.1:1", model_setting());
    let server = FakeServer::default();
    let dictation = Dictation {
        text: "hello",
        instruction: None,
        context: None,
        limit: Duration::from_secs(1),
    };
    let attempted = danywhere_core::runtime::block_on(attempt(
        Some(&server),
        &settings,
        &dictation,
        &AtServer::default(),
    ));
    assert_eq!(
        attempted,
        Attempt::NotRun(step(None, ServerPart::Unreachable, false))
    );
    assert_eq!(server.waits(), vec![Duration::from_secs(1)]);
}

#[test]
fn the_warm_up_waits_for_no_session() {
    // A recording that begins holds nothing up: its warm-up asks once.
    let settings = settings_at("http://127.0.0.1:1", model_setting());
    let server = coming(offer(&["openai"]));
    assert_eq!(warm_up(Some(&server), &settings), WarmUp::Nowhere);
    assert!(server.waits().is_empty());
    assert!(server.warmed().is_empty());
}

// DanyWhere: a post-processing through a server that gave no text keeps
// whom its request went to and how far it got (`failed_request`), for
// History's line "Sent", which said "nothing" for each of these.

use danywhere_core::failed_request::{FailedRequest, ProviderReached, Reached, ServerReached};

/// The failed request `processed` keeps, its time checked and set to 0.
fn failed_request(processed: &ProcessedTranscription) -> FailedRequest {
    let mut request = processed
        .failed_request()
        .cloned()
        .expect("a failure keeps its request");
    assert!(request.at > 1_700_000_000, "{}", request.at);
    request.at = 0;
    request
}

fn at_server(name: Option<&str>, reached: Reached, with_key: bool) -> Option<ServerReached> {
    Some(ServerReached {
        name: name.map(str::to_string),
        reached,
        with_key,
    })
}

fn to_provider(reached: Reached, through_server: bool) -> Option<ProviderReached> {
    Some(ProviderReached {
        id: "openai".to_string(),
        model: Some("model".to_string()),
        reached,
        through_server,
    })
}

#[test]
fn a_server_that_did_not_run_it_says_whether_it_got_it() {
    let reached = [
        ("no session", None, Reached::No),
        ("the model isn't offered", Some(SERVER), Reached::No),
        ("the server refuses the job", Some(SERVER), Reached::Yes),
        (
            "the session ends before the answer",
            Some(SERVER),
            Reached::Maybe,
        ),
        (
            "the session is gone when the job is to go",
            Some(SERVER),
            Reached::No,
        ),
        (
            "the job is larger than the server takes",
            Some(SERVER),
            Reached::No,
        ),
    ];
    for (case, (name, server, expected)) in not_run_cases().into_iter().zip(reached) {
        assert_eq!(case.name, name);
        let (url, provider) = Untouched::new();
        let settings = settings_at(&url, model_setting());
        let processed = process(&case.server, &settings, "hello", None, None);
        assert_eq!(
            failed_request(&processed),
            FailedRequest {
                // A model of the server's own: no key, no provider.
                server: at_server(server, expected, false),
                ..FailedRequest::new(0)
            },
            "{name}"
        );
        provider.check();
    }
}

#[test]
fn a_post_processing_that_failed_at_the_server_reached_it() {
    // The server's own model. A job without an answer in its time ran out
    // of this computer's time, not the server's: it may have reached it.
    for (answer, reached) in [
        (
            ServerJobError::Failed(FailureReason::EmptyReply),
            Reached::Yes,
        ),
        (ServerJobError::TimedOut, Reached::Maybe),
    ] {
        let (url, _provider) = Untouched::new();
        let settings = settings_at(&url, model_setting());
        let server = connected();
        server.answers(Err(answer.clone()));
        let processed = process(&server, &settings, "hello", None, None);
        assert_eq!(
            failed_request(&processed),
            FailedRequest {
                server: at_server(Some(SERVER), reached, false),
                ..FailedRequest::new(0)
            },
            "{answer:?}"
        );
    }
    // Handed on: the provider refused the key the server handed on with
    // the job, so the job, the key and the dictation reached it; one the
    // server lost may have gone on.
    for (answer, server_reached, provider_reached) in [
        (
            ServerJobError::Failed(FailureReason::KeyRefused),
            Reached::Yes,
            Reached::Yes,
        ),
        (
            ServerJobError::Failed(FailureReason::Unreachable),
            Reached::Yes,
            Reached::No,
        ),
        (ServerJobError::TimedOut, Reached::Maybe, Reached::Maybe),
        (
            ServerJobError::Lost { sent: true },
            Reached::Maybe,
            Reached::Maybe,
        ),
    ] {
        let (url, _provider) = Untouched::new();
        let settings = settings_at(&url, ServerPostProcessing::Forward);
        let server = connected();
        server.answers(Err(answer.clone()));
        let processed = process(&server, &settings, "hello", None, None);
        assert_eq!(
            failed_request(&processed),
            FailedRequest {
                server: at_server(Some(SERVER), server_reached, true),
                provider: to_provider(provider_reached, true),
                ..FailedRequest::new(0)
            },
            "{answer:?}"
        );
    }
}

#[test]
fn the_way_back_that_failed_too_names_the_server_and_the_provider() {
    // The server refused the job; the profile's provider, asked from this
    // computer then, refused the key: both got the dictation.
    let url = super::serve_once_with(
        "401 Unauthorized",
        r#"{"error":{"message":"Incorrect API key provided"}}"#,
    );
    let mut settings = settings_at(&url, model_setting());
    settings.server_post_processing_fallback = ServerFallback::ProfileProvider;
    let server = connected();
    server.answers(Err(ServerJobError::Refused(ErrorCode::QueueFull)));
    let processed = process(&server, &settings, "hello", None, None);
    assert_eq!(
        failed_request(&processed),
        FailedRequest {
            server: at_server(Some(SERVER), Reached::Yes, false),
            provider: to_provider(Reached::Yes, false),
            ..FailedRequest::new(0)
        }
    );
    // Without a session the server got nothing, and the provider, which
    // can't be reached, nothing either.
    let mut settings = settings_at(
        &danywhere_core::llm_test_server::no_server(),
        model_setting(),
    );
    settings.server_post_processing_fallback = ServerFallback::ProfileProvider;
    let processed = process(&FakeServer::default(), &settings, "hello", None, None);
    let request = failed_request(&processed);
    assert!(!request.left_this_computer(), "{request:?}");
}

#[test]
fn a_job_still_at_the_server_when_the_time_ran_out_may_have_reached_it() {
    let (url, provider) = Untouched::new();
    let mut settings = settings_at(&url, model_setting());
    settings.post_process_timeout_secs = 5;
    let (done, ended) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = done.send(process(&NeverAnswers, &settings, "hello", None, None));
    });
    let processed = ended
        .recv_timeout(Duration::from_secs(30))
        .expect("the limit of 5 s ends the post-processing");
    assert_eq!(
        failed_request(&processed),
        FailedRequest {
            server: at_server(Some(SERVER), Reached::Maybe, false),
            ..FailedRequest::new(0)
        }
    );
    provider.check();
}

// The redo of an old entry that kept a selection sends it as a piece, so its
// job requires `collected_context`, which a server of 0.10.1 and before
// doesn't know: such a server refuses the job before it reads the text.
// That is no mute failure: as it comes the text stays and the notice says
// that the server didn't post-process; with the way back the profile's
// provider takes over from this computer, with the selection.
#[test]
fn an_older_server_refuses_a_kept_selection_and_says_so() {
    let instruction = Some("mach das höflicher");
    let block = || super::kept_selection::kept_selection_block(super::CURT, "", instruction);
    let server = connected();
    server.answers(Err(ServerJobError::Refused(ErrorCode::UnmetRequirement)));
    let (url, provider) = Untouched::new();
    let settings = settings_at(&url, model_setting());
    let processed = process(&server, &settings, "", instruction, Some(block()));
    let (_, job, _) = server.ran().remove(0);
    assert!(danywhere_core::server_protocol::required_by(&job)
        .contains(&danywhere_core::server_protocol::COLLECTED_CONTEXT.to_string()));
    assert_eq!(processed.final_text, "");
    assert_eq!(processed.post_processed_text, None);
    assert_eq!(
        processed.post_process_failure,
        Some(PostProcessFailure::server_did_not())
    );
    provider.check();

    let server = connected();
    server.answers(Err(ServerJobError::Refused(ErrorCode::UnmetRequirement)));
    let (url, sent) = super::serve_once_capturing(
        r#"{"choices":[{"message":{"content":"Die Unterlagen fehlen leider noch. Könntest du sie mir bitte bis morgen schicken?"}}]}"#,
    );
    let mut settings = settings_at(&url, model_setting());
    settings.server_post_processing_fallback = ServerFallback::ProfileProvider;
    let processed = process(&server, &settings, "", instruction, Some(block()));
    assert!(processed.post_process_server_fallback);
    assert_eq!(processed.post_process_failure, None);
    assert_eq!(
        processed.final_text,
        "Die Unterlagen fehlen leider noch. Könntest du sie mir bitte bis morgen schicken?"
    );
    let request = sent
        .recv_timeout(Duration::from_secs(5))
        .expect("a request");
    let curt_start: String = super::CURT.chars().take(20).collect();
    assert!(request.contains(&curt_start), "{request}");
}

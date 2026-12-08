//! DanyWhere Server: a job handed on to its provider ([`Forwarder`]).
//!
//! A job for a provider names the provider by its id, its model and the key
//! to reach it with; **where** the provider is reached it never says. The
//! address, the format and whether the provider takes a schema come from
//! the factory list of the core (`settings/defaults.rs`), the same list the
//! app asks its providers by, so a job asks through the server as it would
//! from the app. Anyone with an access key could otherwise have the server
//! call addresses in its operator's network.
//!
//! What only the app's own computer can ask is never handed on, whatever a
//! configuration allows (`post_process_place::stays_here`): a model that
//! computer holds, a sign-in whose tokens change, an address its user
//! entered.
//!
//! The key of a job is used for its request and nothing else: it reaches no
//! log line and no error.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use danywhere_core::post_process_job::{Job, JobDone, JobFailure};
use danywhere_core::post_process_place::stays_here;
use danywhere_core::settings::{
    default_post_process_providers_for, PostProcessProvider, Secret, SystemFacts,
};
use tokio::runtime::Handle;

use crate::job_run::{run_blocking, AskedProvider, LONGEST_JOB};
use crate::post_process::{Forwarder, JobError};

/// The provider that is asked to skip reasoning unless a job asks for an
/// effort, as the app asks it (`src-tauri/src/actions.rs`, `ProfileModel`;
/// the app's other such provider, "custom", is never handed on).
const SKIPS_REASONING: &str = "openrouter";

/// What a job gets whose provider this forwarder doesn't hand on to. The
/// queue refuses such a job before it gets here, so this is the answer to
/// a forwarder asked past its queue: nothing leaves the server.
pub const NOT_HANDED_ON: JobError = (JobFailure::NoProvider, None);

/// Why a provider is one the server can't be allowed to hand jobs on to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotForwardable {
    /// The factory list names no such provider.
    Unknown,
    /// Only the app's own computer can ask it.
    StaysHere,
}

/// Every provider of the factory list, as on a computer that holds no model
/// of its own and has no Apple Intelligence: neither is a provider a server
/// reaches.
fn factory() -> Vec<PostProcessProvider> {
    default_post_process_providers_for(&SystemFacts {
        apple_intelligence: false,
        local_model: None,
        ..SystemFacts::default()
    })
}

/// The providers a server can hand a job on to at all: the factory's,
/// without those only the app's own computer can ask.
pub fn forwardable() -> Vec<PostProcessProvider> {
    factory()
        .into_iter()
        .filter(|provider| !stays_here(provider))
        .collect()
}

/// Why the provider `id` can't be allowed; `None`: jobs may be handed on to
/// it.
pub fn refusal(id: &str) -> Option<NotForwardable> {
    // The list of a computer that has everything, so that the ids of what
    // only such a computer asks are known for what they are, wherever the
    // server runs.
    let everywhere = default_post_process_providers_for(&SystemFacts {
        apple_intelligence: true,
        local_model: Some(String::new()),
        ..SystemFacts::default()
    });
    match everywhere.iter().find(|provider| provider.id == id) {
        None => Some(NotForwardable::Unknown),
        Some(provider) if stays_here(provider) => Some(NotForwardable::StaysHere),
        Some(_) => None,
    }
}

/// Hands jobs on to providers ([`Forwarder`]).
pub struct ProviderForwarder {
    /// The providers a job is handed on to, as each is asked.
    providers: Vec<PostProcessProvider>,
    /// The program's runtime: a job runs on it from a thread of the queue.
    runtime: Handle,
    /// How long a job may take that names no limit.
    longest_job: Duration,
}

impl ProviderForwarder {
    /// A forwarder to the factory's providers `allowed` names by their ids.
    /// `Err` with the place in `allowed` (from 0) of the first id jobs
    /// can't be handed on to, and why not.
    pub fn new(allowed: &[String], runtime: Handle) -> Result<Self, (usize, NotForwardable)> {
        let refused = allowed
            .iter()
            .enumerate()
            .find_map(|(at, id)| refusal(id).map(|why| (at, why)));
        if let Some(refused) = refused {
            return Err(refused);
        }
        // In the order they were allowed, each once.
        let known = forwardable();
        let mut providers: Vec<PostProcessProvider> = Vec::new();
        for id in allowed {
            let there = providers.iter().any(|provider| &provider.id == id);
            if let (false, Some(provider)) = (there, known.iter().find(|known| &known.id == id)) {
                providers.push(provider.clone());
            }
        }
        Ok(Self::to(providers, runtime))
    }

    /// A forwarder to `providers` as they are described here: a test puts a
    /// server of its own in a provider's place. Whatever only the app's own
    /// computer can ask is left out all the same.
    pub fn to(mut providers: Vec<PostProcessProvider>, runtime: Handle) -> Self {
        providers.retain(|provider| !stays_here(provider));
        Self {
            providers,
            runtime,
            longest_job: LONGEST_JOB,
        }
    }

    /// The ids of the providers jobs are handed on to, in their order.
    pub fn providers(&self) -> Vec<String> {
        self.providers
            .iter()
            .map(|provider| provider.id.clone())
            .collect()
    }

    /// Where the provider `id` is asked; `None`: no job is handed on to it.
    pub fn address_of(&self, id: &str) -> Option<&str> {
        self.providers
            .iter()
            .find(|provider| provider.id == id)
            .map(|provider| provider.base_url.as_str())
    }
}

impl Forwarder for ProviderForwarder {
    fn run(
        &self,
        provider: &str,
        model: &str,
        api_key: &Secret,
        job: &Job,
        cancelled: &AtomicBool,
    ) -> Result<JobDone, JobError> {
        let Some(provider) = self.providers.iter().find(|known| known.id == provider) else {
            return Err(NOT_HANDED_ON);
        };
        let asked = AskedProvider {
            provider,
            model,
            api_key: api_key.expose(),
            effort: job.effort.as_deref(),
            disable_reasoning: provider.id == SKIPS_REASONING,
        };
        run_blocking(&self.runtime, job, &asked, self.longest_job, cancelled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    use std::thread;
    use std::time::Instant;

    use danywhere_core::post_process_job::JobPrompt;
    use danywhere_core::prompt_frame;
    use danywhere_core::settings::{
        PostProcessApiFormat, APPLE_INTELLIGENCE_PROVIDER_ID, LOCAL_MODEL_PROVIDER_ID,
    };
    use danywhere_llm::http_stub::{HttpStub, Reply};

    const CLEAN: &str = "Correct the punctuation.";
    const SPOKEN: &str = "heute ist ein schöner tag";
    const WRITTEN: &str = "Heute ist ein schöner Tag.";
    const KEY: &str = "sk-test-Eberesche";
    /// How long a test waits before it calls something stuck.
    const WAIT: Duration = Duration::from_secs(10);

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("a runtime")
    }

    fn ids(providers: &[PostProcessProvider]) -> Vec<&str> {
        providers
            .iter()
            .map(|provider| provider.id.as_str())
            .collect()
    }

    fn names(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    /// The factory's provider `id`, with `stub` in the place of its address.
    fn at(stub: &HttpStub, id: &str) -> PostProcessProvider {
        let mut provider = factory()
            .into_iter()
            .find(|provider| provider.id == id)
            .unwrap_or_else(|| panic!("the factory has no provider {id}"));
        provider.base_url = stub.base_url();
        provider
    }

    /// A dictation with one prompt, and half a minute for it.
    fn job() -> Job {
        Job {
            text: SPOKEN.to_string(),
            prompts: vec![JobPrompt {
                name: "Clean Up".to_string(),
                text: CLEAN.to_string(),
            }],
            time_limit_ms: 30_000,
            ..Job::default()
        }
    }

    fn not_cancelled() -> AtomicBool {
        AtomicBool::new(false)
    }

    #[test]
    fn jobs_are_handed_on_to_the_factory_s_providers_but_not_to_what_only_the_app_can_ask() {
        let providers = forwardable();
        let ids = ids(&providers);
        for id in [
            "openai",
            "zai",
            "openrouter",
            "anthropic",
            "groq",
            "cerebras",
            "bedrock_mantle",
            "gemini",
            "huggingface",
            "ollama_cloud",
        ] {
            assert!(ids.contains(&id), "{id} is missing in {ids:?}");
            assert_eq!(refusal(id), None, "{id}");
        }
        // An address the user entered, a sign-in whose tokens change, and
        // the models of the app's own computer.
        for id in [
            "custom",
            "chatgpt",
            LOCAL_MODEL_PROVIDER_ID,
            APPLE_INTELLIGENCE_PROVIDER_ID,
        ] {
            assert!(!ids.contains(&id), "{id} is in {ids:?}");
        }
        assert_eq!(refusal("custom"), Some(NotForwardable::StaysHere));
        assert_eq!(refusal("chatgpt"), Some(NotForwardable::StaysHere));
        // Not in the list of a computer without them, but never to be
        // handed on wherever the server runs.
        assert_eq!(
            refusal(LOCAL_MODEL_PROVIDER_ID),
            Some(NotForwardable::StaysHere)
        );
        assert_eq!(
            refusal(APPLE_INTELLIGENCE_PROVIDER_ID),
            Some(NotForwardable::StaysHere)
        );
        assert_eq!(refusal("my-own-provider"), Some(NotForwardable::Unknown));
        assert_eq!(refusal(""), Some(NotForwardable::Unknown));
        // None of them is reached at an address on this computer.
        for provider in &providers {
            assert!(
                provider.base_url.starts_with("https://"),
                "{}: {}",
                provider.id,
                provider.base_url
            );
        }
    }

    #[test]
    fn a_provider_s_address_is_the_factory_s() {
        let runtime = runtime();
        let forwarder =
            ProviderForwarder::new(&names(&["anthropic", "openai"]), runtime.handle().clone())
                .expect("both may be allowed");
        assert_eq!(forwarder.providers(), names(&["anthropic", "openai"]));
        assert_eq!(
            forwarder.address_of("openai"),
            Some("https://api.openai.com/v1")
        );
        assert_eq!(
            forwarder.address_of("anthropic"),
            Some("https://api.anthropic.com/v1")
        );
        // Whatever was not allowed has no address here.
        assert_eq!(forwarder.address_of("groq"), None);
        // Named twice, a provider is there once.
        let forwarder =
            ProviderForwarder::new(&names(&["openai", "openai"]), runtime.handle().clone())
                .expect("it may be allowed");
        assert_eq!(forwarder.providers(), names(&["openai"]));
    }

    #[test]
    fn a_forwarder_is_not_built_for_what_can_not_be_handed_on() {
        let runtime = runtime();
        let refused = |allowed: &[&str]| {
            ProviderForwarder::new(&names(allowed), runtime.handle().clone())
                .err()
                .expect("it is refused")
        };
        assert_eq!(
            refused(&["openai", "custom"]),
            (1, NotForwardable::StaysHere)
        );
        assert_eq!(refused(&["chatgpt"]), (0, NotForwardable::StaysHere));
        assert_eq!(
            refused(&["openai", "groq", "my-own"]),
            (2, NotForwardable::Unknown)
        );
    }

    #[test]
    fn a_job_is_asked_at_its_provider_with_the_key_and_the_model_of_its_request() {
        let runtime = runtime();
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::transcription(WRITTEN));
        let forwarder = ProviderForwarder::to(vec![at(&stub, "openai")], runtime.handle().clone());
        let done = forwarder
            .run(
                "openai",
                "gpt-5-mini",
                &Secret::new(KEY),
                &job(),
                &not_cancelled(),
            )
            .expect("the job runs");
        assert_eq!(done.text, WRITTEN);
        assert_eq!(done.prompt, CLEAN);
        let system = done.request.system.clone().expect("a system message");
        assert!(system.starts_with(prompt_frame::FRAME_TEXT), "{system}");

        let asked = stub.exchange().asked();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].path, "/v1/chat/completions");
        assert_eq!(
            asked[0].header("authorization"),
            Some(format!("Bearer {KEY}").as_str())
        );
        let body = asked[0].json();
        assert_eq!(body["model"], "gpt-5-mini");
        assert_eq!(asked[0].message("system"), Some(system));
        assert_eq!(asked[0].message("user"), Some(done.request.user.clone()));
        assert_eq!(
            body["response_format"]["json_schema"]["schema"],
            prompt_frame::transcription_output_schema()
        );
        // A provider's model is not one the runner holds: no answer limit,
        // and nothing about reasoning unless the job asks for an effort.
        assert!(body.get("max_tokens").is_none(), "{body}");
        assert!(body.get("reasoning_effort").is_none(), "{body}");
        assert!(body.get("reasoning").is_none(), "{body}");
    }

    #[test]
    fn the_effort_of_a_job_goes_out_with_its_request() {
        let runtime = runtime();
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::transcription(WRITTEN));
        let forwarder = ProviderForwarder::to(vec![at(&stub, "openai")], runtime.handle().clone());
        let job = Job {
            effort: Some("low".to_string()),
            ..job()
        };
        forwarder
            .run(
                "openai",
                "gpt-5-mini",
                &Secret::new(KEY),
                &job,
                &not_cancelled(),
            )
            .expect("the job runs");
        let body = stub.exchange().asked()[0].json();
        assert_eq!(body["reasoning_effort"], "low");
    }

    // As the app asks OpenRouter (`actions.rs`, `ProfileModel::reasoning`).
    #[test]
    fn openrouter_is_asked_to_skip_reasoning_unless_the_job_asks_for_an_effort() {
        let runtime = runtime();
        let stub = HttpStub::start();
        let forwarder =
            ProviderForwarder::to(vec![at(&stub, "openrouter")], runtime.handle().clone());
        let model = "nvidia/nemotron-3.5-super";
        stub.exchange().reply(Reply::transcription(WRITTEN));
        forwarder
            .run(
                "openrouter",
                model,
                &Secret::new(KEY),
                &job(),
                &not_cancelled(),
            )
            .expect("the job runs");
        let body = stub.exchange().asked()[0].json();
        assert_eq!(body["reasoning"]["effort"], "none");
        assert_eq!(body["reasoning"]["exclude"], true);

        stub.exchange().reply(Reply::transcription(WRITTEN));
        let with_effort = Job {
            effort: Some("high".to_string()),
            ..job()
        };
        forwarder
            .run(
                "openrouter",
                model,
                &Secret::new(KEY),
                &with_effort,
                &not_cancelled(),
            )
            .expect("the job runs");
        let body = stub.exchange().asked()[1].json();
        assert_eq!(body["reasoning"]["effort"], "high");
    }

    #[test]
    fn a_provider_that_takes_no_schema_is_asked_as_one_message_in_its_format() {
        let runtime = runtime();
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::message(WRITTEN));
        let anthropic = at(&stub, "anthropic");
        assert_eq!(anthropic.api_format, PostProcessApiFormat::Anthropic);
        let forwarder = ProviderForwarder::to(vec![anthropic], runtime.handle().clone());
        let done = forwarder
            .run(
                "anthropic",
                "claude-haiku-5-5",
                &Secret::new(KEY),
                &job(),
                &not_cancelled(),
            )
            .expect("the job runs");
        assert_eq!(done.text, WRITTEN);
        assert_eq!(done.request.system, None);
        let asked = stub.exchange().asked();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].path, "/v1/messages");
        assert_eq!(asked[0].header("x-api-key"), Some(KEY));
        assert_eq!(asked[0].header("authorization"), None);
        assert_eq!(asked[0].message("user"), Some(done.request.user.clone()));
    }

    #[test]
    fn a_job_for_a_provider_that_is_not_allowed_leaves_nothing() {
        let runtime = runtime();
        let stub = HttpStub::start();
        let forwarder = ProviderForwarder::to(vec![at(&stub, "openai")], runtime.handle().clone());
        assert_eq!(
            forwarder.run(
                "anthropic",
                "claude-haiku-5-5",
                &Secret::new(KEY),
                &job(),
                &not_cancelled()
            ),
            Err(NOT_HANDED_ON)
        );
        assert!(stub.exchange().asked().is_empty());
    }

    #[test]
    fn what_only_the_app_can_ask_is_never_handed_on_whatever_was_allowed() {
        let runtime = runtime();
        let stub = HttpStub::start();
        let like = |id: &str, api_format: PostProcessApiFormat| PostProcessProvider {
            id: id.to_string(),
            api_format,
            ..at(&stub, "openai")
        };
        let forwarder = ProviderForwarder::to(
            vec![
                like("custom", PostProcessApiFormat::OpenAi),
                like("chatgpt", PostProcessApiFormat::Responses),
                like(LOCAL_MODEL_PROVIDER_ID, PostProcessApiFormat::OpenAi),
                like(APPLE_INTELLIGENCE_PROVIDER_ID, PostProcessApiFormat::OpenAi),
                at(&stub, "openai"),
            ],
            runtime.handle().clone(),
        );
        assert_eq!(forwarder.providers(), names(&["openai"]));
        for id in [
            "custom",
            "chatgpt",
            LOCAL_MODEL_PROVIDER_ID,
            APPLE_INTELLIGENCE_PROVIDER_ID,
        ] {
            assert_eq!(
                forwarder.run(id, "a-model", &Secret::new(KEY), &job(), &not_cancelled()),
                Err(NOT_HANDED_ON),
                "{id}"
            );
        }
        assert!(stub.exchange().asked().is_empty());
    }

    #[test]
    fn a_provider_s_answer_becomes_its_reason() {
        let runtime = runtime();
        let stub = HttpStub::start();
        let forwarder = ProviderForwarder::to(vec![at(&stub, "openai")], runtime.handle().clone());
        let run = |key: &str| {
            forwarder.run(
                "openai",
                "gpt-5-mini",
                &Secret::new(key),
                &job(),
                &not_cancelled(),
            )
        };
        // A key the provider refuses, asked with the schema and then as one
        // message; without a key it is a key that is missing.
        let refused = r#"{"error":{"message":"Incorrect API key provided: sk-test-Eberesche"}}"#;
        for _ in 0..4 {
            stub.exchange().reply(Reply::status(401, refused));
        }
        assert_eq!(run(KEY), Err((JobFailure::KeyRefused, None)));
        assert_eq!(run(""), Err((JobFailure::NoApiKey, None)));
        assert_eq!(stub.exchange().asked().len(), 4);
        // Too many requests: the same request as one message would meet it
        // again, so it is not asked.
        stub.exchange().reply(Reply::status(429, "{}"));
        assert_eq!(run(KEY), Err((JobFailure::RateLimited, None)));
        assert_eq!(stub.exchange().asked().len(), 5);
        // A status that says nothing more goes back as the status.
        stub.exchange().reply(Reply::status(502, "{}"));
        stub.exchange().reply(Reply::status(502, "{}"));
        assert_eq!(run(KEY), Err((JobFailure::Status, Some(502))));
        // An answer nobody can read is an error with a text of its own,
        // and the text stays here.
        stub.exchange()
            .reply(Reply::status(200, "Schwalbenschwanz"));
        stub.exchange()
            .reply(Reply::status(200, "Schwalbenschwanz"));
        assert_eq!(run(KEY), Err((JobFailure::Other, None)));
    }

    #[test]
    fn a_job_s_time_limit_and_its_cancel_end_a_request_that_takes_longer() {
        let runtime = runtime();
        let stub = HttpStub::start();
        let forwarder = Arc::new(ProviderForwarder::to(
            vec![at(&stub, "openai")],
            runtime.handle().clone(),
        ));
        stub.exchange()
            .reply(Reply::transcription(WRITTEN).after(Duration::from_secs(120)));
        let short = Job {
            time_limit_ms: 150,
            ..job()
        };
        let began = Instant::now();
        assert_eq!(
            forwarder.run(
                "openai",
                "gpt-5-mini",
                &Secret::new(KEY),
                &short,
                &not_cancelled()
            ),
            Err((JobFailure::Timeout, None))
        );
        assert!(began.elapsed() < WAIT, "it waited {:?}", began.elapsed());

        stub.exchange()
            .reply(Reply::transcription(WRITTEN).after(Duration::from_secs(120)));
        let cancelled = Arc::new(AtomicBool::new(false));
        let running = {
            let (forwarder, cancelled) = (Arc::clone(&forwarder), Arc::clone(&cancelled));
            thread::spawn(move || {
                forwarder.run(
                    "openai",
                    "gpt-5-mini",
                    &Secret::new(KEY),
                    &job(),
                    &cancelled,
                )
            })
        };
        let began = Instant::now();
        while stub.exchange().asked().len() < 2 {
            assert!(began.elapsed() < WAIT, "the second request never arrived");
            thread::sleep(Duration::from_millis(2));
        }
        cancelled.store(true, Ordering::SeqCst);
        let given = running.join().expect("the run ended");
        assert!(given.is_err(), "{given:?}");
        assert!(began.elapsed() < WAIT, "it waited {:?}", began.elapsed());
        // Both requests were let go: nobody waits for those answers.
        let began = Instant::now();
        while stub.exchange().abandoned() < 2 {
            assert!(began.elapsed() < WAIT, "a request was not let go");
            thread::sleep(Duration::from_millis(2));
        }
    }

    // The server keeps nothing: what a job carries, the key it comes with
    // and what a provider says of it reach no line of the server's log.
    #[test]
    fn no_line_of_the_log_holds_what_a_job_handed_on_carried() {
        use crate::log_capture::{
            capture_the_log, echo_of_a_marked_job, lines_of_the_program, marked_job,
            no_line_of_the_program_holds, IN_A_JOB, MARKED_KEY,
        };
        capture_the_log();
        let runtime = runtime();
        let stub = HttpStub::start();
        // OpenRouter: the one provider whose request says something about
        // reasoning either way.
        let forwarder =
            ProviderForwarder::to(vec![at(&stub, "openrouter")], runtime.handle().clone());
        let job = marked_job();
        let echo = echo_of_a_marked_job();
        let run = || {
            forwarder.run(
                "openrouter",
                "a-model-of-theirs",
                &Secret::new(MARKED_KEY),
                &job,
                &not_cancelled(),
            )
        };
        // The provider refuses the request with its effort, in words that
        // repeat all of it, and answers the plain one: once it answers well.
        stub.exchange().reply(Reply::status(400, echo.clone()));
        stub.exchange()
            .reply(Reply::transcription("Die Ringelblume blüht."));
        let done = run().expect("the plain request is answered");
        assert!(done.effort_refused);
        // Then it fails for good, repeating everything again, to the
        // request with the schema and to the one message.
        stub.exchange().reply(Reply::status(500, echo.clone()));
        stub.exchange().reply(Reply::status(500, echo.clone()));
        assert_eq!(run(), Err((JobFailure::Status, Some(500))));
        // And it says the same where an answer should be.
        stub.exchange().reply(Reply::status(200, echo.clone()));
        stub.exchange().reply(Reply::status(200, echo));
        assert_eq!(run(), Err((JobFailure::Other, None)));

        // The provider did get all of it, with the key …
        let asked = stub.exchange().asked();
        assert_eq!(asked.len(), 6, "{asked:?}");
        for word in IN_A_JOB {
            assert!(asked[0].body.contains(word), "{word} was not sent");
        }
        assert_eq!(
            asked[0].header("authorization"),
            Some(format!("Bearer {MARKED_KEY}").as_str())
        );
        // … and the log did say what happened …
        let lines = lines_of_the_program();
        assert!(
            lines
                .iter()
                .any(|line| line.contains("rejected the request's reasoning fields")),
            "{lines:?}"
        );
        // … but no line of it holds any of it.
        no_line_of_the_program_holds(&IN_A_JOB);
        no_line_of_the_program_holds(&[MARKED_KEY, "Wiesenschaumkraut"]);
    }
}

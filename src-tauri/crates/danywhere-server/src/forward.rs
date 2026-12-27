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
//! **OpenRouter** is asked as the app asks it. What its sign-in was for
//! only the app's computer knows, so a job for it says the way its request
//! takes (`Job::openrouter_way`): with credit every request goes out with
//! `provider.data_collection = "deny"`, on the way to the free models with
//! the models to fall back on, and a key entered by hand gets nothing
//! added. The fields are built here from the way
//! (`OpenRouterWay::request_fields`, the function the app uses); none
//! comes off the wire. A job for OpenRouter that says no way is not handed
//! on at all: a dictation the app would send with the data policy never
//! leaves a server without it. A 429 on the free way asks OpenRouter's key
//! info, at the site of the factory's address, whether it is the free
//! models' daily limit (`job_run`). It is asked to skip reasoning unless a
//! job asks for an effort, and Anthropic's models there are asked as at
//! Anthropic, in one message and with their own thinking, by the app's
//! rule (`claude_at_openrouter`); the word lists' check is asked of them as
//! of every other model.
//!
//! The key of a job is used for its request and nothing else: it reaches no
//! log line and no error.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use danywhere_core::claude_at_openrouter;
use danywhere_core::post_process_effort::EffortMemory;
use danywhere_core::post_process_job::{Job, JobDone, JobFailure};
use danywhere_core::post_process_place::stays_here;
use danywhere_core::settings::{
    default_post_process_providers_for, PostProcessProvider, Secret, SystemFacts,
};
use tokio::runtime::Handle;

use crate::job_run::{run_blocking, AskedProvider, LONGEST_JOB};
use crate::post_process::{Forwarder, JobError};

/// What a job gets whose provider this forwarder doesn't hand on to. The
/// queue refuses such a job before it gets here, so this is the answer to
/// a forwarder asked past its queue: nothing leaves the server.
pub const NOT_HANDED_ON: JobError = JobError::new(JobFailure::NoProvider, None);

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
    /// What the providers refused while the server runs
    /// (`post_process_effort`).
    effort_memory: EffortMemory,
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
            effort_memory: EffortMemory::new(),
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
        // A job for OpenRouter that says no way is not handed on: nobody
        // here knows whether its request needs the data policy. The queue
        // refuses such a job before it gets here.
        if !job.says_its_way_to(&provider.id) {
            return Err(NOT_HANDED_ON);
        }
        // Claude through OpenRouter is post-processed as at Anthropic, in
        // one message, as the app asks it (`claude_at_openrouter`); the word
        // lists' check is asked of it as of every other model, as the app
        // asks it (`word_list_check`).
        let (structured, disable_reasoning) = if job.name_check.is_some() {
            (
                provider.supports_structured_output,
                claude_at_openrouter::provider_skips_thinking(&provider.id),
            )
        } else {
            (
                claude_at_openrouter::takes_schema(provider, model),
                claude_at_openrouter::skips_thinking_by_default(&provider.id, model),
            )
        };
        let asked = AskedProvider {
            provider,
            model,
            api_key: api_key.expose(),
            effort: job.effort.as_deref(),
            answer_bytes: danywhere_llm::flow::answer_bytes(job),
            structured,
            disable_reasoning,
            openrouter_way: job.way_at(&provider.id),
            effort_memory: &self.effort_memory,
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

    use danywhere_core::openrouter_way::OpenRouterWay;
    use danywhere_core::post_process_job::JobPrompt;
    use danywhere_core::settings::{
        PostProcessApiFormat, APPLE_INTELLIGENCE_PROVIDER_ID, LOCAL_MODEL_PROVIDER_ID,
    };
    use danywhere_llm::http_stub::{HttpStub, Reply};
    use serde_json::json;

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

    /// A long dictation handed on asks for as long an answer as from the
    /// app itself, a short one for as long as before.
    #[test]
    fn a_long_dictation_handed_on_asks_for_an_answer_as_long() {
        let long = "Wir treffen uns am Nachmittag. ".repeat(1780);
        for (id, text, limit) in [
            ("anthropic", SPOKEN, Some(4096)),
            ("anthropic", long.as_str(), Some(34_488 + 3072)),
            ("cerebras", SPOKEN, None),
            ("cerebras", long.as_str(), Some(34_488 + 4000)),
            ("openai", long.as_str(), None),
        ] {
            let stub = HttpStub::start();
            stub.exchange().reply(Reply::status(401, "{}"));
            let job = Job {
                text: text.to_string(),
                ..job()
            };
            let runtime = runtime();
            let forwarder = ProviderForwarder::to(vec![at(&stub, id)], runtime.handle().clone());
            let _ = forwarder.run(id, "a-model", &Secret::new(KEY), &job, &not_cancelled());
            let asked = stub.exchange().asked();
            assert_eq!(asked[0].json()["max_tokens"].as_u64(), limit, "{id}");
        }
    }

    /// [`job`] as it goes to OpenRouter on `way`.
    fn on(way: OpenRouterWay) -> Job {
        Job {
            openrouter_way: Some(way),
            ..job()
        }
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
        assert!(
            system.starts_with("You process a text that is inserted into another program."),
            "{system}"
        );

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
            danywhere_core::llm_request::usual_answer_schema()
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
                &on(OpenRouterWay::ByHand),
                &not_cancelled(),
            )
            .expect("the job runs");
        let body = stub.exchange().asked()[0].json();
        assert_eq!(body["reasoning"]["effort"], "none");
        assert_eq!(body["reasoning"]["exclude"], true);

        stub.exchange().reply(Reply::transcription(WRITTEN));
        let with_effort = Job {
            effort: Some("high".to_string()),
            ..on(OpenRouterWay::ByHand)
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
        assert_eq!(run(KEY), Err(JobError::new(JobFailure::KeyRefused, None)));
        assert_eq!(run(""), Err(JobError::new(JobFailure::NoApiKey, None)));
        assert_eq!(stub.exchange().asked().len(), 4);
        // Too many requests: the same request as one message would meet it
        // again, so it is not asked.
        stub.exchange().reply(Reply::status(429, "{}"));
        assert_eq!(run(KEY), Err(JobError::new(JobFailure::RateLimited, None)));
        assert_eq!(stub.exchange().asked().len(), 5);
        // A status that says nothing more goes back as the status.
        stub.exchange().reply(Reply::status(502, "{}"));
        stub.exchange().reply(Reply::status(502, "{}"));
        assert_eq!(run(KEY), Err(JobError::new(JobFailure::Status, Some(502))));
        // An answer nobody can read is an error with a text of its own,
        // and the text stays here.
        stub.exchange()
            .reply(Reply::status(200, "Schwalbenschwanz"));
        stub.exchange()
            .reply(Reply::status(200, "Schwalbenschwanz"));
        assert_eq!(run(KEY), Err(JobError::new(JobFailure::Other, None)));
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
            Err(JobError::new(JobFailure::Timeout, None))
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

    // ---- OpenRouter: the way a job says ----
    //
    // As the app asks OpenRouter itself
    // (`post_process_signin::openrouter_account::openrouter_request_fields`,
    // `openrouter_tier::refine_failure`). Every test here has the stub in
    // the place of OpenRouter's whole site, so the key info is asked there
    // too and nothing reaches OpenRouter itself.

    const HAIKU: &str = "anthropic/claude-haiku-5.5";
    /// A model at OpenRouter that is asked with the schema.
    const GPT: &str = "openai/gpt-5-mini";
    const FREE: [&str; 4] = [
        "particle-ai/particle-1:free",
        "nvidia/nemotron-3.5-super-vl:free",
        "google/gemma-4-31b-it:free",
        "google/gemma-4-26b-a4b-it:free",
    ];
    /// OpenRouter's own rate limit, which doesn't say which limit.
    const RATE_LIMITED: &str = r#"{"error":{"code":429,"message":"Rate limit exceeded","metadata":{"error_type":"rate_limit_exceeded"}}}"#;

    /// OpenRouter as the factory lists it, with `stub` in the place of its
    /// site: its requests go to `<stub>/api/v1`, and its key info is asked
    /// at `<stub>/api/v1/key`.
    fn openrouter_at(stub: &HttpStub) -> PostProcessProvider {
        let mut provider = at(stub, "openrouter");
        provider.base_url = format!("{}/api/v1", stub.url());
        provider
    }

    fn free(models: &[&str]) -> OpenRouterWay {
        OpenRouterWay::Free {
            models: models.iter().map(|model| model.to_string()).collect(),
        }
    }

    /// What OpenRouter says about a key that has `remaining` free requests
    /// left today.
    fn key_info(remaining: u32) -> Reply {
        let body = json!({"data": {
            "label": "sk-or-v1-abc...xyz", "limit": 10, "limit_remaining": 10, "usage": 0,
            "is_free_tier": true,
            "free_model_daily_requests": {"used": 50 - remaining.min(50), "limit": 50, "remaining": remaining}
        }});
        Reply::status(200, body.to_string())
    }

    /// Hands `job` on to OpenRouter at `stub`, for `model` with [`KEY`].
    fn run_at(
        runtime: &tokio::runtime::Runtime,
        stub: &HttpStub,
        model: &str,
        job: &Job,
    ) -> Result<JobDone, JobError> {
        let forwarder = ProviderForwarder::to(vec![openrouter_at(stub)], runtime.handle().clone());
        forwarder.run(
            "openrouter",
            model,
            &Secret::new(KEY),
            job,
            &not_cancelled(),
        )
    }

    // Where the key info is asked outside a test: at the site of the
    // factory's address, which no job can change. (Nothing is asked here.)
    #[test]
    fn openrouter_s_key_info_is_asked_at_the_site_of_the_factory_s_address() {
        let runtime = runtime();
        let forwarder = ProviderForwarder::new(&names(&["openrouter"]), runtime.handle().clone())
            .expect("it may be allowed");
        let address = forwarder.address_of("openrouter").expect("its address");
        assert_eq!(address, "https://openrouter.ai/api/v1");
        assert_eq!(
            danywhere_llm::openrouter::site_of(address),
            "https://openrouter.ai"
        );
    }

    // The rule over all of it: a dictation the app would send with the data
    // policy never leaves a server without it.
    #[test]
    fn with_credit_openrouter_is_asked_only_for_providers_that_do_not_collect_data() {
        let runtime = runtime();
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::completion(WRITTEN));
        let done =
            run_at(&runtime, &stub, HAIKU, &on(OpenRouterWay::Credit)).expect("the job runs");
        assert_eq!(done.text, WRITTEN);
        let asked = stub.exchange().asked();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].path, "/api/v1/chat/completions");
        let body = asked[0].json();
        assert_eq!(body["provider"], json!({"data_collection": "deny"}));
        assert_eq!(body["model"], HAIKU);
        // Never a free model on the way with credit.
        assert!(body.get("models").is_none(), "{body}");
    }

    // The policy is the request's, not the first attempt's: it goes out
    // again with the request that leaves the reasoning fields away, and
    // with the one message that follows a failed request with the schema.
    #[test]
    fn the_data_policy_goes_out_with_every_request_of_a_job_on_the_way_with_credit() {
        let runtime = runtime();
        let stub = HttpStub::start();
        // With the schema: the reasoning fields are refused, then the plain
        // request fails. As one message: refused again, then answered.
        stub.exchange().reply(Reply::status(400, "{}"));
        stub.exchange().reply(Reply::status(500, "{}"));
        stub.exchange().reply(Reply::status(400, "{}"));
        stub.exchange().reply(Reply::completion(WRITTEN));
        let done = run_at(&runtime, &stub, GPT, &on(OpenRouterWay::Credit))
            .expect("the one message is answered");
        assert_eq!(done.text, WRITTEN);
        let asked = stub.exchange().asked();
        assert_eq!(asked.len(), 4, "{asked:?}");
        for (at, request) in asked.iter().enumerate() {
            let body = request.json();
            assert_eq!(
                body["provider"],
                json!({"data_collection": "deny"}),
                "request {at}: {body}"
            );
            assert!(body.get("models").is_none(), "request {at}: {body}");
        }
        // The four did differ in what the test says they differ in.
        assert!(asked[0].json().get("reasoning").is_some());
        assert!(asked[1].json().get("reasoning").is_none());
        assert!(asked[0].json().get("response_format").is_some());
        assert!(asked[3].json().get("response_format").is_none());
    }

    #[test]
    fn for_the_free_models_openrouter_is_asked_with_the_models_to_fall_back_on() {
        let runtime = runtime();
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::transcription(WRITTEN));
        run_at(&runtime, &stub, FREE[0], &on(free(&FREE[..2]))).expect("the job runs");
        let body = stub.exchange().asked()[0].json();
        assert_eq!(body["models"], json!([FREE[0], FREE[1]]));
        assert_eq!(body["model"], FREE[0]);
        // The free way asks for no data policy.
        assert!(body.get("provider").is_none(), "{body}");

        // OpenRouter refuses a list of more than three: whatever a job
        // names, three go out, in their order.
        stub.exchange().reply(Reply::transcription(WRITTEN));
        run_at(&runtime, &stub, FREE[0], &on(free(&FREE))).expect("the job runs");
        let body = stub.exchange().asked()[1].json();
        assert_eq!(body["models"], json!([FREE[0], FREE[1], FREE[2]]));

        // Without a model to fall back on nothing is added.
        stub.exchange().reply(Reply::transcription(WRITTEN));
        run_at(&runtime, &stub, FREE[0], &on(free(&[]))).expect("the job runs");
        let body = stub.exchange().asked()[2].json();
        assert!(body.get("models").is_none(), "{body}");
        assert!(body.get("provider").is_none(), "{body}");
    }

    #[test]
    fn a_key_entered_by_hand_gets_nothing_added() {
        let runtime = runtime();
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::transcription(WRITTEN));
        run_at(&runtime, &stub, HAIKU, &on(OpenRouterWay::ByHand)).expect("the job runs");
        let body = stub.exchange().asked()[0].json();
        assert!(body.get("models").is_none(), "{body}");
        assert!(body.get("provider").is_none(), "{body}");
        assert_eq!(body["model"], HAIKU);
    }

    // Anthropic's models at OpenRouter are asked as at Anthropic, as the
    // app asks them (`claude_at_openrouter`): one message with everything
    // in it, no system message, no schema, nothing about thinking.
    #[test]
    fn claude_at_openrouter_is_asked_in_one_message_with_its_own_thinking() {
        let runtime = runtime();
        let stub = HttpStub::start();
        for (at, model) in [HAIKU, "anthropic/claude-haiku-5.5:beta"]
            .into_iter()
            .enumerate()
        {
            stub.exchange().reply(Reply::completion(WRITTEN));
            let done =
                run_at(&runtime, &stub, model, &on(OpenRouterWay::ByHand)).expect("the job runs");
            assert_eq!(done.text, WRITTEN);
            assert_eq!(done.request.system, None, "{model}");
            let asked = stub.exchange().asked();
            assert_eq!(asked.len(), at + 1, "{model}: {asked:?}");
            assert_eq!(
                asked[at].json(),
                json!({
                    "model": model,
                    "messages": [{"role": "user", "content": done.request.user}],
                    "stream": false,
                }),
                "{model}"
            );
        }
    }

    // Every other model at OpenRouter is asked as before: a system message,
    // the schema and thinking switched off.
    #[test]
    fn another_model_at_openrouter_is_asked_with_the_schema_and_without_thinking() {
        let runtime = runtime();
        let stub = HttpStub::start();
        let model = "openai/gpt-5-mini";
        stub.exchange().reply(Reply::transcription(WRITTEN));
        let done =
            run_at(&runtime, &stub, model, &on(OpenRouterWay::ByHand)).expect("the job runs");
        assert_eq!(done.text, WRITTEN);
        let system = done.request.system.clone().expect("a system message");
        let body = stub.exchange().asked()[0].json();
        let schema = danywhere_core::llm_request::answer_schema(
            1,
            false,
            danywhere_core::llm_request::counts_at("openrouter"),
        );
        assert_eq!(
            body,
            json!({
                "model": model,
                "messages": [
                    {"role": "system", "content": system},
                    {"role": "user", "content": done.request.user},
                ],
                "stream": false,
                "response_format": {"type": "json_schema", "json_schema": {
                    "name": "transcription_output", "strict": true, "schema": schema
                }},
                "reasoning": {"effort": "none", "exclude": true},
            })
        );
    }

    // An effort a job asks for goes out for Claude too, as before.
    #[test]
    fn an_effort_goes_out_with_claude_at_openrouter_as_before() {
        let runtime = runtime();
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::completion(WRITTEN));
        let job = Job {
            effort: Some("high".to_string()),
            ..on(OpenRouterWay::ByHand)
        };
        run_at(&runtime, &stub, HAIKU, &job).expect("the job runs");
        let body = stub.exchange().asked()[0].json();
        assert_eq!(
            body["reasoning"],
            json!({"effort": "high", "exclude": true})
        );
        assert!(body.get("response_format").is_none(), "{body}");
        assert_eq!(body["messages"].as_array().map(Vec::len), Some(1), "{body}");
    }

    // The word lists' check is no post-processing: it is asked of Claude at
    // OpenRouter as the app asks it, with its system message, its schema and
    // thinking switched off, as of every other model there.
    #[test]
    fn the_word_list_check_asks_claude_at_openrouter_with_the_schema_and_without_thinking() {
        use danywhere_core::post_process_job::{JobMisheard, NameCheck};
        use danywhere_core::transcript_text::WordListMatch;
        use danywhere_core::word_list_check::{answer_schema, user_content, SYSTEM_PROMPT};

        let runtime = runtime();
        let stub = HttpStub::start();
        let heard = "Deniware zeigt das Bild.";
        let check = Job {
            text: heard.to_string(),
            name_check: Some(NameCheck {
                candidates: vec![JobMisheard {
                    heard: "Deniware".to_string(),
                    term: "DanyWhere".to_string(),
                }],
            }),
            time_limit_ms: 30_000,
            openrouter_way: Some(OpenRouterWay::ByHand),
            ..Job::default()
        };
        let question = user_content(
            heard,
            &[WordListMatch {
                heard: "Deniware".to_string(),
                term: "DanyWhere".to_string(),
            }],
        );
        for (at, model) in [HAIKU, "anthropic/claude-haiku-5.5:beta", GPT]
            .into_iter()
            .enumerate()
        {
            stub.exchange()
                .reply(Reply::completion("{\"replace\": [1]}"));
            let done = run_at(&runtime, &stub, model, &check).expect("the check runs");
            assert_eq!(done.text, "{\"replace\": [1]}", "{model}");
            assert_eq!(
                done.request.system.as_deref(),
                Some(SYSTEM_PROMPT),
                "{model}"
            );
            assert_eq!(
                stub.exchange().asked()[at].json(),
                json!({
                    "model": model,
                    "messages": [
                        {"role": "system", "content": SYSTEM_PROMPT},
                        {"role": "user", "content": question},
                    ],
                    "stream": false,
                    "response_format": {"type": "json_schema", "json_schema": {
                        "name": "transcription_output", "strict": true, "schema": answer_schema()
                    }},
                    "reasoning": {"effort": "none", "exclude": true},
                }),
                "{model}"
            );
        }
    }

    // An app of a build before the way says none. It may be signed in for
    // credit, and nobody here can tell: nothing leaves the server.
    #[test]
    fn a_job_for_openrouter_that_says_no_way_leaves_nothing() {
        let runtime = runtime();
        let stub = HttpStub::start();
        assert_eq!(run_at(&runtime, &stub, HAIKU, &job()), Err(NOT_HANDED_ON));
        let asked = stub.exchange().asked();
        assert!(asked.is_empty(), "{asked:?}");
    }

    #[test]
    fn the_way_a_job_says_for_openrouter_means_nothing_to_another_provider() {
        let runtime = runtime();
        let stub = HttpStub::start();
        let forwarder = ProviderForwarder::to(vec![at(&stub, "openai")], runtime.handle().clone());
        for way in [OpenRouterWay::Credit, free(&FREE[..2])] {
            stub.exchange().reply(Reply::transcription(WRITTEN));
            forwarder
                .run(
                    "openai",
                    "gpt-5-mini",
                    &Secret::new(KEY),
                    &on(way),
                    &not_cancelled(),
                )
                .expect("the job runs");
        }
        for request in stub.exchange().asked() {
            let body = request.json();
            assert!(body.get("provider").is_none(), "{body}");
            assert!(body.get("models").is_none(), "{body}");
        }
        // And a 429 there asks nobody about a key.
        stub.exchange().reply(Reply::status(429, RATE_LIMITED));
        assert_eq!(
            forwarder.run(
                "openai",
                "gpt-5-mini",
                &Secret::new(KEY),
                &on(free(&FREE[..2])),
                &not_cancelled()
            ),
            Err(JobError::new(JobFailure::RateLimited, None))
        );
        assert_eq!(stub.exchange().asked().len(), 3);
    }

    #[test]
    fn a_429_on_the_free_way_is_the_free_models_daily_limit_once_no_free_request_is_left() {
        let runtime = runtime();
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::status(429, RATE_LIMITED));
        stub.exchange().reply(key_info(0));
        assert_eq!(
            run_at(&runtime, &stub, FREE[0], &on(free(&FREE[..2]))),
            Err(JobError::new(JobFailure::FreeDailyLimit, None))
        );
        // The key info was asked once, where the provider is, with the key
        // that came with the job; and the request was not sent again as one
        // message, which would meet the same limit.
        let asked = stub.exchange().asked();
        assert_eq!(asked.len(), 2, "{asked:?}");
        assert_eq!(asked[0].path, "/api/v1/chat/completions");
        assert_eq!(
            (asked[1].method.as_str(), asked[1].path.as_str()),
            ("GET", "/api/v1/key")
        );
        assert_eq!(
            asked[1].header("authorization"),
            Some(format!("Bearer {KEY}").as_str())
        );
        assert_eq!(asked[1].body, "");
    }

    #[test]
    fn with_free_requests_left_a_429_on_the_free_way_keeps_its_reason() {
        let runtime = runtime();
        let stub = HttpStub::start();
        stub.exchange().reply(Reply::status(429, RATE_LIMITED));
        stub.exchange().reply(key_info(7));
        assert_eq!(
            run_at(&runtime, &stub, FREE[0], &on(free(&FREE[..2]))),
            Err(JobError::new(JobFailure::RateLimited, None))
        );
        assert_eq!(stub.exchange().asked().len(), 2);
        // A key info that can't be read changes nothing either.
        stub.exchange().reply(Reply::status(429, RATE_LIMITED));
        stub.exchange().reply(Reply::status(500, "{}"));
        assert_eq!(
            run_at(&runtime, &stub, FREE[0], &on(free(&FREE[..2]))),
            Err(JobError::new(JobFailure::RateLimited, None))
        );
        assert_eq!(stub.exchange().asked().len(), 4);
    }

    #[test]
    fn only_the_free_way_asks_openrouter_about_the_key() {
        let runtime = runtime();
        let stub = HttpStub::start();
        // With credit a 429 is never the free models' limit, and of a key
        // entered by hand nobody knows a way to them.
        for way in [OpenRouterWay::Credit, OpenRouterWay::ByHand] {
            stub.exchange().reply(Reply::status(429, RATE_LIMITED));
            assert_eq!(
                run_at(&runtime, &stub, HAIKU, &on(way.clone())),
                Err(JobError::new(JobFailure::RateLimited, None)),
                "{way:?}"
            );
        }
        // On the free way, another status asks nobody either.
        stub.exchange().reply(Reply::status(401, "{}"));
        stub.exchange().reply(Reply::status(401, "{}"));
        assert_eq!(
            run_at(&runtime, &stub, FREE[0], &on(free(&FREE[..2]))),
            Err(JobError::new(JobFailure::KeyRefused, None))
        );
        let asked = stub.exchange().asked();
        assert_eq!(asked.len(), 4, "{asked:?}");
        for request in &asked {
            assert_eq!(request.path, "/api/v1/chat/completions");
        }
    }

    // The key info is a provider's answer too, and the way a job says is the
    // job's: neither reaches a line of the log, nor does the key.
    #[test]
    fn no_line_of_the_log_holds_the_way_of_a_job_or_what_openrouter_said_about_its_key() {
        use crate::log_capture::{
            capture_the_log, echo_of_a_marked_job, marked_job, no_line_of_the_program_holds,
            IN_A_JOB, IN_THE_WAY, MARKED_FALLBACK, MARKED_ID, MARKED_KEY,
        };
        capture_the_log();
        let runtime = runtime();
        let stub = HttpStub::start();
        let forwarder = ProviderForwarder::to(vec![openrouter_at(&stub)], runtime.handle().clone());
        let job = marked_job();
        let run = || {
            forwarder.run(
                "openrouter",
                FREE[0],
                &Secret::new(MARKED_KEY),
                &job,
                &not_cancelled(),
            )
        };
        // A rate limit whose answer repeats the request, then a key info
        // that fails in words of its own …
        stub.exchange()
            .reply(Reply::status(429, echo_of_a_marked_job()));
        stub.exchange().reply(Reply::status(
            500,
            format!("{{\"error\":\"Sumpfdotterblume, said of {MARKED_KEY}\"}}"),
        ));
        assert_eq!(run(), Err(JobError::new(JobFailure::RateLimited, None)));
        // … and one more, with a key info that says none is left and names
        // the key.
        stub.exchange()
            .reply(Reply::status(429, echo_of_a_marked_job()));
        stub.exchange().reply(Reply::status(
            200,
            json!({"data": {
                "label": format!("Sumpfdotterblume {MARKED_KEY}"), "is_free_tier": true,
                "free_model_daily_requests": {"remaining": 0}
            }})
            .to_string(),
        ));
        assert_eq!(run(), Err(JobError::new(JobFailure::FreeDailyLimit, None)));

        // OpenRouter did get the models to fall back on, and the key for
        // both kinds of request …
        let asked = stub.exchange().asked();
        assert_eq!(asked.len(), 4, "{asked:?}");
        assert_eq!(asked[0].json()["models"], json!([MARKED_FALLBACK]));
        assert_eq!(asked[1].path, "/api/v1/key");
        for request in &asked {
            assert_eq!(
                request.header("authorization"),
                Some(format!("Bearer {MARKED_KEY}").as_str())
            );
        }
        // … but no line of the log holds any of it.
        no_line_of_the_program_holds(&IN_A_JOB);
        no_line_of_the_program_holds(&[
            MARKED_ID,
            MARKED_KEY,
            "Wiesenschaumkraut",
            IN_THE_WAY,
            "Sumpfdotterblume",
        ]);
    }

    // The server keeps nothing: what a job carries, the key it comes with
    // and what a provider says of it reach no line of the server's log.
    #[test]
    fn no_line_of_the_log_holds_what_a_job_handed_on_carried() {
        use crate::log_capture::{
            capture_the_log, echo_of_a_marked_job, lines_of_the_program, marked_job,
            no_line_of_the_program_holds, sent_of_a_job, IN_A_JOB, MARKED_KEY,
        };
        capture_the_log();
        let runtime = runtime();
        let stub = HttpStub::start();
        // OpenRouter: the one provider whose request says something about
        // reasoning either way. (With the stub in the place of its whole
        // site: the marked job takes the way to the free models.)
        let forwarder = ProviderForwarder::to(vec![openrouter_at(&stub)], runtime.handle().clone());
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
        assert_eq!(run(), Err(JobError::new(JobFailure::Status, Some(500))));
        // And it says the same where an answer should be, to the request
        // with the schema: an answer that can't be read is not asked again
        // as one message (`flow::asks_again`).
        stub.exchange().reply(Reply::status(200, echo));
        assert_eq!(run(), Err(JobError::new(JobFailure::Other, None)));

        // The provider did get all of it, with the key …
        let asked = stub.exchange().asked();
        assert_eq!(asked.len(), 5, "{asked:?}");
        for word in sent_of_a_job() {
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

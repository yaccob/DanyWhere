//! DanyWhere: a dictation's post-processing through a DanyWhere server
//! (`danywhere_core::post_process_place`).
//!
//! [`attempt`] asks the core's rule where the dictation is post-processed
//! and, where that is the server, hands it the job ([`job_of`]) and waits
//! for the answer. A server that is to post-process and has no session open
//! right now is waited for first, three seconds at most
//! (`post_process_place::SESSION_WAIT`), as the recognition waits for it;
//! the warm-up waits for nothing. What the caller does with an [`Attempt`]
//! that the server didn't run is the user's setting ([`falls_back`]): as it
//! comes the text goes out as it was dictated, and nothing goes to another
//! provider.

use std::sync::Mutex;
use std::time::Duration;

use danywhere_audio::audio_toolkit::WordListMatch;
use danywhere_core::dictation_context::ContextBlock;
use danywhere_core::failed_request::{
    FailedRequest, ProviderReached, ReachLog, Reached, ServerReached,
};
use danywhere_core::history_versions::{ServerPart, StepServer};
use danywhere_core::post_process_failure::{FailureReason, PostProcessFailure};
use danywhere_core::post_process_job::{
    Job, JobContext, JobDone, JobMisheard, JobModel, JobPrompt,
};
use danywhere_core::post_process_place::{
    place_for, waits_for_session, NotOnServer, Place, ServerFallback, ServerJobError,
    ServerPostProcess, SESSION_WAIT,
};
use danywhere_core::settings::AppSettings;

/// One dictation's post-processing, as the values either way works on.
#[derive(Debug, Clone, Copy)]
pub(super) struct Dictation<'a> {
    /// The dictation's text.
    pub text: &'a str,
    /// What the speaker said with the instruction key.
    pub instruction: Option<&'a str>,
    /// What goes along as context.
    pub context: Option<&'a ContextBlock>,
    /// The dictation's words that resemble a word list's term.
    pub misheard: &'a [WordListMatch],
    /// How long the post-processing may take.
    pub limit: Duration,
}

/// A post-processing a DanyWhere server ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ServerRun {
    /// The server, for History's step.
    pub server: StepServer,
    /// The provider the server handed the job on to; `None` for a model of
    /// its own.
    pub provider: Option<String>,
    /// The model that computed: the id of the server's own model, or the
    /// provider's model.
    pub model: String,
    /// What the server gave back.
    pub done: JobDone,
}

/// What became of a dictation's post-processing at a DanyWhere server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Attempt {
    /// It is post-processed on this computer's way, as without a server.
    Here,
    /// The server ran it.
    Ran(Box<ServerRun>),
    /// It ran on the server and failed there, or ran out of its time: a
    /// failed post-processing, wherever it ran.
    Failed(PostProcessFailure),
    /// The server was to run it and didn't. `StepServer` says why, and
    /// whether the request had reached the server by then.
    NotRun(StepServer),
}

/// Where a post-processing stands while its caller waits: the server's
/// model it is with, if it is with the server, and how far its request got
/// to whom ([`Self::failed_request`]). Whoever stops waiting reads it to
/// say what ran out of time and what may have left this computer.
#[derive(Debug, Default)]
pub(super) struct AtServer {
    model: Mutex<Option<JobModel>>,
    way: Mutex<Way>,
    /// The tries at the server.
    server: ReachLog,
    /// The tries at the profile's provider from this computer
    /// (`danywhere_llm::flow::Logged`).
    provider: ReachLog,
    /// Told when the profile's provider takes the post-processing from this
    /// computer after the server didn't run it.
    way_back: WayBackHook,
}

/// What a dictation's post-processing does at the moment the profile's
/// provider takes over from the server: the overlay's ➤ names it then
/// (`SignTold::fell_back`).
pub(crate) type WayBack = Box<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct WayBackHook(Option<WayBack>);

impl std::fmt::Debug for WayBackHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "WayBack" } else { "None" })
    }
}

/// Whom a post-processing's request was for.
#[derive(Debug, Default, Clone)]
struct Way {
    /// The server that was to run it: its name and whether its job was one
    /// to hand on, which carries the profile's API key.
    server: Option<(Option<String>, bool)>,
    /// The provider the server was to hand it on to, with its model, and
    /// how far the server's run got there, once it ended.
    handed_on: Option<(String, String, Option<Reached>)>,
    /// The provider this computer asked, with its model.
    here: Option<(String, Option<String>)>,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl AtServer {
    /// Tells `way_back` when the profile's provider takes the
    /// post-processing over from the server.
    pub fn with_way_back(way_back: Option<WayBack>) -> Self {
        Self {
            way_back: WayBackHook(way_back),
            ..Self::default()
        }
    }

    /// The profile's provider takes the post-processing over from the
    /// server, now.
    pub fn way_back_taken(&self) {
        if let Some(way_back) = &self.way_back.0 {
            way_back();
        }
    }

    /// The model the server runs the dictation with right now.
    pub fn model(&self) -> Option<JobModel> {
        locked(&self.model).clone()
    }

    fn set(&self, model: Option<JobModel>) {
        *locked(&self.model) = model;
    }

    /// The server `name` was to run it, and got nothing.
    fn server_not_reached(&self, name: Option<String>) {
        locked(&self.way).server = Some((name, false));
    }

    /// The job for `model` goes to the server `name` now.
    fn server_asked(&self, name: Option<String>, model: &JobModel) {
        let mut way = locked(&self.way);
        way.server = Some((name, matches!(model, JobModel::Forwarded { .. })));
        if let JobModel::Forwarded {
            provider, model, ..
        } = model
        {
            way.handed_on = Some((provider.clone(), model.clone(), None));
        }
        self.server.begin();
    }

    /// The server's run ended: the job got as far as `reached`, and a job
    /// to hand on got to the provider as far as `provider` says.
    fn server_answered(&self, reached: Reached, provider: Option<Reached>) {
        if let Some((_, _, handed_on)) = locked(&self.way).handed_on.as_mut() {
            *handed_on = provider;
        }
        self.server.end(reached);
    }

    /// This computer asks the profile's provider `id` with `model`; its
    /// tries go into [`Self::provider_log`].
    pub fn provider_asked(&self, id: &str, model: &str) {
        let model = Some(model.trim().to_string()).filter(|model| !model.is_empty());
        locked(&self.way).here = Some((id.to_string(), model));
    }

    /// Where this computer's tries at the profile's provider are told.
    pub fn provider_log(&self) -> &ReachLog {
        &self.provider
    }

    /// Whether the request got to anybody, here or elsewhere, or may have,
    /// as it stands now (`FailedRequest::reached_anybody`): what the entry
    /// keeps of what the request carried asks this. Whether it left this
    /// computer is [`Self::left`].
    pub fn reached_anybody(&self) -> bool {
        self.failed_request(0).reached_anybody()
    }

    /// How far the request got out of this computer as it stands now
    /// (`FailedRequest::left`): a provider on this computer keeps it here.
    pub fn left(&self) -> Reached {
        self.failed_request(0).left()
    }

    /// Whom the request was for, and how far it got to each, as it stands
    /// now (`failed_request`): a try still under way may have reached
    /// them. A job to hand on took the profile's API key as far as the job
    /// went. The provider this computer asked, where it asked one, else the
    /// one the server was to hand it on to: a job the server got and
    /// didn't run, it didn't hand on.
    pub fn failed_request(&self, at: i64) -> FailedRequest {
        let way = locked(&self.way).clone();
        let server_reached = self.server.reached().unwrap_or(Reached::No);
        let server = way.server.map(|(name, to_hand_on)| ServerReached {
            name,
            reached: server_reached,
            with_key: to_hand_on && server_reached != Reached::No,
        });
        let provider = match (way.here, way.handed_on) {
            (Some((id, model)), _) => Some(ProviderReached {
                id,
                model,
                reached: self.provider.reached().unwrap_or(Reached::No),
                through_server: false,
            }),
            (None, Some((id, model, reached))) => Some(ProviderReached {
                id,
                model: Some(model).filter(|model| !model.trim().is_empty()),
                // Until the server's run ended, a job it got may have gone
                // on.
                reached: reached.unwrap_or(server_reached.min(Reached::Maybe)),
                through_server: true,
            }),
            (None, None) => None,
        };
        FailedRequest {
            server,
            provider,
            // What came back and couldn't be used without losing text
            // (`llm_request`): from the provider this computer asked, or
            // from the server's model (`ServerJobError::Unusable`).
            answer: self
                .provider
                .came_back()
                .or_else(|| self.server.came_back()),
            ..FailedRequest::new(at)
        }
    }
}

/// The job of `dictation` for `model`, from the dictation's `settings`: the
/// prompts the request carries with their texts, the word lists' terms, the
/// dictation's possibly misheard words, the context's parts, the effort the
/// profile asks of a provider's model, the way its request takes at
/// OpenRouter where that is the provider, and the time it may take.
pub(super) fn job_of(settings: &AppSettings, model: &JobModel, dictation: &Dictation<'_>) -> Job {
    let prompts = danywhere_core::prompt_library::requested(settings)
        .iter()
        .map(|prompt| JobPrompt {
            name: prompt.name.clone(),
            text: prompt.prompt.clone(),
        })
        .collect();
    // An effort is asked of a provider's model; a model of the server's own
    // is asked for none.
    let effort = match model {
        JobModel::Own { .. } => None,
        JobModel::Forwarded { model, .. } => {
            settings
                .active_post_process_provider()
                .and_then(|provider| {
                    danywhere_core::post_process_effort::for_request(settings, provider, model)
                })
        }
    };
    // DanyWhere (user, 2026-12-08): a job handed on to OpenRouter says the
    // way its request takes there, by what the profile's sign-in was for
    // (`openrouter_way`): the server then adds what this computer would,
    // the data policy with credit or the free models to fall back on, and
    // a server that doesn't know the way refuses the job. No other job
    // says one.
    let openrouter_way = danywhere_core::post_process_job::openrouter_way_of(settings, model);
    Job {
        text: dictation.text.to_string(),
        instruction: danywhere_core::prompt_frame::spoken_instruction_text(dictation.instruction)
            .map(str::to_string),
        prompts,
        known_terms: danywhere_core::word_lists::merged_vocabulary(settings),
        misheard: dictation.misheard.iter().map(JobMisheard::from).collect(),
        context: dictation.context.and_then(JobContext::of),
        effort,
        openrouter_way,
        time_limit_ms: u64::try_from(dictation.limit.as_millis()).unwrap_or(u64::MAX),
        // A post-processing, not a check of the names.
        name_check: None,
        // This computer's id, so that the server's request begins as
        // every request of this computer does (`llm_request`).
        request_id: Some(danywhere_core::llm_request::id_of(settings).to_string()),
    }
}

/// Whether the profile's provider post-processes from this computer when
/// the server was to and didn't: only with the user's setting, and only
/// where that provider is set up; otherwise the text goes out as dictated.
pub(super) fn falls_back(settings: &AppSettings) -> bool {
    settings.server_post_processing_fallback == ServerFallback::ProfileProvider
        && danywhere_core::post_process_setup::missing_reason(settings).is_none()
}

/// What the log says of `model`: its kind and its id, never a key.
pub(super) fn named(model: &JobModel) -> String {
    match model {
        JobModel::Own { id } => format!("the server's own model {id}"),
        JobModel::Forwarded {
            provider, model, ..
        } => format!("the provider {provider} with the model {model}, handed on"),
    }
}

/// Post-processes `dictation` at `server` if the settings and the server's
/// offer say so (`post_process_place::place_for`). While the server runs
/// it, `at_server` names the model.
pub(super) async fn attempt(
    server: Option<&dyn ServerPostProcess>,
    settings: &AppSettings,
    dictation: &Dictation<'_>,
    at_server: &AtServer,
) -> Attempt {
    let mut offer = server.and_then(ServerPostProcess::offer);
    // DanyWhere (user, 2026-12-08): a server that is to post-process the
    // dictation and has no session open right now (the app just started, or
    // the connection went) is waited for, as a run of a whole recording
    // waits for it, inside the dictation's one time limit. Nothing is sent
    // meanwhile, and a dictation that is post-processed here waits for
    // nothing.
    let awaited = server.filter(|_| offer.is_none() && waits_for_session(settings));
    if let Some(server) = awaited {
        let wait = SESSION_WAIT.min(dictation.limit);
        log::info!("No connection with the server; waiting up to {wait:?} for one");
        offer = server.offer_within(wait).await;
    }
    let name = offer.as_ref().map(|offer| offer.server.clone());
    let model = match place_for(settings, offer.as_ref().map(|offer| &offer.post_process)) {
        Place::Here => return Attempt::Here,
        Place::NoServer(why) => {
            let part = match why {
                NotOnServer::NoSession => ServerPart::Unreachable,
                NotOnServer::NotOffered | NotOnServer::NotForwarded => ServerPart::NotOffered,
            };
            at_server.server_not_reached(name.clone());
            return Attempt::NotRun(StepServer::here(name, part, false));
        }
        Place::Server(model) => model,
    };
    // The rule names the server only with its offer, and an offer comes of
    // a server.
    let Some(server) = server else {
        return Attempt::Here;
    };
    let mut job = job_of(settings, &model, dictation);
    // DanyWhere: a server that doesn't know the parts of a text gets the
    // text joined, as before there were parts, so that it refuses no job
    // and loses nothing (`server_protocol::TEXT_PARTS`).
    let knows_parts = offer.as_ref().is_some_and(|offer| {
        offer
            .post_process
            .knows(danywhere_core::server_protocol::TEXT_PARTS)
    });
    if !knows_parts {
        job.context = job.context.and_then(JobContext::without_parts);
    }
    // DanyWhere: and one that doesn't know the text worked on last gets it
    // as ordinary text pieces, as before (`server_protocol::LAST_TEXT`).
    let knows_last_text = offer.as_ref().is_some_and(|offer| {
        offer
            .post_process
            .knows(danywhere_core::server_protocol::LAST_TEXT)
    });
    if !knows_last_text {
        job.context = job.context.map(JobContext::without_last_text);
    }
    // Without a prompt and without an instruction there is nothing to ask
    // for: nobody is asked, as from this computer.
    let instructions = danywhere_core::prompt_library::request_instructions(
        &danywhere_core::prompt_library::requested(settings),
    );
    if instructions.trim().is_empty() && job.instruction.is_none() {
        return Attempt::Failed(PostProcessFailure::on_server(
            settings,
            &model,
            FailureReason::NoPrompt,
            dictation.limit,
        ));
    }
    log::info!("Post-processing at the server: {}", named(&model));
    // DanyWhere (user, 2026-12-08): a job to hand on carries the profile's
    // API key, so the key goes to the server wherever the job does. The
    // step keeps that (`StepServer::of_a_job`), for History's line "Sent".
    let to_hand_on = matches!(model, JobModel::Forwarded { .. });
    at_server.set(Some(model.clone()));
    at_server.server_asked(name.clone(), &model);
    let asked_at = std::time::Instant::now();
    let answer = server.run(model.clone(), job, dictation.limit).await;
    at_server.set(None);
    // DanyWhere: how far the job got, for History's line "Sent" where it
    // gave no text (`failed_request`): a job the server ran reached it,
    // and one it handed on reached the provider as its reason says; one
    // it refused reached it; one lost on the way may have, if a session
    // took it.
    let handed_on = matches!(model, JobModel::Forwarded { .. });
    let (server_reached, provider_reached) =
        danywhere_core::post_process_place::reached_through_server(&answer);
    at_server.server_answered(server_reached, provider_reached.filter(|_| handed_on));
    log::info!(
        "{}",
        super::timing::at_server(name.as_deref(), &model, asked_at.elapsed(), &answer)
    );
    let on_server = |reason| {
        Attempt::Failed(PostProcessFailure::on_server(
            settings,
            &model,
            reason,
            dictation.limit,
        ))
    };
    match answer {
        Ok(done) => {
            let (provider, model) = match &model {
                JobModel::Own { id } => (None, id.clone()),
                JobModel::Forwarded {
                    provider, model, ..
                } => (Some(provider.clone()), model.clone()),
            };
            Attempt::Ran(Box::new(ServerRun {
                server: StepServer::ran(name).of_a_job(to_hand_on),
                provider,
                model,
                done,
            }))
        }
        // It ran and failed, or ran out of the dictation's time: a failed
        // post-processing, as it would be from this computer.
        Err(ServerJobError::Failed(reason)) => on_server(reason),
        // What came back goes to History, as from a provider here.
        Err(ServerJobError::Unusable { reason, answer }) => {
            at_server.server.answer_unusable(answer.text());
            on_server(reason)
        }
        Err(ServerJobError::TimedOut) => on_server(FailureReason::Timeout),
        // The server's own doing: the setting says what follows.
        Err(ServerJobError::Refused(code)) => {
            log::warn!("The server didn't take the post-processing ({code:?})");
            Attempt::NotRun(StepServer::here(name, ServerPart::Failed, true).of_a_job(to_hand_on))
        }
        // The server's doing as well, by its limit: the client kept the
        // job here, so the dictation and its context didn't leave this
        // computer.
        Err(ServerJobError::NotSent(code)) => {
            log::warn!(
                "The post-processing didn't go to the server, which wouldn't take it ({code:?})"
            );
            Attempt::NotRun(StepServer::here(name, ServerPart::Failed, false))
        }
        // `sent`: whether a session took the job before it was lost. Only
        // then may the dictation and its context have left this computer:
        // no answer came, so whether the server got it isn't sure.
        Err(ServerJobError::Lost { sent }) => Attempt::NotRun(
            StepServer::here(name, ServerPart::Unreachable, sent)
                .of_a_job(to_hand_on)
                .sent_unsure(),
        ),
    }
}

/// Where the model of a dictation that begins now reads ahead what its
/// post-processing will start with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WarmUp {
    /// On this computer's way, as without a server (`model_warmup`).
    Here,
    /// The server sees to it: its own model reads ahead, and a provider's
    /// model, which the server would only hand the job on to, needs none.
    AtServer,
    /// Nowhere: the server was to post-process and can't right now, and
    /// nothing goes to another provider.
    Nowhere,
}

/// Has the server's own model read ahead what the post-processing of a
/// dictation with `settings` will begin with, if the settings and the
/// server's offer say that the server post-processes it
/// (`post_process_place::place_for`), and says where the warm-up is.
/// Nobody waits for it. Nothing is sent for a provider's model: its key
/// stays here until there is a dictation to post-process.
pub(crate) fn warm_up(server: Option<&dyn ServerPostProcess>, settings: &AppSettings) -> WarmUp {
    let offer = server.and_then(ServerPostProcess::offer);
    match place_for(settings, offer.as_ref().map(|offer| &offer.post_process)) {
        Place::Here => WarmUp::Here,
        Place::NoServer(_) if falls_back(settings) => WarmUp::Here,
        Place::NoServer(_) => WarmUp::Nowhere,
        Place::Server(JobModel::Forwarded { .. }) => WarmUp::AtServer,
        Place::Server(model) => {
            if let Some(server) = server {
                // What a dictation's job will begin with, and no text yet.
                let ahead = Dictation {
                    text: "",
                    instruction: None,
                    context: None,
                    misheard: &[],
                    limit: Duration::ZERO,
                };
                let job = job_of(settings, &model, &ahead);
                log::info!("Warming up at the server: {}", named(&model));
                server.warm(model, job);
            }
            WarmUp::AtServer
        }
    }
}

/// A probe against a real Sharplight server, the way a dictation takes
/// (sidecar note `qa/2026-12-11_1334_auftrag-nachbearbeitung-ueber-sharplight-server.md`):
/// the base address in `DANYWHERE_PROBE_SHARPLIGHT_BASE`, the key in
/// `DANYWHERE_PROBE_SHARPLIGHT_KEY`, the model in
/// `DANYWHERE_PROBE_SHARPLIGHT_MODEL` (`gemma-4-12b` without it). It prints
/// the offer, the time and the text, never the key.
#[cfg(test)]
mod probe {
    use super::*;
    use danywhere_core::prompt_library::PromptOrderEntry;
    use danywhere_core::settings::{get_default_settings, LLMPrompt};
    use danywhere_core::sharplight_server::ServerKind;
    use danywhere_transcription::sharplight_client::{SharplightClient, SharplightTarget};

    #[test]
    #[ignore = "needs a Sharplight server and its key"]
    fn against_a_real_sharplight_server() {
        let base = std::env::var("DANYWHERE_PROBE_SHARPLIGHT_BASE").expect("base address");
        let key = std::env::var("DANYWHERE_PROBE_SHARPLIGHT_KEY").expect("key");
        let model = std::env::var("DANYWHERE_PROBE_SHARPLIGHT_MODEL")
            .unwrap_or_else(|_| "gemma-4-12b".to_string());

        let mut settings = get_default_settings();
        settings.server_kind = ServerKind::Sharplight;
        settings.sharplight_address = base.clone();
        settings.server_post_processing =
            danywhere_core::post_process_place::ServerPostProcessing::Model { id: model.clone() };
        settings.post_process_prompts.push(LLMPrompt {
            id: "probe_prompt".to_string(),
            name: "Probe".to_string(),
            prompt: "Fix the punctuation and capitalization of the transcript. Keep its language and its words.".to_string(),
        });
        settings.post_process_prompt_order = vec![PromptOrderEntry::new("probe_prompt", true)];

        let link = SharplightClient::start();
        link.set_target(SharplightTarget::from_settings(&base, &key));
        let server = crate::sharplight_post_process::SharplightPostProcess(link);

        let dictation = Dictation {
            text: "also heute ist ein schöner tag wir gehen spazieren und danach essen wir ein eis am see",
            instruction: None,
            context: None,
            misheard: &[],
            limit: Duration::from_secs(60),
        };
        let started = std::time::Instant::now();
        let attempt = danywhere_core::runtime::block_on(attempt(
            Some(&server),
            &settings,
            &dictation,
            &AtServer::default(),
        ));
        let took = started.elapsed();
        println!(
            "PROBE offer: {:?}",
            server.offer().map(|offer| offer.post_process.models)
        );
        match &attempt {
            Attempt::Ran(run) => println!(
                "PROBE ran at {:?} with {} in {took:?} (the server reports {} ms of its own): {}",
                run.server.name, run.model, run.done.ms, run.done.text
            ),
            other => println!("PROBE did not run, after {took:?}: {other:?}"),
        }
        assert!(matches!(attempt, Attempt::Ran(_)), "{attempt:?}");
    }
}

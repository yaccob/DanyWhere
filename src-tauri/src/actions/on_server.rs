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
use danywhere_core::history_versions::{ServerPart, StepServer};
use danywhere_core::openrouter_way::OpenRouterWay;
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
/// model it is with, if it is with the server. Whoever stops waiting reads
/// it to say what ran out of time.
#[derive(Debug, Default)]
pub(super) struct AtServer(Mutex<Option<JobModel>>);

impl AtServer {
    /// The model the server runs the dictation with right now.
    pub fn model(&self) -> Option<JobModel> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn set(&self, model: Option<JobModel>) {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = model;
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
    let openrouter_way = match model {
        JobModel::Own { .. } => None,
        JobModel::Forwarded { provider, .. } => OpenRouterWay::for_provider(settings, provider),
    };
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
            return Attempt::NotRun(StepServer::here(name, part, false));
        }
        Place::Server(model) => model,
    };
    // The rule names the server only with its offer, and an offer comes of
    // a server.
    let Some(server) = server else {
        return Attempt::Here;
    };
    let job = job_of(settings, &model, dictation);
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
    let asked_at = std::time::Instant::now();
    let answer = server.run(model.clone(), job, dictation.limit).await;
    at_server.set(None);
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
        // then did the dictation and its context leave this computer.
        Err(ServerJobError::Lost { sent }) => Attempt::NotRun(
            StepServer::here(name, ServerPart::Unreachable, sent).of_a_job(to_hand_on),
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

use crate::app_ports::AppSide;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use crate::apple_intelligence;
use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::post_process_failure::{FailureReason, PostProcessFailure};
use danywhere_core::settings::{AppSettings, APPLE_INTELLIGENCE_PROVIDER_ID};
// DanyWhere: a post-processing's flow, and what it asks of whoever holds
// the model ([`ProfileModel`] for a profile's provider).
use danywhere_llm::flow::{Answer, AnswerForm, AskError};
use danywhere_transcription::transcription::TranscriptionManager;
use log::{debug, error, warn};
use once_cell::sync::Lazy;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::app_events::TranscriptionCompleteEvent;
use danywhere_core::dictation_flow::TranscriptionOutcome;

pub(crate) fn emit_transcription_complete(
    app: &AppHandle,
    outcome: TranscriptionOutcome,
    sample_count: usize,
    stop_time: Instant,
) {
    let event = TranscriptionCompleteEvent {
        outcome,
        audio_seconds: sample_count as f64
            / danywhere_audio::audio_toolkit::constants::WHISPER_SAMPLE_RATE as f64,
        wait_seconds: stop_time.elapsed().as_secs_f64(),
    };
    if let Err(e) = event.emit(app) {
        warn!("Failed to emit transcription complete: {e}");
    }
}

/// DanyWhere: the current recording session (`dictation_state`), bumped
/// per recording, so a late paste from an earlier session doesn't reset the
/// tray or hide the overlay of a newer one.
pub fn current_recording_session(app: &AppHandle) -> u64 {
    crate::app_ports::dictation_state(app).sessions().current()
}

/// DanyWhere: a new recording session begins (`dictation_start`); its
/// number.
pub(crate) fn begin_recording_session<R: tauri::Runtime>(app: &AppHandle<R>) -> u64 {
    crate::app_ports::dictation_state(app)
        .sessions()
        .begin_for(&crate::app_surface::phase_board(app))
}

// Shortcut Action Trait
pub trait ShortcutAction: Send + Sync {
    fn start(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str);
    fn stop(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str);
}

// DanyWhere: Handy's Transcribe Action is gone: the start and hold
// shortcuts (`start_keys`) start through the transcription coordinator and
// `dictation_start`, and end through [`stop_transcription`].

// DanyWhere: what builds a request and reads its answer moved to
// `danywhere_llm::flow`, where the program danywhere-server finds it too.
// The names stay, for the code and the tests here.
use danywhere_llm::flow::is_blank_transcription;
#[cfg(test)]
use danywhere_llm::flow::{
    answer_limit, ends_without_fallback, non_blank_post_processed_text, strip_invisible_chars,
};

// DanyWhere: the request a post-processing sent, for History's AI step.
use danywhere_core::history_versions::SentRequest;

// DanyWhere: a DanyWhere server may post-process a dictation instead of the
// profile's provider (`post_process_place`); `on_server` hands it the job.
mod on_server;
pub(crate) use on_server::WayBack;
mod timing;
// For the warm-up at a dictation's start (`model_warmup`).
use crate::post_process_signin::session::PlanSession;
use danywhere_core::history_versions::StepServer;
use danywhere_core::post_process_place::ServerPostProcess;
pub(crate) use on_server::{warm_up as warm_up_at_server, WarmUp};

/// What became of a transcription's post-processing.
#[derive(Debug, PartialEq, Eq)]
enum PostProcessOutcome {
    /// There was no speech to process.
    Skipped,
    /// DanyWhere: the text, and the request that produced it, as it went
    /// out (user, 2026-12-06): the single message when the structured
    /// request fell back to it.
    /// DanyWhere: and the instructions it carried, the spoken
    /// instruction's included, for History's step.
    Done {
        text: String,
        request: SentRequest,
        prompt: String,
    },
    /// The user asked for it, but it couldn't run or produced nothing, so the
    /// transcript goes out as it is. DanyWhere: with the reason, for the
    /// notice (`post_process_failure`).
    Failed(PostProcessFailure),
    /// DanyWhere: the person asked for the text before the answer came
    /// (`danywhere_core::insert_now`): it goes out as it is, and nothing
    /// failed.
    LetGo,
}

/// DanyWhere: a post-processing outcome, and the model that refused the
/// profile's effort (`post_process_effort`), so the text came at its default.
#[derive(Debug, PartialEq, Eq)]
struct PostProcessReport {
    outcome: PostProcessOutcome,
    effort_refused_by: Option<String>,
    /// DanyWhere: the DanyWhere server that ran it, and what computed
    /// there (`on_server`); `None`: this computer asked the profile's
    /// provider.
    server: Option<Box<on_server::ServerRun>>,
    /// DanyWhere: a DanyWhere server was to run it and didn't, and the
    /// profile's provider did from this computer, as the user's setting
    /// allows: what History's step says of the server.
    server_fallback: Option<StepServer>,
    /// DanyWhere: nothing of the dictation left this computer: the server
    /// was to run it, got nothing, and no other provider was asked.
    nothing_left: bool,
    /// DanyWhere: the server was to run it and didn't, and no other
    /// provider was asked: no model read the collected context.
    nobody_ran_it: bool,
    /// DanyWhere: whom its request was for and how far it got to each
    /// (`failed_request`), for History's line "Sent" where it gave no
    /// text; `None` where nothing was asked of anybody.
    request: Option<danywhere_core::failed_request::FailedRequest>,
}

impl From<PostProcessOutcome> for PostProcessReport {
    fn from(outcome: PostProcessOutcome) -> Self {
        Self {
            outcome,
            effort_refused_by: None,
            server: None,
            server_fallback: None,
            nothing_left: false,
            nobody_ran_it: false,
            request: None,
        }
    }
}

/// DanyWhere: [`post_process_transcription`] under the time limit from the
/// settings (Handy: a fixed 60 s). On timeout it falls back like any other
/// failure, so the original transcription goes out. Starting the local
/// model's server doesn't count (user, 2026-12-01, option a): the limit
/// counts once it is ready (`llm_timeouts::within_limit_once_ready`).
#[cfg(test)]
async fn post_process_within_time_limit(
    settings: &AppSettings,
    transcription: &str,
    spoken_instruction: Option<&str>,
    context: Option<&danywhere_core::dictation_context::ContextBlock>,
) -> PostProcessReport {
    post_process_within_time_limit_through(
        None,
        None,
        settings,
        transcription,
        spoken_instruction,
        context,
        &on_server::AtServer::default(),
    )
    .await
}

/// DanyWhere: [`post_process_within_time_limit`] with the DanyWhere server
/// that may post-process instead (`server`; `None`: none). The server's
/// attempt and the way back to the profile's provider share the one limit,
/// so a server that fails fast leaves time for the way back. The person's
/// asking for the text ends both (`danywhere_core::insert_now`). A timeout
/// names what it was with: the server's model, or the profile's provider.
/// `at_server` is where its tries are told, which its caller reads too.
async fn post_process_within_time_limit_through(
    server: Option<&dyn ServerPostProcess>,
    plan: Option<&PlanSession>,
    settings: &AppSettings,
    transcription: &str,
    spoken_instruction: Option<&str>,
    context: Option<&danywhere_core::dictation_context::ContextBlock>,
    at_server: &on_server::AtServer,
) -> PostProcessReport {
    let limit = time_limit(settings, transcription, spoken_instruction, context);
    let dictation = on_server::Dictation {
        text: transcription,
        instruction: spoken_instruction,
        context,
        limit,
    };
    let answer = danywhere_core::llm_timeouts::within_limit_once_ready(
        limit,
        post_process_dictation_through(server, plan, settings, &dictation, at_server),
    );
    let answered = match danywhere_core::insert_now::unless_asked(answer).await {
        Ok(answered) => answered,
        // DanyWhere: a request still under way may have reached them.
        Err(danywhere_core::insert_now::AskedFor) => {
            return PostProcessReport {
                request: Some(at_server.failed_request(crate::server_signin::unix_now())),
                ..PostProcessOutcome::LetGo.into()
            };
        }
    };
    match answered {
        Ok(report) => PostProcessReport {
            request: Some(at_server.failed_request(crate::server_signin::unix_now())),
            ..report
        },
        Err(_) => {
            warn!(
                "Post-processing timed out after {:?}; pasting the original transcription",
                limit
            );
            let failure = match at_server.model() {
                Some(model) => {
                    PostProcessFailure::on_server(settings, &model, FailureReason::Timeout, limit)
                }
                None => PostProcessFailure::timed_out(settings, limit),
            };
            // DanyWhere: a request still under way may have reached them.
            PostProcessReport {
                request: Some(at_server.failed_request(crate::server_signin::unix_now())),
                ..PostProcessOutcome::Failed(failure).into()
            }
        }
    }
}

/// DanyWhere: how long this dictation's post-processing may take: the
/// limit from the settings, which for the local model grows with what the
/// request carries (user, 2026-12-05; `llm_timeouts::post_process_timeout_for`).
fn time_limit(
    settings: &AppSettings,
    transcription: &str,
    spoken_instruction: Option<&str>,
    context: Option<&danywhere_core::dictation_context::ContextBlock>,
) -> std::time::Duration {
    danywhere_core::llm_timeouts::post_process_timeout_for(
        settings,
        danywhere_core::llm_timeouts::RequestSize::of_dictation(
            transcription,
            spoken_instruction,
            context,
        ),
    )
}

/// DanyWhere: a post-processing with `settings` that failed for `reason`
/// (`post_process_failure`).
fn failed(settings: &AppSettings, reason: FailureReason) -> PostProcessOutcome {
    PostProcessOutcome::Failed(PostProcessFailure::new(settings, reason))
}

/// DanyWhere: `context` (earlier dictations from the same window, see
/// `dictation_context`) goes after the active prompts, in every path; the
/// report also says whether the profile's effort was refused.
/// `spoken_instruction`: what the speaker said with
/// the instruction key, for this one dictation (`prompt_frame`).
#[cfg(test)]
async fn post_process_transcription(
    settings: &AppSettings,
    transcription: &str,
    spoken_instruction: Option<&str>,
    context: Option<&danywhere_core::dictation_context::ContextBlock>,
) -> PostProcessReport {
    let dictation = on_server::Dictation {
        text: transcription,
        instruction: spoken_instruction,
        context,
        limit: time_limit(settings, transcription, spoken_instruction, context),
    };
    post_process_dictation_through(
        None,
        None,
        settings,
        &dictation,
        &on_server::AtServer::default(),
    )
    .await
}

/// DanyWhere: what [`post_process_outcome`] says beyond its outcome.
#[derive(Default)]
struct Beyond {
    /// The reply came without the profile's effort.
    effort_refused: bool,
    /// The server that ran it.
    server: Option<Box<on_server::ServerRun>>,
    /// The server that was to run it and didn't, when the profile's
    /// provider was asked instead.
    server_fallback: Option<StepServer>,
    /// Nothing of the dictation left this computer.
    nothing_left: bool,
    /// The server didn't run it, and nobody else was asked.
    nobody_ran_it: bool,
}

/// DanyWhere: [`post_process_transcription`] of `dictation`, with the
/// DanyWhere server that may post-process instead (`server`; `None`:
/// none); while the server runs it, `at_server` names the model.
async fn post_process_dictation_through(
    server: Option<&dyn ServerPostProcess>,
    plan: Option<&PlanSession>,
    settings: &AppSettings,
    dictation: &on_server::Dictation<'_>,
    at_server: &on_server::AtServer,
) -> PostProcessReport {
    let mut beyond = Beyond::default();
    let outcome =
        post_process_outcome(server, plan, settings, dictation, at_server, &mut beyond).await;
    let done = matches!(outcome, PostProcessOutcome::Done { .. });
    // The model that was asked: the server's, where it ran it.
    let model = match &beyond.server {
        Some(run) => run.model.clone(),
        None => settings
            .active_post_process_provider()
            .and_then(|provider| settings.post_process_models.get(&provider.id))
            .cloned()
            .unwrap_or_default(),
    };
    PostProcessReport {
        effort_refused_by: (beyond.effort_refused && done).then_some(model),
        outcome,
        server: beyond.server,
        // Only a text that came says the way back was gone.
        server_fallback: beyond.server_fallback.filter(|_| done),
        nothing_left: beyond.nothing_left,
        nobody_ran_it: beyond.nobody_ran_it,
        // Whoever holds `at_server` reads it once this ended.
        request: None,
    }
}

/// DanyWhere: the profile's provider and model as the flow asks them
/// (`danywhere_llm::flow::Model`): through `llm_client`, with the profile's
/// effort and what OpenRouter's sign-in adds, or Apple Intelligence through
/// its own API. Why a request failed is found here, where the provider's
/// words are known: the flow is told the reason alone.
struct ProfileModel<'a> {
    settings: &'a AppSettings,
    /// The app's ChatGPT session, for ChatGPT's plan (`None`: none).
    plan: Option<&'a PlanSession>,
    provider: &'a danywhere_core::settings::PostProcessProvider,
    model: &'a str,
    api_key: String,
    /// The effort chosen for the profile, if any (`post_process_effort`).
    effort: Option<String>,
    /// The bytes of the text the answer has to hold
    /// (`RequestSize::answer_bytes`).
    answer_bytes: usize,
    /// What OpenRouter's sign-in says the request needs.
    extra_fields: serde_json::Map<String, serde_json::Value>,
    /// DanyWhere: the client's error of the last request that failed, for
    /// History's failed step (`failed_step::answer_shown`).
    said: std::sync::Mutex<Option<String>>,
}

impl<'a> ProfileModel<'a> {
    fn new(
        settings: &'a AppSettings,
        plan: Option<&'a PlanSession>,
        provider: &'a danywhere_core::settings::PostProcessProvider,
        model: &'a str,
        answer_bytes: usize,
    ) -> Self {
        let api_key = settings
            .post_process_api_keys
            .get(&provider.id)
            .cloned()
            .unwrap_or_default();
        let effort = danywhere_core::post_process_effort::for_request(settings, provider, model);
        if let Some(effort) = &effort {
            log::info!("Post-processing with effort '{effort}'");
        }
        Self {
            settings,
            plan,
            provider,
            model,
            api_key,
            effort,
            answer_bytes,
            // DanyWhere: what OpenRouter's sign-in says the request needs.
            extra_fields: crate::post_process_signin::openrouter_account::openrouter_request_fields(
                settings,
                &provider.id,
            ),
            said: std::sync::Mutex::new(None),
        }
    }

    /// DanyWhere: the client's error of the last request that failed.
    fn said(&self) -> Option<String> {
        self.said
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// DanyWhere: a request failed with the client's `error`.
    fn failed_with(&self, error: &str) {
        *self
            .said
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(error.to_string());
    }

    /// What a request says about reasoning, with the longest answer the
    /// flow names for it.
    fn reasoning(&self, answer_limit: Option<u64>) -> crate::llm_client::ReasoningRequest {
        // Ask these providers to skip reasoning/thinking — post-processing rarely
        // benefits from it and it adds seconds of latency. llm_client picks the
        // field the endpoint understands and retries without it if rejected.
        // DanyWhere: an effort chosen for the profile wins over this, and
        // Claude through OpenRouter thinks as its default has it
        // (`claude_at_openrouter`).
        crate::llm_client::ReasoningRequest {
            disable_by_default: danywhere_core::claude_at_openrouter::skips_thinking_by_default(
                &self.provider.id,
                self.model,
            ),
            effort: self.effort.clone(),
            extra_fields: self.extra_fields.clone(),
            answer_limit,
            answer_bytes: self.answer_bytes,
            effort_memory: self.settings.effort_memory.clone(),
        }
    }

    /// DanyWhere: why a request failed, for the notice
    /// (`post_process_failure`): tells a missing key from a refused one,
    /// and a 429 on OpenRouter's free tier may be the day's limit
    /// (`openrouter_tier::refine_failure`).
    async fn reason(&self, error: &str) -> FailureReason {
        let reason = danywhere_core::post_process_failure::classify_provider_error(
            &self.provider.id,
            error,
            !self.api_key.trim().is_empty(),
        );
        crate::post_process_signin::openrouter_tier::refine_failure(
            self.settings,
            self.provider,
            error,
            reason,
        )
        .await
    }

    /// Handle Apple Intelligence separately since it uses native Swift APIs.
    /// DanyWhere: its call holds its thread until the answer is there, so it
    /// runs on one of its own: the task goes on looking whether it was
    /// cancelled, its time is up or its text was asked for (`insert_now`).
    async fn ask_apple_intelligence(
        &self,
        system: String,
        user: String,
    ) -> Result<Answer, AskError> {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            let token_limit = self.model.trim().parse::<i32>().unwrap_or(0);
            let asked = danywhere_core::runtime::spawn_blocking(move || {
                apple_intelligence::check_apple_intelligence_availability().then(|| {
                    apple_intelligence::process_text_with_system_prompt(&system, &user, token_limit)
                })
            })
            .await;
            let answered = match asked {
                Ok(Some(answered)) => answered,
                Ok(None) => {
                    debug!(
                        "Apple Intelligence selected but not currently available on this device"
                    );
                    return Err(AskError::Final(FailureReason::Unavailable));
                }
                Err(e) => Err(e.to_string()),
            };
            match answered {
                Ok(result) if result.trim().is_empty() => {
                    debug!("Apple Intelligence returned an empty response");
                    Err(AskError::Final(FailureReason::EmptyReply))
                }
                Ok(result) => Ok(Answer {
                    content: Some(result),
                    effort_ignored: false,
                    form: AnswerForm::Text,
                }),
                Err(err) => {
                    error!(
                        "Apple Intelligence post-processing failed: {}",
                        danywhere_core::log_without_words::error_without_words(&err.to_string())
                    );
                    Err(AskError::Final(FailureReason::other(&err.to_string())))
                }
            }
        }

        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        {
            let _ = (system, user);
            debug!("Apple Intelligence provider selected on unsupported platform");
            Err(AskError::Final(FailureReason::Unavailable))
        }
    }
}

impl danywhere_llm::flow::Model for ProfileModel<'_> {
    fn provider_id(&self) -> &str {
        &self.provider.id
    }

    // DanyWhere: Claude through OpenRouter is asked as at Anthropic, in
    // one message (`claude_at_openrouter`).
    fn structured(&self) -> bool {
        danywhere_core::claude_at_openrouter::takes_schema(self.provider, self.model)
    }

    async fn ask_structured(
        &self,
        system: String,
        user: String,
        schema: serde_json::Value,
        answer_limit: Option<u64>,
    ) -> Result<Answer, AskError> {
        if self.provider.id == APPLE_INTELLIGENCE_PROVIDER_ID {
            return self.ask_apple_intelligence(system, user).await;
        }
        match crate::llm_client::send_chat_completion_with_schema(
            self.plan,
            self.provider,
            self.api_key.clone(),
            self.model,
            user,
            Some(system),
            Some(schema),
            &self.reasoning(answer_limit),
        )
        .await
        {
            Ok(completion) => Ok(Answer {
                content: completion.content,
                effort_ignored: completion.effort_ignored,
                form: AnswerForm::Json,
            }),
            Err(e) => {
                self.failed_with(&e);
                let reason = self.reason(&e).await;
                // DanyWhere: what happened, without the provider's words
                // (`log_without_words`); the notice keeps them.
                warn!(
                    "Structured output failed for provider '{}' ({:?}): {}",
                    self.provider.id,
                    reason,
                    danywhere_core::log_without_words::error_without_words(&e)
                );
                Err(AskError::Failed(reason))
            }
        }
    }

    async fn ask(&self, message: String, answer_limit: Option<u64>) -> Result<Answer, AskError> {
        match crate::llm_client::send_chat_completion(
            self.plan,
            self.provider,
            self.api_key.clone(),
            self.model,
            message,
            &self.reasoning(answer_limit),
        )
        .await
        {
            Ok(completion) => Ok(Answer {
                content: completion.content,
                effort_ignored: completion.effort_ignored,
                form: AnswerForm::Text,
            }),
            Err(e) => {
                self.failed_with(&e);
                error!(
                    "LLM post-processing failed for provider '{}': {}. Falling back to original transcription.",
                    self.provider.id,
                    danywhere_core::log_without_words::error_without_words(&e)
                );
                Err(AskError::Failed(self.reason(&e).await))
            }
        }
    }
}

/// Handy's post-processing. DanyWhere: tells `beyond` when the reply came
/// without the profile's effort (`llm_client::Completion`). The request
/// itself, with the schema and then as one message, is the flow's
/// (`danywhere_llm::flow::ask`), which the program danywhere-server runs
/// the same way. What needs the settings stays here: whether
/// post-processing is set up, the profile's prompts and word lists, and
/// who is asked ([`ProfileModel`]).
///
/// DanyWhere: with a DanyWhere server (`server`) the dictation may be
/// post-processed there instead (`on_server::attempt`); `beyond` then names
/// the server. A server that was to and didn't leaves the text as it was
/// dictated, unless the user's setting sends it to the profile's provider
/// (`on_server::falls_back`).
async fn post_process_outcome(
    server: Option<&dyn ServerPostProcess>,
    plan: Option<&PlanSession>,
    settings: &AppSettings,
    dictation: &on_server::Dictation<'_>,
    at_server: &on_server::AtServer,
    beyond: &mut Beyond,
) -> PostProcessOutcome {
    let on_server::Dictation {
        text: transcription,
        instruction: spoken_instruction,
        context,
        ..
    } = *dictation;
    // DanyWhere: with a spoken instruction an empty dictation still has
    // work to do: the instruction alone (F5 i).
    let has_instruction =
        danywhere_core::prompt_frame::spoken_instruction_text(spoken_instruction).is_some();
    if is_blank_transcription(transcription) && !has_instruction {
        debug!("Post-processing skipped because the transcription is empty");
        return PostProcessOutcome::Skipped;
    }

    match on_server::attempt(server, settings, dictation, at_server).await {
        on_server::Attempt::Here => {}
        on_server::Attempt::Ran(run) => {
            beyond.effort_refused = run.done.effort_refused;
            let outcome = PostProcessOutcome::Done {
                text: run.done.text.clone(),
                // The request as the server sent it, with the earlier
                // entries this computer's block carried.
                request: SentRequest {
                    system: run.done.request.system.clone(),
                    user: run.done.request.user.clone(),
                    context_entry_ids: context
                        .map(|block| block.entry_ids.clone())
                        .unwrap_or_default(),
                },
                // DanyWhere: a DanyWhere server that ran it built the
                // request itself.
                prompt: run.done.prompt.clone(),
            };
            beyond.server = Some(run);
            return outcome;
        }
        on_server::Attempt::Failed(failure) => return PostProcessOutcome::Failed(failure),
        on_server::Attempt::NotRun(not_run) => {
            if !on_server::falls_back(settings) {
                warn!(
                    "The server didn't post-process ({:?}); the text goes out as dictated",
                    not_run.part
                );
                beyond.nothing_left = !not_run.sent;
                beyond.nobody_ran_it = true;
                return PostProcessOutcome::Failed(PostProcessFailure::server_did_not());
            }
            warn!(
                "The server didn't post-process ({:?}); the profile's provider does, as the settings allow",
                not_run.part
            );
            beyond.server_fallback = Some(not_run);
            // DanyWhere: the overlay's ➤ names the provider from now on.
            at_server.way_back_taken();
        }
    }

    // DanyWhere: a provider, its model and its access, a key or the sign-in
    // (`post_process_setup`): without them the dictation doesn't leave the
    // computer, and the notice says what is missing, or that the setup was
    // never finished (review of 2026-11-27, M7).
    if let Some(reason) = danywhere_core::post_process_setup::missing_reason(settings) {
        debug!("Post-processing skipped because it is not set up ({reason:?})");
        return failed(settings, reason);
    }

    let provider = match settings.active_post_process_provider().cloned() {
        Some(provider) => provider,
        None => {
            debug!("Post-processing enabled but no provider is selected");
            return failed(settings, FailureReason::NoProvider);
        }
    };

    let model = settings
        .post_process_models
        .get(&provider.id)
        .cloned()
        .unwrap_or_default();

    // DanyWhere: a blank id for DanyWhere's own model stands for the
    // suggested one (`post_process_setup::lacks_model`), which
    // `local_llm::resolve` runs.
    if danywhere_core::post_process_setup::lacks_model(&provider.id, &model) {
        debug!(
            "Post-processing skipped because provider '{}' has no model configured",
            provider.id
        );
        return failed(settings, FailureReason::NoModel);
    }

    // DanyWhere: the profile's active prompts from the shared library, all
    // in one request (`prompt_library`), instead of Handy's selected prompt.
    // Without one a spoken instruction works alone; without either the flow
    // asks nobody (`FailureReason::NoPrompt`).
    let prompts = danywhere_core::prompt_library::requested(settings);
    if !prompts.is_empty() || has_instruction {
        log::info!(
            "{}",
            danywhere_core::prompt_library::request_log_line(&prompts)
        );
    }
    let instructions = danywhere_core::prompt_library::request_instructions(&prompts);
    // DanyWhere: the word lists in effect go along as known terms
    // (`llm_request`).
    let known_terms = danywhere_core::word_lists::merged_vocabulary(settings);
    let prompt_texts: Vec<String> = prompts.iter().map(|prompt| prompt.prompt.clone()).collect();
    let request = danywhere_llm::flow::Request {
        text: transcription,
        instruction: spoken_instruction,
        instructions: &instructions,
        prompts: &prompt_texts,
        id: danywhere_core::llm_request::id_of(settings),
        known_terms: &known_terms,
        context,
        // The limit is the caller's (`post_process_within_time_limit`).
        time_limit: None,
    };
    debug!(
        "Starting LLM post-processing with provider '{}' (model: {})",
        provider.id, model
    );
    let size = danywhere_core::llm_timeouts::RequestSize::of_dictation(
        transcription,
        spoken_instruction,
        context,
    );
    let profile_model = ProfileModel::new(settings, plan, &provider, &model, size.answer_bytes);

    // DanyWhere: once this request is over, however it ends, OpenRouter's
    // tier is asked again in the background when the key is on the free
    // tier (`openrouter_tier`); the dictation doesn't wait for it.
    let _tier_check =
        crate::post_process_signin::openrouter_tier::AfterRequest::new(settings, &provider.id);

    // DanyWhere: its tries go into `at_server`, so that a request that
    // gives no text says whether it reached the provider
    // (`failed_request`), also when the time runs out meanwhile.
    at_server.provider_asked(&provider.id, &model);
    let logged = danywhere_llm::flow::Logged {
        model: &profile_model,
        log: at_server.provider_log(),
    };
    // DanyWhere: and what went out, with its time, for History's failed
    // step (`failed_step`), also when the time runs out meanwhile.
    let asked = danywhere_llm::flow::Noted {
        model: &logged,
        log: at_server.sent_log(),
    };
    let asked_at = Instant::now();
    let answer = danywhere_llm::flow::ask(&request, &asked).await;
    if answer.is_err() {
        at_server.answered(profile_model.said().as_deref());
    }
    log::info!(
        "{}",
        timing::from_here(&provider.id, &model, asked_at.elapsed(), &answer)
    );
    match answer {
        Ok(Some(answered)) => {
            beyond.effort_refused = answered.effort_refused;
            PostProcessOutcome::Done {
                text: answered.text,
                request: answered.request,
                prompt: answered.prompt,
            }
        }
        Ok(None) => PostProcessOutcome::Skipped,
        Err(reason) => failed(settings, reason),
    }
}

// DanyWhere: a post-processing's result, a value of the core since the
// dictation ports were cleaned (`post_processing`).
use danywhere_core::dictation_context::{EarlierDictations, SentAsContext};
use danywhere_core::post_processing::ProcessedTranscription;

/// DanyWhere: History as a post-processing asks it: the earlier dictations
/// that go along as context, and where it is noted that they went. A
/// History job asks the `HistoryManager` itself, whatever its database's
/// lock takes; what a text waits for asks
/// `danywhere_storage::save_queue::BesideTheText`.
pub(crate) trait HistoryAsked: EarlierDictations + SentAsContext + Send + Sync {}

impl<T: EarlierDictations + SentAsContext + Send + Sync> HistoryAsked for T {}

/// DanyWhere: the transcription after post-processing with the settings of
/// the dictation's profile, if `post_process` asks for it; `context` says
/// which earlier dictations may go along as context (`dictation_context`).
/// With `prompt_ids` it post-processes with exactly those prompts of the
/// library, in that order,
/// instead of the profile's active ones (History's wand menu,
/// `prompt_library::with_only`). `spoken_instruction`: the entry's spoken
/// instruction, for History's wand, "Transcribe Again" and a redo for
/// another application's profile (`process_transcription_with_settings`).
///
/// DanyWhere: `settings` are those the work runs with: the stored ones for
/// History's own actions, a redo's target profile's values over them for a
/// redo (`profile_redo`). `way_back` is told at the moment the profile's
/// provider takes the post-processing over from a server that didn't run
/// it (`process_transcription_through`); `None`: nobody is. `history` is
/// where earlier dictations come from; `None`: a run without one.
// More arguments than Clippy likes: History and the way back's hook join
// the seven the function had, each a value of its own as in
// `process_transcription_through`.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn process_transcription_output_with(
    app: &AppHandle,
    history: Option<&dyn HistoryAsked>,
    settings: &AppSettings,
    transcription: &str,
    post_process: bool,
    context: &danywhere_core::dictation_context::ContextQuery,
    prompt_ids: Option<&[String]>,
    spoken_instruction: Option<&str>,
    way_back: Option<on_server::WayBack>,
) -> ProcessedTranscription {
    let mut settings = settings.clone();
    if let Some(ids) = prompt_ids {
        settings.post_process_prompt_order = danywhere_core::prompt_library::with_only(
            &settings.post_process_prompt_order,
            &settings.post_process_prompts,
            ids,
        );
    }
    // DanyWhere: the server the settings choose, a DanyWhere server's
    // session or a Sharplight server's link, which may post-process instead
    // of the profile's provider; a run without a window has none.
    let server = crate::chosen_server::PostProcessServer::of(app, &settings);
    // DanyWhere: what became of the context, once it is looked for: how many
    // earlier dictations went along and from where, or why none did, for
    // History's entry.
    let mut context_outcome = None;
    // DanyWhere: the app's ChatGPT session, for ChatGPT's plan.
    let plan = crate::post_process_signin::app_side::plan_session(app);
    let mut processed = process_transcription_through(
        server
            .as_ref()
            .map(crate::chosen_server::PostProcessServer::port),
        plan.as_ref(),
        history.map(|history| history as &dyn SentAsContext),
        &settings,
        transcription,
        spoken_instruction,
        post_process,
        context.dictation_language.as_deref(),
        |instructions| {
            let found = danywhere_core::collected_context::context_found_with_pieces(
                history.map(|history| history as &dyn EarlierDictations),
                &settings,
                instructions,
                context,
                transcription,
                spoken_instruction,
            );
            context_outcome = found.outcome;
            found.block
        },
        way_back,
    )
    .await;
    processed.context_outcome =
        context_outcome.and_then(|outcome| outcome.as_it_went(&processed.context_entry_ids));
    processed
}

/// DanyWhere: [`process_transcription_output_with`] with the `settings`
/// given (a dictation's, `dictation_snapshot`) instead of read through the
/// app. `context_for` builds the context block for the instructions it is
/// given (`dictation_context::context_from`); it is asked only when the
/// transcription is post-processed and has speech or a spoken instruction.
/// `dictation_language`: the language the speech recognition named for the
/// dictation, if any; a local model may get the factory prompt in it
/// (`local_models::prompt_choice`), and History's step keeps the text that
/// went out.
///
/// `spoken_instruction`: what the speaker said with the instruction key, for
/// this one dictation (qa note 2026-11-26_1720); `None`, empty or blank: no
/// instruction, as before. Whether it post-processes is the caller's
/// decision (`post_process`, from `dictation_snapshot::wants_post_processing`
/// for a dictation and its redo): an instruction asks for it there unless the
/// profile never post-processes (F2 i), and this doesn't overrule it. With
/// "never" in `settings` nothing goes to a provider, whatever the caller
/// asks (variant b, 2026-11-26). With an instruction a dictation without
/// speech is post-processed too (F5 i: the instruction alone), and History's
/// `post_process_prompt` carries the instruction's block after the prompts.
/// The context is built for the prompts alone.
///
/// DanyWhere: no DanyWhere server is asked on this way, whatever the
/// settings say ([`process_transcription_through`] takes one): the setup's
/// sample tries the provider that is being set up (`app_setup_probe`).
/// `plan` is the app's ChatGPT session (`None`: none).
pub(crate) async fn process_transcription_with_settings(
    plan: Option<&PlanSession>,
    settings: &AppSettings,
    transcription: &str,
    spoken_instruction: Option<&str>,
    post_process: bool,
    dictation_language: Option<&str>,
    context_for: impl FnOnce(&str) -> Option<danywhere_core::dictation_context::ContextBlock>,
) -> ProcessedTranscription {
    process_transcription_through(
        None,
        plan,
        None,
        settings,
        transcription,
        spoken_instruction,
        post_process,
        dictation_language,
        context_for,
        None,
    )
    .await
}

/// DanyWhere: the earlier dictations a post-processing's request takes as
/// context (`ids`), noted as sent through `noted` when this is dropped, as
/// far as the request got out of this computer (`AtServer::left`): surely
/// where its server or provider answered, maybe where none did (a try under
/// way counting as maybe); at the end of the post-processing, and also when
/// its future is dropped while the request is out, as a cancelled dictation
/// drops it. A request that never found a connection sent nothing of them,
/// nor did one to a provider on this computer (the local model).
struct ContextOnItsWay<'a> {
    noted: Option<&'a dyn danywhere_core::dictation_context::SentAsContext>,
    ids: Vec<i64>,
    at_server: &'a on_server::AtServer,
}

impl Drop for ContextOnItsWay<'_> {
    fn drop(&mut self) {
        let Some(noted) = self.noted else {
            return;
        };
        if !self.ids.is_empty() {
            noted.sent_as_context(&self.ids, self.at_server.left());
        }
    }
}

/// DanyWhere: what an entry keeps of what its post-processing's request
/// carried: the earlier dictations it took as context and the pieces
/// (`collected_context`).
struct CarriedAlong {
    entry_ids: Vec<i64>,
    pieces: Vec<danywhere_core::collected_context::ContextPiece>,
}

/// DanyWhere: what of `block` the entry keeps once its request was `made`
/// (a post-processing asked somebody); `None`: nothing. Only where the
/// request got to anybody, here or elsewhere, or may have
/// (`AtServer::reached_anybody`): the local model read them as a provider
/// elsewhere does, and History's step names what it ran with; not when no
/// connection came about, the local model didn't start, or a server was to
/// run it, got nothing, and nobody else was asked. Whether they left this
/// computer is another question (`AtServer::left`, `ContextOnItsWay`). The
/// pieces only where a model read them: a server that refused the job (one
/// unaware of them, say) didn't (`nobody_ran_it`).
fn carried_along(
    block: Option<&danywhere_core::dictation_context::ContextBlock>,
    made: bool,
    nobody_ran_it: bool,
    at_server: &on_server::AtServer,
) -> Option<CarriedAlong> {
    let block = block?;
    if !made || !at_server.reached_anybody() {
        return None;
    }
    Some(CarriedAlong {
        entry_ids: block.entry_ids.clone(),
        pieces: if nobody_ran_it {
            Vec::new()
        } else {
            block.pieces.clone()
        },
    })
}

/// DanyWhere: [`process_transcription_with_settings`] with the DanyWhere
/// server that may post-process instead of the profile's provider
/// (`server`, the session's client; `None`: none), by the application's
/// setting `server_post_processing` (`post_process_place`). History's step
/// then names the server and what computed there. `sent_as_context` is
/// where the earlier dictations its request takes as context are noted as
/// sent, once the request went out (`ContextOnItsWay`); `None`: nowhere.
/// `plan` is the app's ChatGPT session, for ChatGPT's plan (`None`: none).
/// `way_back` is told at the moment the profile's provider takes the
/// post-processing over from a server that didn't run it, for a dictation's
/// overlay (`SignTold::fell_back`); `None`: nobody is.
// More arguments than Clippy likes: the server, the ChatGPT session, where
// context is noted as sent and the way back's hook join the seven the
// function had, each a value of its own.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn process_transcription_through(
    server: Option<&dyn ServerPostProcess>,
    plan: Option<&PlanSession>,
    sent_as_context: Option<&dyn danywhere_core::dictation_context::SentAsContext>,
    settings: &AppSettings,
    transcription: &str,
    spoken_instruction: Option<&str>,
    post_process: bool,
    dictation_language: Option<&str>,
    context_for: impl FnOnce(&str) -> Option<danywhere_core::dictation_context::ContextBlock>,
    way_back: Option<on_server::WayBack>,
) -> ProcessedTranscription {
    // DanyWhere: a local model may get the factory prompt in the
    // dictation's language (`local_models::prompt_choice`); from here on the
    // settings carry the text that goes out, for the request and History.
    let choice = danywhere_core::local_models::prompt_choice::for_dictation(
        settings,
        danywhere_core::local_models::bundled(),
        dictation_language,
    );
    let localized = danywhere_core::local_models::prompt_choice::localized(settings, &choice);
    let settings: &AppSettings = &localized;
    let spoken_instruction =
        danywhere_core::prompt_frame::spoken_instruction_text(spoken_instruction);
    // DanyWhere: asked for, whatever the settings let it do (History keeps
    // the mark as asked).
    let asked_for = post_process;
    let post_process = post_process && settings.post_process_mode.allows();
    let mut final_text = transcription.to_string();
    let mut post_processed_text: Option<String> = None;
    let mut post_process_prompt: Option<String> = None;
    let mut post_process_prompt_name: Option<String> = None;
    let mut post_process_details = danywhere_core::history_versions::AiStepDetails::default();
    let mut post_process_failure: Option<PostProcessFailure> = None;
    let mut post_process_sent: Option<danywhere_core::failed_request::FailedRequest> = None;
    let mut post_process_failed_step: Option<danywhere_core::failed_step::FailedStep> = None;
    let mut post_process_effort_refused_by: Option<String> = None;
    let mut post_process_server_fallback = false;
    let mut let_go = false;
    let mut context_entry_ids: Vec<i64> = Vec::new();
    let mut pieces_sent = Vec::new();

    if post_process {
        log::info!("Post-processing prompt language: {choice}");
        // DanyWhere: the active prompts' instructions and names
        // (`prompt_library`), and earlier dictations from the same window,
        // if "Send Context" asked for them (the query then has a window).
        let (instructions, prompt_names, step_prompts) = {
            let prompts = danywhere_core::prompt_library::requested(settings);
            (
                danywhere_core::prompt_library::request_instructions(&prompts),
                danywhere_core::prompt_library::request_names(&prompts),
                // DanyWhere: each with its text as sent, for History's step.
                prompts
                    .iter()
                    .map(|prompt| danywhere_core::history_versions::StepPrompt {
                        name: prompt.name.clone(),
                        text: prompt.prompt.clone(),
                    })
                    .collect::<Vec<_>>(),
            )
        };
        // DanyWhere: nor before post-processing is set up, when nothing is
        // sent (`post_process_setup`).
        // DanyWhere: a model of a DanyWhere server's own needs no provider
        // set up here (`post_process_place::needs_no_provider`).
        let set_up = danywhere_core::post_process_setup::post_process_ready(settings)
            == danywhere_core::post_process_setup::Readiness::Ready
            || danywhere_core::post_process_place::needs_no_provider(settings);
        let context_block =
            if !set_up || (is_blank_transcription(&final_text) && spoken_instruction.is_none()) {
                None
            } else {
                context_for(&instructions)
            };
        // DanyWhere: its tries are told here, and the earlier dictations
        // the request takes as context count as sent once it went out or
        // may have, however it ends: also when the dictation is cancelled
        // while it is out, which drops this future (`ContextOnItsWay`).
        let at_server = on_server::AtServer::with_way_back(way_back);
        let _context_on_its_way = ContextOnItsWay {
            noted: sent_as_context,
            ids: context_block
                .as_ref()
                .map(|block| block.entry_ids.clone())
                .unwrap_or_default(),
            at_server: &at_server,
        };
        // A reply that's blank once cleaned is no better than none.
        let report = post_process_within_time_limit_through(
            server,
            plan,
            settings,
            &final_text,
            spoken_instruction,
            context_block.as_ref(),
            &at_server,
        )
        .await;
        // DanyWhere: where it ran, if a DanyWhere server had a part in it.
        let server_run = report.server;
        let server_fallback = report.server_fallback;
        let nothing_left = report.nothing_left;
        let nobody_ran_it = report.nobody_ran_it;
        let mut request_sent = report.request;
        // DanyWhere: nor is one that is no text at all (`reply_check`),
        // judged by what it was given.
        let material = danywhere_core::reply_check::Material {
            transcript: &final_text,
            spoken_instruction,
            alone: danywhere_core::reply_check::stands_alone(
                &final_text,
                spoken_instruction,
                context_block.as_ref(),
            ),
            context: context_block.as_ref(),
        };
        // The checks of the answer are the flow's too (`flow::checked`).
        let outcome = match report.outcome {
            PostProcessOutcome::Done {
                text,
                request,
                prompt,
            } => match danywhere_llm::flow::checked(text.clone(), &material) {
                Ok(text) => PostProcessOutcome::Done {
                    text,
                    request,
                    prompt,
                },
                Err(reason) => {
                    // DanyWhere: what came back stays in History, as an
                    // answer whose list didn't fit does.
                    if reason == FailureReason::ImplausibleReply {
                        at_server.answer_turned_down(&text);
                        request_sent =
                            Some(at_server.failed_request(crate::server_signin::unix_now()));
                    }
                    failed(settings, reason)
                }
            },
            outcome => outcome,
        };
        if matches!(outcome, PostProcessOutcome::Done { .. }) {
            post_process_effort_refused_by = report.effort_refused_by;
        }
        // DanyWhere: what the entry keeps of what the request carried
        // (`carried_along`).
        if let Some(carried) = carried_along(
            context_block.as_ref(),
            outcome != PostProcessOutcome::Skipped && !nothing_left,
            nobody_ran_it,
            &at_server,
        ) {
            context_entry_ids = carried.entry_ids;
            pieces_sent = carried.pieces;
        }
        // DanyWhere: the selection an old entry kept, where it went along
        // as its last piece, and what for.
        let selection_sent = context_block
            .as_ref()
            .and_then(|block| block.kept_selection.as_ref())
            .filter(|_| !pieces_sent.is_empty())
            .map(|kept| kept.used);
        match outcome {
            PostProcessOutcome::Skipped => {}
            PostProcessOutcome::LetGo => {
                let_go = true;
                post_process_sent = request_sent;
            }
            PostProcessOutcome::Failed(failure) => {
                // DanyWhere: the step as History shows it beside the steps
                // that worked: what was sent, to whom, the error and how
                // long it took (`failed_step`).
                post_process_failed_step = Some(at_server.failed_step(
                    chrono::Utc::now().timestamp_millis(),
                    danywhere_core::history_versions::AiStepDetails {
                        prompts: step_prompts.clone(),
                        instruction: spoken_instruction.map(str::to_string),
                        selection: selection_sent,
                        ..Default::default()
                    },
                    &failure,
                    context_block.as_ref(),
                ));
                post_process_failure = Some(failure);
                // DanyWhere: whom its request was for and how far it got
                // (`failed_request`); a failure before anybody was asked
                // keeps that nobody was.
                post_process_sent = Some(request_sent.unwrap_or_else(|| {
                    danywhere_core::failed_request::FailedRequest::new(
                        crate::server_signin::unix_now(),
                    )
                }));
            }
            PostProcessOutcome::Done {
                text: processed_text,
                request,
                prompt,
            } => {
                post_processed_text = Some(processed_text.clone());
                final_text = processed_text;
                // DanyWhere: what the request carried, the spoken
                // instruction's section included, as whoever built the
                // request says (this computer, or a DanyWhere server that
                // ran it), and the names of all its prompts for History's
                // step.
                post_process_prompt = Some(prompt);
                post_process_prompt_name = prompt_names;
                // DanyWhere: and what else made it (user, 2026-11-29): the
                // profile's provider and model, or what computed at the
                // DanyWhere server that ran it.
                let provider = settings.active_post_process_provider();
                let (provider, model, step_server) = match server_run {
                    Some(run) => (run.provider, Some(run.model), Some(run.server)),
                    None => (
                        provider.map(|provider| provider.id.clone()),
                        provider
                            .and_then(|provider| settings.post_process_models.get(&provider.id))
                            .filter(|model| !model.trim().is_empty())
                            .cloned(),
                        // The server that was to run it and didn't.
                        server_fallback.clone(),
                    ),
                };
                post_process_server_fallback = server_fallback.is_some();
                post_process_details = danywhere_core::history_versions::AiStepDetails {
                    prompts: step_prompts,
                    profile: None,
                    provider,
                    model,
                    instruction: spoken_instruction.map(str::to_string),
                    selection: selection_sent,
                    // DanyWhere: and the request word for word (user,
                    // 2026-12-06).
                    request: Some(request),
                    server: step_server,
                    // DanyWhere: and how long it took.
                    took_ms: at_server.took_ms(),
                    text_pieces: 0,
                };
            }
        }
    }

    // DanyWhere: a post-processing asked for that gave no text and asked
    // nobody (no speech, "never", ...) keeps that nobody got a request, so
    // History's line "Sent" can say that nothing went rather than that it
    // isn't known (`failed_request`).
    if asked_for && post_processed_text.is_none() && post_process_sent.is_none() {
        post_process_sent = Some(danywhere_core::failed_request::FailedRequest::new(
            crate::server_signin::unix_now(),
        ));
    }

    ProcessedTranscription {
        final_text,
        post_processed_text,
        post_process_prompt,
        post_process_prompt_name,
        post_process_details,
        post_process_failure,
        post_process_sent,
        post_process_failed_step,
        let_go,
        post_process_effort_refused_by,
        post_process_server_fallback,
        context_entry_ids,
        // DanyWhere: what became of the context is the caller's to say,
        // who looked for it (`context_for`).
        context_outcome: None,
        pieces_sent,
    }
}

/// DanyWhere: moved here from `dictation_snapshot`, which keeps the pure
/// part (`build`).
/// Takes the snapshot of the dictation whose recording `binding_id` ended as
/// `end`: reads what `dictation_snapshot::build` needs through `app`. Call it right after
/// the end chose the dictation's profile again (`app_profiles::choose_at_end`),
/// which says whether the recording is `transcribed_with_end_values`;
/// `spoken_instruction`: it went on to one, after a cut or from rest;
/// `ended`: the exit it ended through, in its workflow.
fn take_dictation_snapshot(
    app: &AppHandle,
    stored: &danywhere_core::settings::AppSettings,
    end: &danywhere_core::end_keys::EndChoice,
    binding_id: &str,
    transcribed_with_end_values: bool,
    spoken_instruction: bool,
    ended: Option<(danywhere_core::workflow::Followed, String)>,
) -> danywhere_core::dictation_snapshot::DictationSnapshot {
    let collection = app.try_state::<Arc<danywhere_core::context_collection::ContextCollection>>();
    // DanyWhere: the workflow the recording followed until this end: that of
    // its exit, else the one the coordinator still names while its stop runs.
    let (followed, exit) = ended.unzip();
    let followed =
        followed.or_else(|| crate::shortcut::profile_sync::kept_workflows(app).followed());
    // DanyWhere: a recording that went on to a spoken instruction ends
    // through an exit out of the instruction's circle, whose values count.
    danywhere_core::dictation_snapshot::build_followed_spoken(
        danywhere_core::dictation_snapshot::SnapshotInputs {
            // DanyWhere: when its recording session began, for the order of
            // its text pieces and what is spoken.
            recording_began_ms: crate::app_ports::dictation_state(app)
                .sessions()
                .began_at_ms(),
            stored,
            own_profile: app
                .state::<danywhere_core::app_profiles::CurrentDictation>()
                .own(),
            end,
            binding_id,
            transcribed_with_end_values,
            streaming: app.state::<Arc<TranscriptionManager>>().is_streaming(),
            session: current_recording_session(app),
            cancel_generation: app
                .state::<Arc<AudioRecordingManager>>()
                .cancel_generation(),
            // DanyWhere: the collected context's pieces as they are now, when
            // the recording ends; none without a collection.
            collected: match &collection {
                Some(collection) => collection.inner().as_ref(),
                None => &danywhere_core::context_collection::NoCollection,
            },
        },
        followed.as_ref(),
        spoken_instruction,
        exit.as_deref(),
    )
}

/// Stops the recording of `binding_id` and finishes the dictation as `end`
/// says (DanyWhere, `end_keys`): its end shortcut's append text,
/// post-processing (as far as the dictation's profile allows it) and
/// context. The transcription coordinator calls this for every end; it
/// starts a recording through `dictation_start` (DanyWhere: the start and
/// hold shortcuts aren't in [`ACTION_MAP`], their ids are their own,
/// `start_keys`).
pub fn stop_transcription(
    app: &AppHandle,
    binding_id: &str,
    shortcut_str: &str,
    kept: danywhere_core::workflow::orders::KeptKeys,
    end: &danywhere_core::end_keys::EndChoice,
    ended: Option<(danywhere_core::workflow::Followed, String)>,
) {
    // Handy's `TranscribeAction::stop`, left indented as it was so merges
    // from Handy stay small.
    {
        // Prevent a slow microphone from emitting a ready event or start chime
        // after the user has already requested stop.
        app.state::<Arc<AudioRecordingManager>>()
            .invalidate_recording_readiness();

        // DanyWhere: the cancel shortcut and the end shortcuts go with the
        // coordinator's phase (`coordinator_effects`), once this stop ran.

        let stop_time = Instant::now();
        debug!("TranscribeAction::stop called for binding: {}", binding_id);

        // DanyWhere: the spoken instruction this recording went on to, if
        // any (`dictation_flow::instruction`): the recording stopped now is
        // its section, and the dictation post-processes with it.
        let instruction = danywhere_core::dictation_flow::instruction::take_pending(
            crate::app_ports::dictation_state(app).instruction(),
            current_recording_session(app),
            binding_id,
        );

        let tm = Arc::clone(&app.state::<Arc<TranscriptionManager>>());

        // DanyWhere: the dictation's profile is chosen again now, by the
        // application in front when the recording ends, which is where its
        // text goes (user, 2026-11-16; `app_profiles::choose_at_end`).
        // The pills name it from here on. A live decode made with the
        // start's values no longer fits: the recording is transcribed in one
        // go with the end's values, its model loading meanwhile.
        // While the recording ran, the pill named the profile it would end
        // with (`overlay::follow`); from here on only the end's choice
        // names it.
        let stored = crate::settings_store::get_settings(app);
        let settled =
            crate::overlay::at_the_end(app, current_recording_session(app), &stored, || {
                let frontmost =
                    danywhere_core::app_profiles::frontmost_if_choosing(&stored, &AppSide::of(app));
                danywhere_core::app_profiles::settle_at_end(
                    &stored,
                    &app.state::<danywhere_core::app_profiles::CurrentDictation>(),
                    frontmost.as_deref(),
                    &crate::app_ports::AppSide::of(app),
                    &|model| {
                        tm.cancel_stream();
                        tm.initiate_model_load(model, true);
                    },
                    end,
                )
            });
        // DanyWhere: a held key's end follows its key into the profile the
        // dictation ends in (`end_keys::followed`).
        let end = &settled.end;
        // DanyWhere: everything the rest of this dictation runs with, read
        // once now that its profile is settled (`dictation_snapshot`): its
        // profile's settings and values, the end it ends with, whether it
        // post-processes and sends context, its session and cancel
        // generation. From the same stored settings the overlay's sign was
        // asked with at a change of profile.
        let snapshot = take_dictation_snapshot(
            app,
            &stored,
            end,
            binding_id,
            settled.transcription_differs,
            instruction.is_some(),
            ended,
        )
        .ended_by(shortcut_str, kept);
        // DanyWhere: with its spoken instruction, after a cut or from rest;
        // one from rest in a profile that never post-processes is an
        // ordinary dictation (`dictation_flow::instruction::at_the_end`).
        let (snapshot, instruction) =
            danywhere_core::dictation_flow::instruction::at_the_end(snapshot, instruction);

        // DanyWhere: the rest of the dictation goes through its ports
        // (`dictation_flow`): what shows and sounds now that the recording
        // stopped, then the task that finishes it.
        let ports = crate::app_ports::dictation_flow::AppPorts::new(app, &snapshot);
        danywhere_core::dictation_flow::stopped(&snapshot, &ports);

        let binding_id = binding_id.to_string(); // Clone binding_id for the async task

        danywhere_core::runtime::spawn(danywhere_core::dictation_flow::finish_dictation(
            danywhere_core::dictation_flow::Dictation {
                snapshot,
                binding_id,
                stop_time,
                // DanyWhere: the hold on DanyWhere's input source the
                // recording's start took, if any (`dictation_start`).
                input_source: crate::app_ports::dictation_state(app)
                    .recording_hold()
                    .take(),
                instruction: instruction.map(|pending| pending.into_part()),
            },
            ports,
        ));

        debug!(
            "TranscribeAction::stop completed in {:?}",
            stop_time.elapsed()
        );
    }
}

// Cancel Action
struct CancelAction;

impl ShortcutAction for CancelAction {
    fn start(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        crate::app_ports::cancel::cancel_current_operation(app);
    }

    fn stop(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // Nothing to do on stop for cancel
    }
}

// Paste Last Transcript Action
struct PasteLastTranscriptAction;

impl ShortcutAction for PasteLastTranscriptAction {
    fn start(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // Delivered on release: while the shortcut's modifiers are still held,
        // a simulated Cmd+V would arrive as e.g. Option+Shift+Cmd+V.
    }

    fn stop(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // DanyWhere: without Accessibility it reaches DanyWhere only where it
        // can't be the "Insert Last Dictation" service's shortcut; it copies
        // then.
        crate::app_dictation_keys::paste_last_transcript(app, current_recording_session(app));
    }
}

// Copy Last Transcript Action (DanyWhere)
struct CopyLastTranscriptAction;

impl ShortcutAction for CopyLastTranscriptAction {
    fn start(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // Copied on release, like Paste Last Transcript.
    }

    fn stop(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // During a dictation it ends the dictation and puts its text on the
        // clipboard once it's ready.
        crate::app_dictation_keys::copy_last_transcript(app, current_recording_session(app));
    }
}

// Switch Profile Action (DanyWhere, `app_keys`), which replaced "Switch
// Word List".
struct CycleProfileAction;

impl ShortcutAction for CycleProfileAction {
    fn start(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // Switched on release, so a held key or key repeat switches once.
    }

    fn stop(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // Switching registers and unregisters shortcuts, which the handler
        // thread itself serves: off that thread, or it waits for itself.
        let app = app.clone();
        crate::shortcut::off_handler_thread(move || {
            danywhere_core::app_keys::switch_to_next(&AppSide::of(&app));
        });
    }
}

// Choose Profile by Application on/off (DanyWhere, `app_profiles`)
struct ToggleProfileAutoAction;

impl ShortcutAction for ToggleProfileAutoAction {
    fn start(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // Switched on release, so a held key or key repeat switches once.
    }

    fn stop(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // Switching registers and unregisters shortcuts, which the handler
        // thread itself serves: off that thread, or it waits for itself.
        let app = app.clone();
        crate::shortcut::off_handler_thread(move || {
            danywhere_core::app_profiles::toggle_from_shortcut(
                &AppSide::of(&app),
                &AppSide::of(&app),
            );
        });
    }
}

// Test Action
struct TestAction;

impl ShortcutAction for TestAction {
    fn start(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str) {
        log::info!(
            "Shortcut ID '{}': Started - {} (App: {})", // Changed "Pressed" to "Started" for consistency
            binding_id,
            shortcut_str,
            app.package_info().name
        );
    }

    fn stop(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str) {
        log::info!(
            "Shortcut ID '{}': Stopped - {} (App: {})", // Changed "Released" to "Stopped" for consistency
            binding_id,
            shortcut_str,
            app.package_info().name
        );
    }
}

// Static Action Map
pub static ACTION_MAP: Lazy<HashMap<String, Arc<dyn ShortcutAction>>> = Lazy::new(|| {
    let mut map = HashMap::new();
    map.insert(
        "cancel".to_string(),
        Arc::new(CancelAction) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "paste_last_transcript".to_string(),
        Arc::new(PasteLastTranscriptAction) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "copy_last_transcript".to_string(),
        Arc::new(CopyLastTranscriptAction) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        danywhere_core::app_keys::CYCLE_PROFILE_BINDING.to_string(),
        Arc::new(CycleProfileAction) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        danywhere_core::app_profiles::TOGGLE_BINDING.to_string(),
        Arc::new(ToggleProfileAutoAction) as Arc<dyn ShortcutAction>,
    );
    // DanyWhere: the shortcuts of the collected context.
    map.extend(crate::app_ports::context_keys::actions());
    map.insert(
        "test".to_string(),
        Arc::new(TestAction) as Arc<dyn ShortcutAction>,
    );
    map
});

#[cfg(test)]
mod tests;

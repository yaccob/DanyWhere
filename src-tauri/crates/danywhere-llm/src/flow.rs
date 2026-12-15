//! The flow of one post-processing, against whoever holds the model.
//!
//! [`run`] takes the values of one dictation's post-processing and asks a
//! [`Model`]: it builds the request with the fixed frame (`prompt_frame`),
//! asks with a schema for the answer where the model takes one and once
//! more as one message when that fails, keeps the time limit, and checks
//! that the answer is a text. It knows no settings, no profile and no
//! provider's address: those are the caller's, who resolves them into the
//! values and into the [`Model`].
//!
//! Two callers run it. The app resolves a profile and asks through its own
//! client, with the context block it built from History. A DanyWhere server
//! gets a job over the wire (`danywhere_core::post_process_job`) and runs
//! it with [`run_job`], which builds the same values from the job's parts.

use std::future::Future;
use std::time::Duration;

use danywhere_core::collected_context::{self, ContextPiece};
use danywhere_core::dictation_context::{prompt_with_context, ContextBlock};
use danywhere_core::failed_request::{ReachLog, Reached};
use danywhere_core::history_versions::SentRequest;
use danywhere_core::llm_timeouts::{self, RequestSize};
use danywhere_core::post_process_failure::FailureReason;
use danywhere_core::post_process_job::Job;
use danywhere_core::prompt_frame::{
    self, InstructionFraming, RequestSelection, TRANSCRIPTION_FIELD,
};
use danywhere_core::prompt_library;
use danywhere_core::reply_check::{self, strip_think_block};
use danywhere_core::settings::{LLMPrompt, LOCAL_MODEL_PROVIDER_ID};
use danywhere_core::transcript_text::WordListMatch;
use log::{debug, error, info, warn};

/// What an answer's text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerForm {
    /// JSON after the schema of the request, with the text in its field
    /// (`prompt_frame::transcription_output_schema`).
    Json,
    /// The text itself.
    Text,
}

/// What a model answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The answer; `None` when it has no content.
    pub content: Option<String>,
    /// The model refused the effort asked for and answered at its default.
    pub effort_ignored: bool,
    /// What `content` is, for an answer to [`Model::ask_structured`]; an
    /// answer to [`Model::ask`] is always the text itself.
    pub form: AnswerForm,
}

/// Why a model gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskError {
    /// The request failed. After [`Model::ask_structured`] the same request
    /// as one message may still work, unless the reason is one that would
    /// fail it as well ([`asks_again`]).
    Failed(FailureReason),
    /// The model can't answer at all: nothing is asked again.
    Final(FailureReason),
}

/// Whoever holds the model of a post-processing: how a request reaches it.
/// The reasons of its errors are its own to find (a provider's status, a
/// missing key): the flow only decides what follows.
pub trait Model: Sync {
    /// The provider's id as the fixed frame and the limits know it
    /// (`settings::LOCAL_MODEL_PROVIDER_ID` for a model that the runner
    /// itself holds).
    fn provider_id(&self) -> &str;

    /// It takes a system message and a schema for its answer.
    fn structured(&self) -> bool;

    /// Asks with a system message and the user's message, for an answer
    /// after `schema`, of at most `answer_limit` tokens when one is named.
    fn ask_structured(
        &self,
        system: String,
        user: String,
        schema: serde_json::Value,
        answer_limit: Option<u64>,
    ) -> impl Future<Output = Result<Answer, AskError>> + Send;

    /// Asks with one message.
    fn ask(
        &self,
        message: String,
        answer_limit: Option<u64>,
    ) -> impl Future<Output = Result<Answer, AskError>> + Send;
}

/// DanyWhere: `model`, its tries told to `log` as they begin and end
/// (`danywhere_core::failed_request::ReachLog`): whoever runs a
/// post-processing learns from it whether a request that gave no text
/// reached the model, for History's line "Sent". A try ends as far as its
/// result says ([`reached_by`]); one still under way when its caller stops
/// waiting may have reached it.
pub struct Logged<'a, M> {
    pub model: &'a M,
    pub log: &'a ReachLog,
}

/// How far a try that ended with `result` got: an answer came from whoever
/// got the request; a failure as its reason says
/// (`FailureReason::reached`).
pub fn reached_by(result: &Result<Answer, AskError>) -> Reached {
    match result {
        Ok(_) => Reached::Yes,
        Err(AskError::Failed(reason) | AskError::Final(reason)) => reason.reached(),
    }
}

impl<M: Model> Model for Logged<'_, M> {
    fn provider_id(&self) -> &str {
        self.model.provider_id()
    }

    fn structured(&self) -> bool {
        self.model.structured()
    }

    async fn ask_structured(
        &self,
        system: String,
        user: String,
        schema: serde_json::Value,
        answer_limit: Option<u64>,
    ) -> Result<Answer, AskError> {
        self.log.begin();
        let result = self
            .model
            .ask_structured(system, user, schema, answer_limit)
            .await;
        self.log.end(reached_by(&result));
        result
    }

    async fn ask(&self, message: String, answer_limit: Option<u64>) -> Result<Answer, AskError> {
        self.log.begin();
        let result = self.model.ask(message, answer_limit).await;
        self.log.end(reached_by(&result));
        result
    }
}

/// One post-processing, as the values the flow works on.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    /// The dictation's text.
    pub text: &'a str,
    /// What the speaker said with the instruction key; `None`, empty or
    /// blank: no instruction.
    pub instruction: Option<&'a str>,
    /// The instructions of the prompts the request carries
    /// (`prompt_library::request_instructions`); empty without a prompt.
    pub instructions: &'a str,
    /// The word lists' terms in effect.
    pub known_terms: &'a [String],
    /// The dictation's words that resemble one of the terms.
    pub misheard: &'a [WordListMatch],
    /// What goes along as context.
    pub context: Option<&'a ContextBlock>,
    /// How long it may take; `None`: as long as the model takes.
    pub time_limit: Option<Duration>,
}

/// A post-processing that gave a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    /// The text, checked: not blank, and a text.
    pub text: String,
    /// The request that produced it, as it went out: the one message when
    /// the request with the schema fell back to it.
    pub request: SentRequest,
    /// The instructions the request carried, the spoken instruction's
    /// block included, for History's step.
    pub prompt: String,
    /// The model refused the effort asked for.
    pub effort_refused: bool,
}

/// What became of a post-processing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// There was no speech to process, and no instruction.
    Skipped,
    Done(Done),
    /// It couldn't run or produced nothing.
    Failed(FailureReason),
    /// It took longer than the request's limit, which comes along.
    TimedOut(Duration),
}

/// Strip invisible Unicode characters that some LLMs may insert
pub fn strip_invisible_chars(s: &str) -> String {
    s.replace(['\u{200B}', '\u{200C}', '\u{200D}', '\u{FEFF}'], "")
}

/// Build a system prompt from the user's prompt template.
/// Removes `${output}` placeholder since the transcription is sent as the user message.
fn build_system_prompt(prompt_template: &str) -> String {
    prompt_template.replace("${output}", "").trim().to_string()
}

/// DanyWhere: the system prompt and the user's message for a provider with
/// structured output. A prompt with `${output}` goes as before; any other
/// gets the fixed frame, and the transcript comes in tags (`prompt_frame`).
/// A spoken instruction ends the system prompt, after the context. Neither
/// the transcript nor the context can fake a spoken instruction. The
/// selected text, if one goes along (`selected_text`), opens the user's
/// message in its tags, before the transcript; a rework gets the rework's
/// frame (`prompt_frame::frame_text`). `framing` carries the spoken
/// instruction as `prompt_frame::instruction_framing` chose. The collected
/// context `pieces`, if any, follows the transcript in its tags, and its
/// explanation the context (`collected_context`); without them the
/// request is what it was.
pub fn structured_request(
    prompt: &str,
    context: Option<&str>,
    spoken_instruction: Option<&str>,
    selection: Option<RequestSelection<'_>>,
    pieces: &[ContextPiece],
    transcription: &str,
    framing: InstructionFraming,
) -> (String, String) {
    if prompt_frame::uses_output_placeholder(prompt) {
        let context = context.map(prompt_frame::defuse_spoken_instruction);
        let context = collected_context::context_with_explanation(context.as_deref(), pieces);
        return (
            prompt_frame::with_spoken_instruction_carrying(
                &build_system_prompt(&prompt_with_context(prompt, context.as_deref())),
                spoken_instruction,
                InstructionFraming::Block,
                !pieces.is_empty(),
            ),
            transcript_with_selection(selection, pieces, transcription),
        );
    }
    prompt_frame::framed_request_carrying(
        prompt,
        context,
        spoken_instruction,
        selection,
        pieces,
        transcription,
        framing,
    )
}

/// DanyWhere: for a prompt with `${output}`, the transcript as material,
/// after the selected text in its tags when one goes along, and the
/// collected context in its tags after it (`collected_context`); with
/// pieces, neither the selection nor the transcript can open or close
/// theirs.
fn transcript_with_selection(
    selection: Option<RequestSelection<'_>>,
    pieces: &[ContextPiece],
    transcription: &str,
) -> String {
    let transcription = prompt_frame::defuse_material(transcription);
    let part = match selection {
        Some(selection) => format!(
            "{}\n\n{transcription}",
            prompt_frame::tagged_selection(selection.text)
        ),
        None => transcription,
    };
    if pieces.is_empty() {
        return part;
    }
    collected_context::with_pieces_after(collected_context::defuse_pieces_tags(&part), pieces)
}

/// DanyWhere: the one message for a provider without structured output. A
/// prompt with `${output}` gets the transcript in its place, as before; any
/// other gets the frame, and the transcript in tags at the end. The context
/// block goes after the filled-in prompt, so a context text can never be
/// taken for the placeholder. A spoken instruction is the last of the
/// instructions: after the context, before the transcript in tags, or at
/// the end of a prompt with `${output}`. Neither the transcript nor the
/// context can fake a spoken instruction. The selected text, if one goes
/// along, comes in its tags right before the transcript, also in place of
/// `${output}`; a rework gets the rework's frame. `framing` and `pieces`
/// as in [`structured_request`]: with `${output}` the pieces follow the
/// transcript in its place, and their explanation the context.
pub fn single_message_request(
    prompt: &str,
    context: Option<&str>,
    spoken_instruction: Option<&str>,
    selection: Option<RequestSelection<'_>>,
    pieces: &[ContextPiece],
    transcription: &str,
    framing: InstructionFraming,
) -> String {
    if prompt_frame::uses_output_placeholder(prompt) {
        let context = context.map(prompt_frame::defuse_spoken_instruction);
        let context = collected_context::context_with_explanation(context.as_deref(), pieces);
        return prompt_frame::with_spoken_instruction_carrying(
            &prompt_with_context(
                &prompt.replace(
                    prompt_frame::OUTPUT_PLACEHOLDER,
                    &transcript_with_selection(selection, pieces, transcription),
                ),
                context.as_deref(),
            ),
            spoken_instruction,
            InstructionFraming::Block,
            !pieces.is_empty(),
        );
    }
    prompt_frame::framed_message_carrying(
        prompt,
        context,
        spoken_instruction,
        selection,
        pieces,
        transcription,
        framing,
    )
}

/// Returns `true` when a transcription has no meaningful content to
/// post-process (empty or whitespace-only). Used to skip the post-processing
/// LLM call when nothing was actually transcribed, which would otherwise make
/// the model reply with an error message such as "you need to provide the
/// transcription".
pub fn is_blank_transcription(transcription: &str) -> bool {
    transcription.trim().is_empty()
}

/// `text`, unless it is blank: a reply that's blank once cleaned is no
/// better than none.
pub fn non_blank_post_processed_text(text: String) -> Option<String> {
    if is_blank_transcription(&text) {
        warn!(
            "Post-processing returned an empty response. Falling back to original transcription."
        );
        None
    } else {
        Some(text)
    }
}

/// DanyWhere: the longest answer this dictation's post-processing asks
/// for: one of DanyWhere's own models grows with the dictation (user,
/// 2026-12-05 16:32, option a; `llm_timeouts::local_answer_limit`), the
/// local model's helper and a Sharplight server's chat model alike
/// (`post_process_place::asks_own_model`; user, 2026-12-12, 312 a); other
/// providers name none.
pub fn answer_limit(
    provider_id: &str,
    transcription: &str,
    spoken_instruction: Option<&str>,
    context: Option<&ContextBlock>,
) -> Option<u64> {
    danywhere_core::post_process_place::asks_own_model(provider_id).then(|| {
        llm_timeouts::local_answer_limit(RequestSize::of_dictation(
            transcription,
            spoken_instruction,
            context,
        ))
    })
}

/// DanyWhere: the request a post-processing sends, for History's AI step
/// (user, 2026-12-06): `system` and `user` as they go to the provider, and
/// the earlier entries of `context` they carry.
fn sent_request(system: Option<&str>, user: &str, context: Option<&ContextBlock>) -> SentRequest {
    SentRequest {
        system: system.map(str::to_string),
        user: user.to_string(),
        context_entry_ids: context
            .map(|block| block.entry_ids.clone())
            .unwrap_or_default(),
    }
}

/// DanyWhere: the reasons of a failed structured request that a second
/// request without the schema would meet as well (lead, 2026-11-26): a
/// limit, an ended sign-in, a plan that may not be used, a dictation too
/// long for the model on this computer (2026-12-06).
pub fn ends_without_fallback(reason: &FailureReason) -> bool {
    matches!(
        reason,
        FailureReason::TooLongForLocalModel
            | FailureReason::PlanLimit
            | FailureReason::FreeBusy
            | FailureReason::FreeDailyLimit
            | FailureReason::NoCredit
            | FailureReason::KeyLimit
            | FailureReason::RateLimited
            | FailureReason::SignInExpired
            | FailureReason::PlanNotEligible
    )
}

/// DanyWhere: whether a structured request to `provider_id` that failed
/// for `reason` is asked again as one message. A provider is, unless the
/// reason is one the one message would meet as well
/// ([`ends_without_fallback`]). A model of DanyWhere's own
/// (`LOCAL_MODEL_PROVIDER_ID`, in the app and in danywhere-server) is only
/// when the schema can be the cause: its helper refused the request with
/// 400 or 422, for another reason than its length (that one is
/// [`FailureReason::TooLongForLocalModel`]). Anything else (a helper that
/// didn't start, a file that goes, no connection, a 5xx, a timeout) would
/// start the helper again or wait as long again for the same failure.
pub fn asks_again(provider_id: &str, reason: &FailureReason) -> bool {
    if provider_id == LOCAL_MODEL_PROVIDER_ID {
        return matches!(reason, FailureReason::Status(400 | 422));
    }
    !ends_without_fallback(reason)
}

/// Post-processes `request` with `model`: [`ask`] under the request's time
/// limit, which counts once the model is ready
/// (`llm_timeouts::within_limit_once_ready`), then the checks of the answer
/// ([`checked`]).
pub async fn run<M: Model>(request: &Request<'_>, model: &M) -> Outcome {
    let asked = ask(request, model);
    let answered = match request.time_limit {
        Some(limit) => match llm_timeouts::within_limit_once_ready(limit, asked).await {
            Ok(answered) => answered,
            Err(_) => {
                warn!(
                    "Post-processing timed out after {limit:?}; pasting the original transcription"
                );
                return Outcome::TimedOut(limit);
            }
        },
        None => asked.await,
    };
    let Answered {
        text,
        request: sent,
        effort_refused,
    } = match answered {
        Ok(Some(answered)) => answered,
        Ok(None) => return Outcome::Skipped,
        Err(reason) => return Outcome::Failed(reason),
    };
    let instruction = prompt_frame::spoken_instruction_text(request.instruction);
    let context = request.context;
    let material = reply_check::Material {
        transcript: request.text,
        spoken_instruction: instruction,
        selection: context.and_then(|block| block.selected_text.as_deref()),
    };
    let text = match checked(text, &material) {
        Ok(text) => text,
        Err(reason) => return Outcome::Failed(reason),
    };
    // DanyWhere: the spoken instruction's block as the request carried it,
    // for History (the same for every provider).
    let framing = prompt_frame::instruction_framing(
        request.instructions,
        instruction,
        context.and_then(ContextBlock::request_selection),
        request.text,
    );
    Outcome::Done(Done {
        text,
        request: sent,
        prompt: prompt_frame::with_spoken_instruction_carrying(
            request.instructions,
            instruction,
            framing,
            context.is_some_and(|block| !block.pieces.is_empty()),
        ),
        effort_refused,
    })
}

/// The checks of an answer's `text`, judged by the `material` it was given,
/// the selection included: a reply that's blank once cleaned is no better
/// than none, nor is one that is no text at all (`reply_check`).
pub fn checked(
    text: String,
    material: &reply_check::Material<'_>,
) -> Result<String, FailureReason> {
    let Some(text) = non_blank_post_processed_text(text) else {
        return Err(FailureReason::EmptyReply);
    };
    reply_check::check(&text, material).map_err(|why| {
        warn!("Post-processing answered with no text ({why:?}); keeping the transcript.");
        FailureReason::ImplausibleReply
    })
}

/// What a model answered to a request, before the checks of the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answered {
    /// The answer's text, cleaned of what no text holds.
    pub text: String,
    /// The request that produced it, as it went out.
    pub request: SentRequest,
    /// The model refused the effort asked for.
    pub effort_refused: bool,
}

/// Asks `model` for `request`: with the schema where it takes one, and as
/// one message otherwise or when that failed for a reason the message may
/// not meet. No time limit and no check of the answer: those are [`run`]'s.
/// `Ok(None)`: there was no speech and no instruction, and nobody was
/// asked.
pub async fn ask<M: Model>(
    request: &Request<'_>,
    model: &M,
) -> Result<Option<Answered>, FailureReason> {
    // DanyWhere: with a spoken instruction an empty dictation still has
    // work to do: the instruction alone (F5 i).
    let spoken_instruction = prompt_frame::spoken_instruction_text(request.instruction);
    if is_blank_transcription(request.text) && spoken_instruction.is_none() {
        debug!("Post-processing skipped because the transcription is empty");
        return Ok(None);
    }
    asked(request, spoken_instruction, model).await.map(Some)
}

/// [`ask`] for a request that has work to do.
async fn asked<M: Model>(
    request: &Request<'_>,
    spoken_instruction: Option<&str>,
    model: &M,
) -> Result<Answered, FailureReason> {
    let transcription = request.text;
    let context = request.context;
    // DanyWhere: without a prompt a spoken instruction works alone, from
    // the fixed frame and its block (F4 i, F5 i; review of 2026-11-26,
    // finding 2).
    if request.instructions.trim().is_empty() && spoken_instruction.is_none() {
        debug!("Post-processing skipped because no prompt with a text is active");
        return Err(FailureReason::NoPrompt);
    }
    let prompt = prompt_frame::append_known_terms(
        request.instructions,
        request.known_terms,
        request.misheard,
    );
    if spoken_instruction.is_some() {
        info!("Post-processing with a spoken instruction");
    }
    let provider_id = model.provider_id();
    debug!("Starting LLM post-processing with provider '{provider_id}'");
    // DanyWhere: the selected text that goes along, if any (`selected_text`).
    let selection = context.and_then(ContextBlock::request_selection);
    // DanyWhere: the collected context that goes along, if any: its
    // number and length in the log, never its text.
    let pieces: &[ContextPiece] = context.map_or(&[], |block| block.pieces.as_slice());
    if !pieces.is_empty() {
        info!(
            "Post-processing with {} piece(s) of collected context, {} characters",
            pieces.len(),
            pieces
                .iter()
                .map(|piece| piece.text.chars().count())
                .sum::<usize>()
        );
    }
    // DanyWhere: how the spoken instruction goes, the same for every
    // provider (303 a).
    let framing =
        prompt_frame::instruction_framing(&prompt, spoken_instruction, selection, transcription);
    if framing == InstructionFraming::PrecedenceAndLabel {
        info!("Post-processing with the spoken instruction's precedence before the prompts and the instruction repeated after the transcript");
    }
    // DanyWhere: which way the prompt goes (`prompt_frame`).
    if prompt_frame::uses_output_placeholder(&prompt) {
        info!("Post-processing without the fixed frame: the prompt has ${{output}}");
    } else {
        info!("Post-processing with the fixed frame");
    }
    let answer_limit = answer_limit(provider_id, transcription, spoken_instruction, context);

    if model.structured() {
        debug!("Using structured outputs for provider '{provider_id}'");
        // DanyWhere: the frame, the context block and the spoken
        // instruction (`prompt_frame`, `dictation_context`).
        let (system_prompt, user_content) = structured_request(
            &prompt,
            context.map(|c| c.system.as_str()),
            spoken_instruction,
            selection,
            pieces,
            transcription,
            framing,
        );
        // DanyWhere: the request as it goes out, for History.
        let sent = sent_request(Some(&system_prompt), &user_content, context);
        match model
            .ask_structured(
                system_prompt,
                user_content,
                prompt_frame::transcription_output_schema(),
                answer_limit,
            )
            .await
        {
            Ok(Answer {
                content: Some(content),
                effort_ignored,
                form,
            }) => {
                let text = match form {
                    AnswerForm::Text => strip_invisible_chars(&content),
                    AnswerForm::Json => text_of(&content),
                };
                debug!(
                    "Structured output post-processing succeeded for provider '{provider_id}'. Output length: {} chars",
                    text.len()
                );
                return Ok(Answered {
                    text,
                    request: sent,
                    effort_refused: effort_ignored,
                });
            }
            Ok(Answer { content: None, .. }) => {
                error!("LLM API response has no content");
                return Err(FailureReason::EmptyReply);
            }
            Err(AskError::Final(reason)) => return Err(reason),
            // DanyWhere (lead, 2026-11-26): a limit, an ended sign-in or a
            // plan that may not be used fails the request without the
            // schema too; only a schema not taken is worth one. For a model
            // of DanyWhere's own only a request its helper refused is.
            Err(AskError::Failed(reason)) if !asks_again(provider_id, &reason) => {
                warn!(
                    "Structured output failed for provider '{provider_id}' ({reason:?}). Not asking again without it."
                );
                return Err(reason);
            }
            Err(AskError::Failed(reason)) => {
                warn!(
                    "Structured output failed for provider '{provider_id}' ({reason:?}). Falling back to legacy mode."
                );
                // Fall through to legacy mode below
            }
        }
    }

    // Legacy mode: Replace ${output} variable in the prompt with the actual text
    // DanyWhere: or the frame, see `single_message_request`.
    let processed_prompt = single_message_request(
        &prompt,
        context.map(|c| c.legacy.as_str()),
        spoken_instruction,
        selection,
        pieces,
        transcription,
        framing,
    );
    debug!("Processed prompt length: {} chars", processed_prompt.len());
    // DanyWhere: the one message, for History; not the structured request
    // that failed before it.
    let sent = sent_request(None, &processed_prompt, context);
    match model.ask(processed_prompt, answer_limit).await {
        Ok(Answer {
            content: Some(content),
            effort_ignored,
            ..
        }) => {
            let content = strip_invisible_chars(strip_think_block(&content));
            debug!(
                "LLM post-processing succeeded for provider '{provider_id}'. Output length: {} chars",
                content.len()
            );
            Ok(Answered {
                text: content,
                request: sent,
                effort_refused: effort_ignored,
            })
        }
        Ok(Answer { content: None, .. }) => {
            error!("LLM API response has no content");
            Err(FailureReason::EmptyReply)
        }
        Err(AskError::Failed(reason) | AskError::Final(reason)) => {
            error!(
                "LLM post-processing failed for provider '{provider_id}' ({reason:?}). Falling back to original transcription."
            );
            Err(reason)
        }
    }
}

/// The text of an answer after the schema: its field, or the answer as it
/// is when it is no JSON or has no such field.
fn text_of(content: &str) -> String {
    let content = strip_think_block(content);
    match serde_json::from_str::<serde_json::Value>(content) {
        Ok(json) => match json.get(TRANSCRIPTION_FIELD).and_then(|t| t.as_str()) {
            Some(transcription) => strip_invisible_chars(transcription),
            None => {
                error!("Structured output response missing 'transcription' field");
                strip_invisible_chars(content)
            }
        },
        Err(e) => {
            error!("Failed to parse structured output JSON: {e}. Returning raw content.");
            strip_invisible_chars(content)
        }
    }
}

/// The prompts of `job` as the instructions a request of the same prompts
/// carries (`prompt_library::request_instructions`).
fn instructions_of(job: &Job) -> String {
    let prompts: Vec<LLMPrompt> = job
        .prompts
        .iter()
        .map(|prompt| LLMPrompt {
            id: String::new(),
            name: prompt.name.clone(),
            prompt: prompt.text.clone(),
        })
        .collect();
    prompt_library::request_instructions(&prompts.iter().collect::<Vec<_>>())
}

/// What a job resolves to before it runs: the values of [`Request`] that
/// the job carries in another form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobValues {
    instructions: String,
    misheard: Vec<WordListMatch>,
    context: Option<ContextBlock>,
}

impl JobValues {
    /// The values of `job`: its prompts as the instructions a request of
    /// the same prompts carries, and its context as the block of its parts
    /// for them.
    pub fn of(job: &Job) -> Self {
        let instructions = instructions_of(job);
        let context = job.context.as_ref().and_then(|context| {
            context.block_for(&instructions, &job.text, job.instruction.as_deref())
        });
        Self {
            instructions,
            misheard: job.misheard.iter().map(WordListMatch::from).collect(),
            context,
        }
    }

    /// The request of `job`, the job these values came of.
    pub fn request<'a>(&'a self, job: &'a Job) -> Request<'a> {
        Request {
            text: &job.text,
            instruction: job.instruction.as_deref(),
            instructions: &self.instructions,
            known_terms: &job.known_terms,
            misheard: &self.misheard,
            context: self.context.as_ref(),
            time_limit: (job.time_limit_ms > 0).then(|| Duration::from_millis(job.time_limit_ms)),
        }
    }
}

/// Post-processes `job` with `model`: [`run`] of the job's values.
pub async fn run_job<M: Model>(job: &Job, model: &M) -> Outcome {
    let values = JobValues::of(job);
    run(&values.request(job), model).await
}

/// What a model can read ahead of `job`, before its dictation has ended:
/// the fixed start of the system message that [`run_job`] sends for it to a
/// model that takes a schema. That is the frame and the job's prompts with
/// its word lists' terms; the context, the spoken instruction and the
/// dictation's possibly misheard words all come after it, so whatever the
/// job carries of them is left out. A model that keeps what it has read
/// (the helper `danywhere-llm-host`) reads this while the user still speaks,
/// and only the rest once the recording has ended.
///
/// `None` for a job without a prompt, and for a prompt with `${output}`,
/// which goes without the frame: nothing of such a request is fixed before
/// its dictation.
///
/// Two requests begin otherwise than this, and are read from where they
/// differ: one with misheard words, which go into the block of the terms
/// before it closes, and a rework of the selected text, whose frame differs
/// in one sentence (`prompt_frame::frame_text`). The app's own warm-up
/// (`model_warmup::warmup_system`) has the same two.
pub fn warm_up_system(job: &Job) -> Option<String> {
    let instructions = instructions_of(job);
    if instructions.trim().is_empty() || prompt_frame::uses_output_placeholder(&instructions) {
        return None;
    }
    let with_terms = prompt_frame::append_known_terms(&instructions, &job.known_terms, &[]);
    Some(prompt_frame::framed_instructions(&with_terms, None, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::dictation_context::{context_from_parts, PromptSelection};
    use danywhere_core::post_process_job::{JobContext, JobMisheard, JobPrompt, JobSelection};
    use danywhere_core::prompt_frame::SelectionUse;
    use danywhere_core::runtime::block_on;
    use danywhere_core::settings::LOCAL_MODEL_PROVIDER_ID;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    mod collected;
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
        /// How long it takes over each answer.
        takes: Duration,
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
                takes: Duration::ZERO,
            }
        }

        fn asked(&self) -> Vec<Asked> {
            self.asked.lock().unwrap().clone()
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

        async fn ask_structured(
            &self,
            system: String,
            user: String,
            schema: serde_json::Value,
            answer_limit: Option<u64>,
        ) -> Result<Answer, AskError> {
            assert_eq!(schema, prompt_frame::transcription_output_schema());
            self.answer(Asked::Structured {
                system,
                user,
                answer_limit,
            })
            .await
        }

        async fn ask(
            &self,
            message: String,
            answer_limit: Option<u64>,
        ) -> Result<Answer, AskError> {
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

    /// An answer after the schema, with `text` in its field.
    fn json(text: &str) -> Result<Answer, AskError> {
        Ok(Answer {
            content: Some(serde_json::json!({ TRANSCRIPTION_FIELD: text }).to_string()),
            effort_ignored: false,
            form: AnswerForm::Json,
        })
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
            known_terms: &[],
            misheard: &[],
            context: None,
            time_limit: None,
        }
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
        let (system, user) = prompt_frame::framed_request(
            CLEAN,
            None,
            None,
            None,
            SPOKEN,
            InstructionFraming::Block,
        );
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

    /// How far the tries of `request` with `model` got, as [`Logged`] tells
    /// them, and how it ended.
    fn logged(request: &Request<'_>, model: &Scripted) -> (Outcome, Option<Reached>) {
        let log = ReachLog::default();
        let outcome = block_on(run(request, &Logged { model, log: &log }));
        (outcome, log.reached())
    }

    #[test]
    fn a_request_that_gave_no_text_says_whether_it_reached_the_model() {
        // Refused, limited, an error, an empty or unusable answer: it had
        // the request.
        for answer in [
            Err(AskError::Failed(FailureReason::KeyRefused)),
            Err(AskError::Failed(FailureReason::RateLimited)),
            Err(AskError::Failed(FailureReason::Status(503))),
            nothing(),
            text("   "),
        ] {
            let model = Scripted::new("anthropic", false, vec![answer.clone()]);
            let (outcome, reached) = logged(&dictation(SPOKEN), &model);
            assert!(matches!(outcome, Outcome::Failed(_)), "{answer:?}");
            assert_eq!(reached, Some(Reached::Yes), "{answer:?}");
        }
        // A connection that broke may have; one never made didn't.
        let model = Scripted::new(
            "anthropic",
            false,
            vec![Err(AskError::Failed(FailureReason::other(
                "HTTP request failed: connection reset by peer",
            )))],
        );
        assert_eq!(logged(&dictation(SPOKEN), &model).1, Some(Reached::Maybe));
        let model = Scripted::new(
            "anthropic",
            false,
            vec![Err(AskError::Failed(FailureReason::Unreachable))],
        );
        assert_eq!(logged(&dictation(SPOKEN), &model).1, Some(Reached::No));
        // Nothing to ask: nobody was.
        let model = Scripted::new("anthropic", false, vec![]);
        let none = Request {
            instructions: "",
            ..dictation(SPOKEN)
        };
        assert_eq!(logged(&none, &model).1, None);
    }

    #[test]
    fn a_first_try_that_reached_the_model_counts_when_the_second_does_not() {
        // The schema refused with 400, the one message without a
        // connection: the dictation had gone with the first.
        let model = Scripted::new(
            "custom",
            true,
            vec![
                Err(AskError::Failed(FailureReason::Status(400))),
                Err(AskError::Failed(FailureReason::Unreachable)),
            ],
        );
        let (outcome, reached) = logged(&dictation(SPOKEN), &model);
        assert_eq!(outcome, Outcome::Failed(FailureReason::Unreachable));
        assert_eq!(reached, Some(Reached::Yes));
        // A first try that failed and a second that gave the text.
        let model = Scripted::new(
            "custom",
            true,
            vec![
                Err(AskError::Failed(FailureReason::Status(400))),
                text(WRITTEN),
            ],
        );
        let (outcome, reached) = logged(&dictation(SPOKEN), &model);
        assert!(matches!(outcome, Outcome::Done(_)), "{outcome:?}");
        assert_eq!(reached, Some(Reached::Yes));
    }

    #[test]
    fn a_request_under_way_when_the_time_ran_out_may_have_reached_the_model() {
        let mut model = Scripted::new("anthropic", false, vec![text(WRITTEN)]);
        model.takes = Duration::from_millis(500);
        let request = Request {
            time_limit: Some(Duration::from_millis(20)),
            ..dictation(SPOKEN)
        };
        let (outcome, reached) = logged(&request, &model);
        assert!(matches!(outcome, Outcome::TimedOut(_)), "{outcome:?}");
        assert_eq!(reached, Some(Reached::Maybe));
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

    /// What Sharplight's OpenAI endpoints answer to a model that can't run
    /// (its error answers' form, as `context_length_exceeded`'s).
    const LOCAL_500_MEMORY: &str = r#"API request failed with status 500 Internal Server Error: {"error":{"message":"Insufficient Memory","type":"server_error","param":null,"code":null}}"#;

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
                LOCAL_500_MEMORY,
                FailureReason::Other("Insufficient Memory".to_string()),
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
            FailureReason::TooLongForLocalModel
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
            FailureReason::NotSetUp
            | FailureReason::NoProvider
            | FailureReason::NoModel
            | FailureReason::NoPrompt
            | FailureReason::NoApiKey
            | FailureReason::NoSignIn
            | FailureReason::KeyRefused
            | FailureReason::ModelNotFound
            | FailureReason::Unreachable
            | FailureReason::Timeout
            | FailureReason::EmptyReply
            | FailureReason::Truncated
            | FailureReason::ImplausibleReply
            | FailureReason::Unavailable
            | FailureReason::LocalModelMissing
            | FailureReason::ServerDidNotPostProcess
            | FailureReason::ProfileGone
            | FailureReason::Other(_)
            | FailureReason::Unknown => (true, false),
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
        for instructions in ["", "  \n"] {
            let model = Scripted::new("openai", true, Vec::new());
            let request = Request {
                instructions,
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
    fn the_known_terms_and_the_misheard_words_follow_the_instructions() {
        let terms = ["DanyWhere".to_string(), "Sharplight".to_string()];
        let misheard = [WordListMatch {
            heard: "dany wer".to_string(),
            term: "DanyWhere".to_string(),
        }];
        let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
        let request = Request {
            known_terms: &terms,
            misheard: &misheard,
            ..dictation(SPOKEN)
        };
        let done = done(block_on(run(&request, &model)));
        let (system, _) = structured(&model.asked(), 0);
        let with_terms = prompt_frame::append_known_terms(CLEAN, &terms, &misheard);
        assert!(with_terms.contains("Sharplight"), "{with_terms}");
        assert!(
            with_terms.contains("\"dany wer\" (DanyWhere?)"),
            "{with_terms}"
        );
        assert_eq!(
            system,
            prompt_frame::framed_request(
                &with_terms,
                None,
                None,
                None,
                SPOKEN,
                InstructionFraming::Block
            )
            .0
        );
        // History's prompt is the prompts' instructions, without the terms.
        assert_eq!(done.prompt, CLEAN);
    }

    fn selected(used: SelectionUse) -> PromptSelection {
        PromptSelection {
            text: "der markierte Satz".to_string(),
            used,
            truncated: false,
        }
    }

    #[test]
    fn the_context_and_the_selection_go_along_in_both_forms_of_the_request() {
        let earlier = ["Gestern war es kalt.".to_string()];
        let mut block =
            context_from_parts(&earlier, &[], Some(&selected(SelectionUse::Context)), CLEAN)
                .expect("a block");
        block.entry_ids = vec![7, 8];
        let request = Request {
            context: Some(&block),
            ..dictation(SPOKEN)
        };
        let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
        let done_structured = done(block_on(run(&request, &model)));
        let (system, user) = structured(&model.asked(), 0);
        assert!(system.contains("Gestern war es kalt."), "{system}");
        assert!(user.contains("der markierte Satz"), "{user}");
        assert_eq!(done_structured.request.context_entry_ids, vec![7, 8]);

        let model = Scripted::new("anthropic", false, vec![text(WRITTEN)]);
        let done_single = done(block_on(run(&request, &model)));
        let message = single(&model.asked(), 0);
        assert!(message.contains("Gestern war es kalt."), "{message}");
        assert!(message.contains("der markierte Satz"), "{message}");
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
                        serde_json::json!({ TRANSCRIPTION_FIELD: WRITTEN }).to_string()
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
            known_terms: vec!["DanyWhere".to_string()],
            misheard: vec![JobMisheard {
                heard: "dany wer".to_string(),
                term: "DanyWhere".to_string(),
            }],
            context: Some(JobContext {
                earlier: vec!["Gestern war es kalt.".to_string()],
                word_replacements: Vec::new(),
                selection: Some(JobSelection {
                    text: "der markierte Satz".to_string(),
                    used: SelectionUse::Context,
                }),
                pieces: Vec::new(),
            }),
            effort: None,
            openrouter_way: None,
            time_limit_ms: 0,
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
        let instructions =
            prompt_library::request_instructions(&prompts.iter().collect::<Vec<_>>());
        let block = context_from_parts(
            &["Gestern war es kalt.".to_string()],
            &[],
            Some(&selected(SelectionUse::Context)),
            &instructions,
        );
        let misheard = [WordListMatch {
            heard: "dany wer".to_string(),
            term: "DanyWhere".to_string(),
        }];
        let by_hand = Request {
            text: SPOKEN,
            instruction: Some("mach es förmlich"),
            instructions: &instructions,
            known_terms: &job.known_terms,
            misheard: &misheard,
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
            "Formal",
            "DanyWhere",
            "\"dany wer\" (DanyWhere?)",
            "Gestern war es kalt.",
            "mach es förmlich",
        ] {
            assert!(system.contains(part), "{part} is missing in: {system}");
        }
        assert!(user.contains("der markierte Satz"), "{user}");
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
            misheard: Vec::new(),
            context: None,
            ..job.clone()
        }
    }

    // DanyWhere: a spoken instruction goes the same way to every provider
    // (303 a; user, 2026-12-12: "dass das, was wir getestet haben, dann über
    // jeden Weg auch zur Verfügung steht"). Every provider of the factory's
    // list, the ones the list doesn't hold (a Sharplight server's chat
    // models, as `sharplight_post_process.rs` names them) and one that no
    // list knows yet, with a schema and as one message: each request carries
    // the precedence after the frame, before the prompts, and the
    // instruction again after the transcript. A provider added later is in
    // the factory's list, and so in this test.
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
    fn every_provider_gets_the_spoken_instruction_s_precedence_and_its_repetition() {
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
        let label = format!("{} {said}", prompt_frame::SPOKEN_INSTRUCTION_LABEL);
        let first = format!(
            "{}\n\n{}\n\nInstructions:\n{CLEAN}",
            prompt_frame::FRAME_TEXT,
            prompt_frame::SPOKEN_PRECEDENCE_TEXT
        );
        let block = format!("<spoken_instruction>\n{said}\n</spoken_instruction>");
        for id in providers {
            // The scripted model names its provider for the whole test run.
            let id: &'static str = Box::leak(id.into_boxed_str());
            let model = Scripted::new(id, true, vec![json(WRITTEN)]);
            let done = done(block_on(run(&request, &model)));
            let (system, user) = structured(&model.asked(), 0);
            assert!(system.starts_with(&first), "{id}: {system}");
            assert!(system.ends_with(&block), "{id}: {system}");
            assert!(
                !system.contains(prompt_frame::SPOKEN_INSTRUCTION_TEXT),
                "{id}: {system}"
            );
            assert_eq!(
                user,
                format!("<transcript>\n{SPOKEN}\n</transcript>\n\n{label}"),
                "{id}"
            );
            // History's prompt has the block that went out.
            assert_eq!(done.prompt, format!("{CLEAN}\n\n{block}"), "{id}");
            // As one message, the same.
            let model = Scripted::new(id, false, vec![text(WRITTEN)]);
            block_on(run(&request, &model));
            let message = single(&model.asked(), 0);
            assert_eq!(message, format!("{system}\n\n{user}"), "{id}");
        }
    }

    // A helper keeps what it has read only as far as the next request
    // begins with the same words: a start that differs by one character
    // reads the whole prompt again after the recording.
    #[test]
    fn the_warm_up_is_word_for_word_what_the_job_s_system_message_begins_with() {
        // Two prompts and a term; after the recording a text and a context
        // besides. A spoken instruction puts its precedence before the
        // prompts: see the next test.
        let asked = Job {
            misheard: Vec::new(),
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
        // The frame, both prompts by their names and the term are in it …
        for part in [
            prompt_frame::FRAME_TEXT,
            CLEAN,
            "Write formally.",
            "name=\"Formal\"",
            "DanyWhere",
        ] {
            assert!(start.contains(part), "{part} is missing in: {start}");
        }
        // … and nothing of the one dictation, whatever the job carries.
        assert_eq!(warm_up_system(&asked).as_deref(), Some(start.as_str()));
        for part in [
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
        assert_eq!(
            start,
            prompt_frame::framed_instructions(CLEAN, None, None),
            "the frame and the one prompt, nothing else"
        );
        // Without terms the misheard words go nowhere, so they change nothing.
        assert!(!asked.misheard.is_empty());
        for provider in [LOCAL_MODEL_PROVIDER_ID, "openai"] {
            let system = system_of(&asked, provider);
            assert!(system.starts_with(&start), "{provider}: {system}");
        }
    }

    // DanyWhere: the precedence of a spoken instruction stands before the
    // prompts, where it was measured to win (303 a). A dictation with one
    // follows the warm-up up to the frame's end, and the model reads its
    // prompts again after the recording; one without, word for word.
    #[test]
    fn a_spoken_instruction_s_request_follows_the_warm_up_up_to_the_frame() {
        let asked = Job {
            misheard: Vec::new(),
            ..job()
        };
        assert!(asked.instruction.is_some());
        let start = warm_up_system(&before_its_dictation(&asked)).expect("a start to read");
        for provider in [LOCAL_MODEL_PROVIDER_ID, "sharplight", "openai"] {
            let system = system_of(&asked, provider);
            assert!(
                system.starts_with(&format!(
                    "{}\n\n{}\n\n",
                    prompt_frame::FRAME_TEXT,
                    prompt_frame::SPOKEN_PRECEDENCE_TEXT
                )),
                "{provider}: {system}"
            );
            assert!(start.starts_with(prompt_frame::FRAME_TEXT), "{start}");
            assert!(!system.starts_with(&start), "{provider}: {system}");
        }
    }

    // The misheard words of a dictation are known only after it: they go
    // into the block of the terms, before its end. The request then follows
    // the warm-up up to the last term, and the model reads on from there.
    #[test]
    fn the_misheard_words_of_a_dictation_come_where_the_warm_up_s_terms_end() {
        let asked = Job {
            instruction: None,
            ..job()
        };
        assert!(!asked.misheard.is_empty() && !asked.known_terms.is_empty());
        let start = warm_up_system(&before_its_dictation(&asked)).expect("a start to read");
        let up_to_the_terms = start
            .strip_suffix("</known_terms>")
            .expect("the start ends with the terms");
        let system = system_of(&asked, LOCAL_MODEL_PROVIDER_ID);
        assert!(system.starts_with(up_to_the_terms), "{system}");
        assert!(!system.starts_with(&start), "{system}");
        assert!(
            up_to_the_terms.ends_with("DanyWhere\n"),
            "{up_to_the_terms}"
        );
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
}

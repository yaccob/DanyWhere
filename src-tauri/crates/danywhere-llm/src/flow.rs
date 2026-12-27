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
use danywhere_core::dictation_context::{self, prompt_with_context, ContextBlock};
use danywhere_core::failed_request::Reached;
use danywhere_core::history_versions::SentRequest;
use danywhere_core::known_terms_choice;
use danywhere_core::llm_request;
use danywhere_core::llm_timeouts::{self, RequestSize};
use danywhere_core::post_process_failure::FailureReason;
use danywhere_core::post_process_job::Job;
use danywhere_core::prompt_frame::{self, TRANSCRIPTION_FIELD};
use danywhere_core::prompt_library;
use danywhere_core::reply_check::{self, strip_think_block};
use danywhere_core::settings::{LLMPrompt, LOCAL_MODEL_PROVIDER_ID};
use log::{debug, error, info, warn};

mod logged;
mod memory_retry;
mod name_check;
mod noted;
pub use logged::{reached_by, Logged};
pub use memory_retry::MEMORY_PAUSE;
pub use noted::{Noted, SentLog};

/// What an answer's text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerForm {
    /// JSON after the schema of the request: the list `parts`
    /// (`llm_request::answer_schema`), or for a prompt with `${output}` the
    /// text in its field (`prompt_frame::transcription_output_schema`).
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

    /// An answer came that can't be used without losing text
    /// (`llm_request::read_answer`), or that is no text at all
    /// (`reply_check`, [`checked`]): the post-processing fails, and
    /// whoever runs it may keep `answer` for History ([`Logged`]).
    fn answer_unusable(&self, _answer: &str) {}

    /// The request is to carry every term of the word lists, not only
    /// those near its text ([`terms_for`]): only for a measurement that
    /// compares the two (`danywhere-llm`'s example `known_terms_rule`,
    /// `--terms all`).
    fn every_term(&self) -> bool {
        false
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
    /// A prompt with `${output}` goes as this text, in its own form; any
    /// other request carries [`Request::prompts`].
    pub instructions: &'a str,
    /// The same prompts' texts, one each, in the profile's order: a
    /// section each in the request (`llm_request`).
    pub prompts: &'a [String],
    /// This computer's id in the request (`llm_request::id_of`).
    pub id: &'a str,
    /// The word lists' terms in effect.
    pub known_terms: &'a [String],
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
    llm_request::without_invisible(s)
}

/// Build a system prompt from the user's prompt template.
/// Removes `${output}` placeholder since the transcription is sent as the user message.
fn build_system_prompt(prompt_template: &str) -> String {
    prompt_template.replace("${output}", "").trim().to_string()
}

/// DanyWhere: the system prompt and the user's message of a request whose
/// prompt has `${output}` (`prompt_frame::uses_output_placeholder`), for a
/// provider with structured output: the request as it was before the fixed
/// form, which such a prompt brings along itself. A spoken instruction ends
/// the system prompt in its block, after the context. Neither the
/// transcript nor the context can fake a spoken instruction. The collected
/// context `pieces`, if
/// any, follows the transcript in its tags, and its explanation the
/// context (`collected_context`).
pub fn structured_request(
    prompt: &str,
    context: Option<&str>,
    spoken_instruction: Option<&str>,
    pieces: &[ContextPiece],
    transcription: &str,
) -> (String, String) {
    let context = context.map(prompt_frame::defuse_spoken_instruction);
    let context = collected_context::context_with_explanation(context.as_deref(), pieces);
    (
        prompt_frame::with_spoken_instruction_carrying(
            &build_system_prompt(&prompt_with_context(prompt, context.as_deref())),
            spoken_instruction,
            !pieces.is_empty(),
        ),
        transcript_with_pieces(pieces, transcription),
    )
}

/// DanyWhere: for a prompt with `${output}`, the transcript as material,
/// and the collected context in its tags after it (`collected_context`);
/// with pieces, the transcript can't open or close theirs.
fn transcript_with_pieces(pieces: &[ContextPiece], transcription: &str) -> String {
    let part = prompt_frame::defuse_material(transcription);
    if pieces.is_empty() {
        return part;
    }
    collected_context::with_pieces_after(collected_context::defuse_pieces_tags(&part), pieces)
}

/// DanyWhere: the one message of a request whose prompt has `${output}`,
/// for a provider without structured output: the transcript in its place,
/// as before the fixed form. The context block goes after the filled-in
/// prompt, so a context text can never be taken for the placeholder. A
/// spoken instruction is the last of the instructions, at the end. Neither
/// the transcript nor the context can fake a spoken instruction. The
/// pieces follow the transcript in place of `${output}`, and their
/// explanation the context.
pub fn single_message_request(
    prompt: &str,
    context: Option<&str>,
    spoken_instruction: Option<&str>,
    pieces: &[ContextPiece],
    transcription: &str,
) -> String {
    let context = context.map(prompt_frame::defuse_spoken_instruction);
    let context = collected_context::context_with_explanation(context.as_deref(), pieces);
    prompt_frame::with_spoken_instruction_carrying(
        &prompt_with_context(
            &prompt.replace(
                prompt_frame::OUTPUT_PLACEHOLDER,
                &transcript_with_pieces(pieces, transcription),
            ),
            context.as_deref(),
        ),
        spoken_instruction,
        !pieces.is_empty(),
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
/// (`post_process_place::asks_own_model`; user, 2026-12-12, 312 a), the
/// helper's within its context. Other providers get none from here: where
/// one needs a limit named, the client finds it (`answer_limits`).
pub fn answer_limit(
    provider_id: &str,
    transcription: &str,
    spoken_instruction: Option<&str>,
    context: Option<&ContextBlock>,
) -> Option<u64> {
    danywhere_core::post_process_place::asks_own_model(provider_id).then(|| {
        let size = RequestSize::of_dictation(transcription, spoken_instruction, context);
        if provider_id == LOCAL_MODEL_PROVIDER_ID {
            llm_timeouts::local_answer_limit(size)
        } else {
            llm_timeouts::server_answer_limit(size)
        }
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
/// long for the model on this computer (2026-12-06), an answer cut off at
/// the model's limit, which would cut the second one off too, after as long
/// a wait.
pub fn ends_without_fallback(reason: &FailureReason) -> bool {
    matches!(
        reason,
        FailureReason::TooLongForLocalModel
            | FailureReason::Truncated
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
/// for `reason` is asked again as one message. The one place that decides
/// it, for every provider, a server's chat model and a model of
/// DanyWhere's own, wherever a post-processing runs.
///
/// Only an answer can say that the request's form was the trouble, so only
/// a failure after an answer is asked again ([`FailureReason::reached`]
/// says [`Reached::Yes`]): a provider is, unless the reason is one the one
/// message would meet as well ([`ends_without_fallback`]). Where nobody
/// answered, the one message would wait as long again for the same: no
/// connection (refused, an unknown host, TLS), its time-out, a raw error
/// such as an answer that broke off halfway (the provider had taken the
/// request in its form, and the connection, not the form, failed), or a
/// setup that lacks a part. The request's own time limit and a cancel end
/// the asking from outside ([`run`], the caller dropping it), so they never
/// get here.
///
/// A model of DanyWhere's own (`LOCAL_MODEL_PROVIDER_ID`, in the app and
/// in danywhere-server) is only asked again when the schema can be the
/// cause: its helper refused the request with 400 or 422, for another
/// reason than its length (that one is
/// [`FailureReason::TooLongForLocalModel`]). Anything else (a helper that
/// didn't start, a file that goes, no connection, a 5xx, a timeout) would
/// start the helper again or wait as long again for the same failure.
pub fn asks_again(provider_id: &str, reason: &FailureReason) -> bool {
    if provider_id == LOCAL_MODEL_PROVIDER_ID {
        return matches!(reason, FailureReason::Status(400 | 422));
    }
    reason.reached() == Reached::Yes && !ends_without_fallback(reason)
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
        prompt,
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
        alone: reply_check::stands_alone(request.text, instruction, context),
        context,
    };
    let answer = text.clone();
    let text = match checked(text, &material) {
        Ok(text) => text,
        Err(reason) => {
            // DanyWhere: an answer that is no text is kept for History as
            // one whose list didn't fit (`Model::answer_unusable`).
            if reason == FailureReason::ImplausibleReply {
                model.answer_unusable(&answer);
            }
            return Outcome::Failed(reason);
        }
    };
    Outcome::Done(Done {
        text,
        request: sent,
        prompt,
        effort_refused,
    })
}

/// The checks of an answer's `text`, judged by the `material` it was given:
/// a reply that's blank once cleaned is no better
/// than none, nor is one that is no text at all (`reply_check`).
pub fn checked(
    text: String,
    material: &reply_check::Material<'_>,
) -> Result<String, FailureReason> {
    let Some(text) = non_blank_post_processed_text(text) else {
        return Err(FailureReason::EmptyReply);
    };
    reply_check::check(&text, material).map_err(|why| {
        // DanyWhere: the word a request asks for where an instruction
        // alone points to a text that isn't there is an empty answer.
        if why == reply_check::Implausible::NoTextWord {
            warn!("Post-processing answered that there is no text to work on");
            return FailureReason::EmptyReply;
        }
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
    /// The instructions the request carried, the spoken instruction's
    /// included, for History's step ([`Done::prompt`]).
    pub prompt: String,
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
    // DanyWhere: once more after a pause where memory was missing.
    memory_retry::once_more(|| asked(request, spoken_instruction, model))
        .await
        .map(Some)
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
    // the fixed form (F4 i, F5 i; review of 2026-11-26, finding 2).
    let no_prompt = request.instructions.trim().is_empty()
        && request
            .prompts
            .iter()
            .all(|prompt| prompt.trim().is_empty());
    if no_prompt && spoken_instruction.is_none() {
        debug!("Post-processing skipped because no prompt with a text is active");
        return Err(FailureReason::NoPrompt);
    }
    if spoken_instruction.is_some() {
        info!("Post-processing with a spoken instruction");
    }
    let provider_id = model.provider_id();
    debug!("Starting LLM post-processing with provider '{provider_id}'");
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
    let answer_limit = answer_limit(provider_id, transcription, spoken_instruction, context);
    let chosen = terms_for(request, spoken_instruction, model).await;
    let answered =
        asked_in_a_form(request, spoken_instruction, model, answer_limit, &chosen).await?;
    without_self_talk(model, request, spoken_instruction, &chosen.terms, answered)
}

/// [`asked`] in the form the request's prompt calls for, with the known
/// terms `chosen` for it.
async fn asked_in_a_form<M: Model>(
    request: &Request<'_>,
    spoken_instruction: Option<&str>,
    model: &M,
    answer_limit: Option<u64>,
    chosen: &ChosenTerms,
) -> Result<Answered, FailureReason> {
    let context = request.context;
    // DanyWhere: a prompt with `${output}` brings its own form along and
    // goes as before; every other request has the fixed form
    // (`llm_request`). A spoken instruction alone has nothing to put in
    // its place, and goes in the fixed form with the prompt without it
    // (measured 2026-12-17: in its own form a command that points to a
    // text that isn't there came back empty far less often).
    if prompt_frame::uses_output_placeholder(request.instructions) {
        if !reply_check::stands_alone(request.text, spoken_instruction, context) {
            info!("Post-processing without the fixed form: the prompt has ${{output}}");
            return asked_in_its_own_form(request, spoken_instruction, model, answer_limit, chosen)
                .await;
        }
        info!("Post-processing an instruction alone in the fixed form, the prompt without ${{output}}");
        let instructions = build_system_prompt(request.instructions);
        let prompts: Vec<String> = request
            .prompts
            .iter()
            .map(|prompt| build_system_prompt(prompt))
            .collect();
        let request = Request {
            instructions: &instructions,
            prompts: &prompts,
            ..*request
        };
        return asked_in_the_form(&request, spoken_instruction, model, answer_limit, chosen).await;
    }
    info!("Post-processing in the fixed form");
    asked_in_the_form(request, spoken_instruction, model, answer_limit, chosen).await
}

/// `answered`, unless its text holds the model's talk to itself
/// (`llm_request::self_talk`), judged by what `request` gave the model to
/// work on and the known `terms` it carried: the one check of it, for a
/// list, a text without a schema and a prompt with `${output}`, on every
/// way a request takes. Such an answer is no text, and is kept for
/// History as one whose list didn't fit.
fn without_self_talk<M: Model>(
    model: &M,
    request: &Request<'_>,
    spoken_instruction: Option<&str>,
    terms: &[String],
    answered: Answered,
) -> Result<Answered, FailureReason> {
    let parts = parts_of(request);
    let last_text = last_text_of(request);
    let material = parts
        .iter()
        .chain(last_text.iter())
        .map(|part| part.text)
        .chain([request.text])
        .chain(
            request
                .context
                .and_then(|block| block.kept_selection.as_ref())
                .and_then(|kept| kept.reworked()),
        )
        .chain(spoken_instruction);
    if llm_request::self_talk::corrects_itself(&answered.text, material, terms) {
        model.answer_unusable(&answered.text);
        warn!("Post-processing answered with the model's talk to itself in the text; keeping the text as it was");
        return Err(FailureReason::ImplausibleReply);
    }
    Ok(answered)
}

/// The parts of the text `request` carries: what was spoken and each text
/// piece, each by itself, where the dictation has text pieces
/// (`ContextBlock::text_parts`), else what was dictated as one part; none
/// for an instruction alone. The text pieces worked on last
/// (`TextPart::is_last_text`) aren't among them: [`last_text_of`].
fn parts_of<'a>(request: &Request<'a>) -> Vec<llm_request::Part<'a>> {
    let in_parts = request
        .context
        .map_or(&[][..], |block| block.text_parts.as_slice());
    if !in_parts.is_empty() {
        let in_parts: Vec<llm_request::Part<'a>> = in_parts
            .iter()
            .filter(|part| !part.is_last_text())
            .map(danywhere_core::context_collection::TextPart::for_request)
            .collect();
        // The text pieces worked on last stand for the text, which is
        // them joined: nothing else was dictated.
        if !in_parts.is_empty() || !last_text_of(request).is_empty() {
            return in_parts;
        }
    }
    (!is_blank_transcription(request.text))
        .then_some(llm_request::Part {
            kind: llm_request::PartKind::Spoken,
            text: request.text,
        })
        .into_iter()
        .collect()
}

/// The text pieces worked on last that `request` carries
/// (`TextPart::is_last_text`), for the section `last_text`.
fn last_text_of<'a>(request: &Request<'a>) -> Vec<llm_request::Part<'a>> {
    request
        .context
        .map_or(&[][..], |block| block.text_parts.as_slice())
        .iter()
        .filter(|part| part.is_last_text())
        .map(danywhere_core::context_collection::TextPart::for_request)
        .collect()
}

/// The known terms `request` carries in its section `known_terms`, on
/// every way: the word lists' terms near its text, its text pieces, the
/// disabled ones an instruction alone takes along ([`last_text_of`]), the
/// selection an old entry kept where its instruction reworks it
/// (`ContextBlock::kept_selection`), or the spoken instruction
/// (`known_terms_choice::chosen`), so that a right name that only looks
/// a little like an entry never meets that entry; and after them the names
/// of the collected context near what was heard, the spoken parts and the
/// spoken instruction (`known_terms_choice::from_context`); none, and no
/// section, where nothing is near one. The choice runs on a thread for
/// blocking work, so that a cancel or the time limit end the wait for a
/// long text and a long list at once; without a runtime it runs here.
async fn terms_for<M: Model>(
    request: &Request<'_>,
    spoken_instruction: Option<&str>,
    model: &M,
) -> ChosenTerms {
    let in_parts = parts_of(request);
    let pieces: Vec<String> = pieces_of(request)
        .into_iter()
        .map(|piece| piece.text)
        .collect();
    let heard: Vec<String> = in_parts
        .iter()
        .filter(|part| part.kind == llm_request::PartKind::Spoken)
        .map(|part| part.text.to_string())
        .chain(spoken_instruction.map(str::to_string))
        .collect();
    let every_term = model.every_term();
    let texts: Vec<String> = in_parts
        .iter()
        .chain(last_text_of(request).iter())
        .map(|part| part.text.to_string())
        .chain(
            request
                .context
                .and_then(|block| block.kept_selection.as_ref())
                .and_then(|kept| kept.reworked())
                .map(str::to_string),
        )
        .chain(spoken_instruction.map(str::to_string))
        .collect();
    let terms = request.known_terms.to_vec();
    if pieces.is_empty() && (every_term || terms.is_empty()) {
        return ChosenTerms {
            terms,
            names_from_context: false,
        };
    }
    let choose = move || {
        let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
        let mut chosen = if every_term || terms.is_empty() {
            terms
        } else {
            known_terms_choice::chosen(&terms, &texts)
        };
        let pieces: Vec<&str> = pieces.iter().map(String::as_str).collect();
        let heard: Vec<&str> = heard.iter().map(String::as_str).collect();
        let names = known_terms_choice::from_context(&pieces, &heard, &chosen);
        let names_from_context = !names.is_empty();
        chosen.extend(names);
        ChosenTerms {
            terms: chosen,
            names_from_context,
        }
    };
    match tokio::runtime::Handle::try_current() {
        Ok(runtime) => match runtime.spawn_blocking(choose).await {
            Ok(chosen) => chosen,
            // The choice ended without an answer: every term of the word
            // lists, as before there was one.
            Err(_) => ChosenTerms {
                terms: request.known_terms.to_vec(),
                names_from_context: false,
            },
        },
        Err(_) => choose(),
    }
}

/// The known terms a request carries ([`terms_for`]), and whether names of
/// the collected context are among them: then a name is written as the
/// known terms write it rather than as an earlier dictation did
/// (`llm_request::build_naming`, `dictation_context::known_terms_first`).
struct ChosenTerms {
    terms: Vec<String>,
    names_from_context: bool,
}

/// The pieces of context `request` carries: the collected ones.
fn pieces_of(request: &Request<'_>) -> Vec<ContextPiece> {
    request
        .context
        .map_or_else(Vec::new, |block| block.pieces.clone())
}

/// [`asked`] in the fixed form (`llm_request`): with the schema of the
/// list `parts` where the model takes one, else, or when that failed for a
/// reason the one message may not meet, as one message whose answer is the
/// text itself.
async fn asked_in_the_form<M: Model>(
    request: &Request<'_>,
    spoken_instruction: Option<&str>,
    model: &M,
    answer_limit: Option<u64>,
    chosen: &ChosenTerms,
) -> Result<Answered, FailureReason> {
    let context = request.context;
    let provider_id = model.provider_id();
    let ChosenTerms {
        terms,
        names_from_context,
    } = chosen;
    let in_parts = parts_of(request);
    let last_text = last_text_of(request);
    let pieces = pieces_of(request);
    let contents = llm_request::Contents {
        id: request.id,
        prompts: request.prompts,
        terms,
        replaced: context.map_or(&[], |block| block.word_replacements.as_slice()),
        earlier: context.map_or(&[], |block| block.earlier.as_slice()),
        parts: &in_parts,
        last_text: &last_text,
        pieces: &pieces,
        instruction: spoken_instruction,
    };
    // What the answer is counted and read by: the text's parts, or the
    // text worked on last.
    let parts = llm_request::answer_parts(&contents);
    let commanded = spoken_instruction.is_some();
    // DanyWhere: History's step names the prompts and the spoken
    // instruction's section as the request carried it.
    let prompt_for_history = |system: &str| match llm_request::spoken_section(system) {
        Some(section) if !request.instructions.trim().is_empty() => {
            format!("{}\n\n{section}", request.instructions.trim_end())
        }
        Some(section) => section.to_string(),
        None => request.instructions.to_string(),
    };

    if model.structured() && llm_request::takes_schema(provider_id) {
        debug!("Using structured outputs for provider '{provider_id}'");
        // DanyWhere: Apple Intelligence's schema holds one text; it is
        // asked for one, and its answer checked as one without a schema.
        let answering = if llm_request::answers_in_entries(provider_id) {
            llm_request::Answering::Entries
        } else {
            llm_request::Answering::Text
        };
        let (system_prompt, user_content) =
            llm_request::build_naming(&contents, answering, *names_from_context);
        let schema =
            llm_request::answer_schema(parts.len(), commanded, llm_request::counts_at(provider_id));
        let sent = sent_request(Some(&system_prompt), &user_content, context);
        let prompt = prompt_for_history(&system_prompt);
        match model
            .ask_structured(system_prompt, user_content, schema, answer_limit)
            .await
        {
            Ok(Answer {
                content: Some(content),
                effort_ignored,
                form,
            }) => {
                let text = match form {
                    AnswerForm::Text => {
                        Some(text_answer(model, &content, &parts, spoken_instruction)?)
                    }
                    // DanyWhere: no text may be lost: an answer whose list
                    // doesn't fit the request fails the post-processing,
                    // and the text goes in as it was (`llm_request`).
                    AnswerForm::Json => {
                        let read = llm_request::read_answer_beside(
                            &content,
                            &parts,
                            spoken_instruction,
                            llm_request::counts_at(provider_id),
                        );
                        // No list at all: whoever answered passed over the
                        // schema, as some models behind OpenRouter do, and
                        // is asked for the text itself. DanyWhere's own
                        // model writes by the schema's grammar.
                        let passed_over = read == Err(llm_request::Malformed::NoList)
                            && provider_id != LOCAL_MODEL_PROVIDER_ID;
                        if read.is_err() && !passed_over && !content.trim().is_empty() {
                            model.answer_unusable(&content);
                        }
                        match read {
                            Ok(text) => Some(strip_invisible_chars(&text)),
                            Err(_) if passed_over => {
                                warn!("Post-processing answered without the list asked for; asking for the text alone");
                                None
                            }
                            Err(llm_request::Malformed::Empty) => {
                                warn!("Post-processing answered with no entry that holds a text; keeping the text as it was");
                                return Err(FailureReason::EmptyReply);
                            }
                            Err(malformed) => {
                                warn!(
                                    "Post-processing answered with a list that doesn't fit the request ({malformed:?}); keeping the text as it was"
                                );
                                return Err(FailureReason::ImplausibleReply);
                            }
                        }
                    }
                };
                if let Some(text) = text {
                    debug!(
                        "Structured output post-processing succeeded for provider '{provider_id}'. Output length: {} chars",
                        text.len()
                    );
                    return Ok(Answered {
                        text,
                        request: sent,
                        prompt,
                        effort_refused: effort_ignored,
                    });
                }
            }
            Ok(Answer { content: None, .. }) => {
                error!("LLM API response has no content");
                return Err(FailureReason::EmptyReply);
            }
            Err(error) => fall_back_or_fail(provider_id, error)?,
        }
    }

    let (system, message) =
        llm_request::build_naming(&contents, llm_request::Answering::Text, *names_from_context);
    let prompt = prompt_for_history(&system);
    let processed_prompt = format!("{system}\n\n{message}");
    debug!("Processed prompt length: {} chars", processed_prompt.len());
    // DanyWhere: the one message, for History; not the structured request
    // that failed before it.
    let sent = sent_request(None, &processed_prompt, context);
    let asked = OneMessage {
        message: processed_prompt,
        answer_limit,
        sent,
        prompt,
    };
    ask_one_message(model, asked, &parts, spoken_instruction).await
}

/// DanyWhere: the text of an answer without a schema to a request with
/// `parts` and the spoken `instruction`, if any, where nothing
/// shows that a part was lost (`llm_request::read_text_answer_beside`); else the
/// post-processing fails and the text goes in as it was.
fn text_answer<M: Model>(
    model: &M,
    content: &str,
    parts: &[llm_request::Part<'_>],
    instruction: Option<&str>,
) -> Result<String, FailureReason> {
    match llm_request::read_text_answer_beside(content, parts, instruction) {
        Ok(text) => Ok(strip_invisible_chars(&text)),
        Err(llm_request::Malformed::Empty) => {
            warn!("Post-processing answered with no entry that holds a text; keeping the text as it was");
            Err(FailureReason::EmptyReply)
        }
        Err(malformed) => {
            model.answer_unusable(content);
            warn!(
                "Post-processing answered without every part of the text ({malformed:?}); keeping the text as it was"
            );
            Err(FailureReason::ImplausibleReply)
        }
    }
}

/// The one message a request without a schema sends, and what History
/// keeps of it.
struct OneMessage {
    message: String,
    answer_limit: Option<u64>,
    sent: SentRequest,
    prompt: String,
}

/// After a structured request that failed with `error`: `Ok` where the one
/// message is asked next ([`asks_again`]), else the failure.
fn fall_back_or_fail(provider_id: &str, error: AskError) -> Result<(), FailureReason> {
    match error {
        AskError::Final(reason) => Err(reason),
        // DanyWhere (lead, 2026-11-26): a limit, an ended sign-in or a
        // plan that may not be used fails the request without the
        // schema too; only a schema not taken is worth one. Nor is a
        // provider that didn't answer at all asked a second time. For a
        // model of DanyWhere's own only a request its helper refused is.
        AskError::Failed(reason) if !asks_again(provider_id, &reason) => {
            warn!(
                "Structured output failed for provider '{provider_id}' ({reason:?}). Not asking again without it."
            );
            Err(reason)
        }
        AskError::Failed(reason) => {
            warn!(
                "Structured output failed for provider '{provider_id}' ({reason:?}). Falling back to legacy mode."
            );
            Ok(())
        }
    }
}

/// Asks `model` the one message of `asked`, for the text of `parts`
/// (`text_answer`).
async fn ask_one_message<M: Model>(
    model: &M,
    asked: OneMessage,
    parts: &[llm_request::Part<'_>],
    instruction: Option<&str>,
) -> Result<Answered, FailureReason> {
    let OneMessage {
        message,
        answer_limit,
        sent,
        prompt,
    } = asked;
    let provider_id = model.provider_id();
    match model.ask(message, answer_limit).await {
        Ok(Answer {
            content: Some(content),
            effort_ignored,
            ..
        }) => {
            let content = text_answer(model, strip_think_block(&content), parts, instruction)?;
            debug!(
                "LLM post-processing succeeded for provider '{provider_id}'. Output length: {} chars",
                content.len()
            );
            Ok(Answered {
                text: content,
                request: sent,
                prompt,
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

/// [`asked`] for a prompt with `${output}`, which brings its own form
/// along: its request is what it was before the fixed form, with the old
/// schema of one text (`prompt_frame`).
async fn asked_in_its_own_form<M: Model>(
    request: &Request<'_>,
    spoken_instruction: Option<&str>,
    model: &M,
    answer_limit: Option<u64>,
    chosen: &ChosenTerms,
) -> Result<Answered, FailureReason> {
    // DanyWhere: the text pieces worked on last, for a spoken instruction
    // alone, go with the sentences of the fixed form's section `last_text`
    // in the transcript's place (`llm_request::last_text_in_own_form`).
    let last_text = last_text_of(request);
    let in_own_form;
    let transcription =
        if spoken_instruction.is_some() && !last_text.is_empty() && parts_of(request).is_empty() {
            in_own_form = llm_request::last_text_in_own_form(&last_text);
            in_own_form.as_str()
        } else {
            request.text
        };
    let context = request.context;
    let provider_id = model.provider_id();
    let ChosenTerms {
        terms,
        names_from_context,
    } = chosen;
    let prompt = prompt_frame::append_known_terms(request.instructions, terms);
    // The earlier dictations' sentence on names gives way to the known
    // terms where they hold a name of the collected context.
    let blocks = context.map(|block| {
        if *names_from_context {
            (
                dictation_context::known_terms_first(&block.system),
                dictation_context::known_terms_first(&block.legacy),
            )
        } else {
            (block.system.clone(), block.legacy.clone())
        }
    });
    let pieces: &[ContextPiece] = context.map_or(&[], |block| block.pieces.as_slice());
    let for_history = prompt_frame::with_spoken_instruction_carrying(
        request.instructions,
        spoken_instruction,
        !pieces.is_empty(),
    );

    if model.structured() {
        debug!("Using structured outputs for provider '{provider_id}'");
        let (system_prompt, user_content) = structured_request(
            &prompt,
            blocks.as_ref().map(|(system, _)| system.as_str()),
            spoken_instruction,
            pieces,
            transcription,
        );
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
                return Ok(Answered {
                    text,
                    request: sent,
                    prompt: for_history,
                    effort_refused: effort_ignored,
                });
            }
            Ok(Answer { content: None, .. }) => {
                error!("LLM API response has no content");
                return Err(FailureReason::EmptyReply);
            }
            Err(error) => fall_back_or_fail(provider_id, error)?,
        }
    }

    // Legacy mode: Replace ${output} variable in the prompt with the actual text
    let processed_prompt = single_message_request(
        &prompt,
        blocks.as_ref().map(|(_, legacy)| legacy.as_str()),
        spoken_instruction,
        pieces,
        transcription,
    );
    debug!("Processed prompt length: {} chars", processed_prompt.len());
    let sent = sent_request(None, &processed_prompt, context);
    let asked = OneMessage {
        message: processed_prompt,
        answer_limit,
        sent,
        prompt: for_history,
    };
    // Its own form has the text as one part.
    ask_one_message(model, asked, &[], None).await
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
    prompts: Vec<String>,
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
            prompts: prompts_of(job),
            context,
        }
    }

    /// The request of `job`, the job these values came of.
    pub fn request<'a>(&'a self, job: &'a Job) -> Request<'a> {
        Request {
            text: &job.text,
            instruction: job.instruction.as_deref(),
            instructions: &self.instructions,
            prompts: &self.prompts,
            // A job from an app of an older build carries no id.
            id: job.request_id.as_deref().unwrap_or_default(),
            known_terms: &job.known_terms,
            context: self.context.as_ref(),
            time_limit: (job.time_limit_ms > 0).then(|| Duration::from_millis(job.time_limit_ms)),
        }
    }
}

/// The bytes of the text an answer to `job` has to hold
/// (`RequestSize::answer_bytes`); 0 for a job that checks the word lists'
/// names, whose answer is a short list.
pub fn answer_bytes(job: &Job) -> usize {
    if job.name_check.is_some() {
        return 0;
    }
    let values = JobValues::of(job);
    RequestSize::of_dictation(
        &job.text,
        job.instruction.as_deref(),
        values.context.as_ref(),
    )
    .answer_bytes
}

/// Post-processes `job` with `model`: [`run`] of the job's values; a job
/// that checks the word lists' names (`Job::name_check`) gets the check's
/// question instead, and its text is the model's answer.
pub async fn run_job<M: Model>(job: &Job, model: &M) -> Outcome {
    // DanyWhere: a job that checks the word lists' names asks the check's
    // question instead (`name_check`).
    if let Some(check) = &job.name_check {
        return name_check::run(job, check, model).await;
    }
    let values = JobValues::of(job);
    run(&values.request(job), model).await
}

/// What a model can read ahead of `job`, before its dictation has ended:
/// the fixed start of the system message that [`run_job`] sends for it to a
/// model that takes a schema. That is the frame and the job's prompts;
/// the word lists' terms near the text, the context and the spoken
/// instruction come after it, so whatever the job carries of them is left
/// out. A model that keeps what it has read
/// (the helper `danywhere-llm-host`) reads this while the user still speaks,
/// and only the rest once the recording has ended.
///
/// `None` for a job without a prompt, and for a prompt with `${output}`,
/// which goes without the frame: nothing of such a request is fixed before
/// its dictation.
///
/// A request with terms near its text or words a word list replaced begins
/// otherwise than this, and is read from where it differs: those go into
/// the section of the terms after the prompts. The app's own warm-up
/// (`model_warmup::warmup_system`) has the same.
pub fn warm_up_system(job: &Job) -> Option<String> {
    let instructions = instructions_of(job);
    if instructions.trim().is_empty() || prompt_frame::uses_output_placeholder(&instructions) {
        return None;
    }
    let prompts = prompts_of(job);
    Some(llm_request::warm_up_system(
        job.request_id.as_deref().unwrap_or_default(),
        &prompts,
    ))
}

/// The texts of `job`'s prompts, in their order.
fn prompts_of(job: &Job) -> Vec<String> {
    job.prompts
        .iter()
        .map(|prompt| prompt.text.clone())
        .collect()
}

#[cfg(test)]
mod tests;

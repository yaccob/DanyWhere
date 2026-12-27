//! DanyWhere: the word list check (word lists stage 2).
//!
//! Only speech models that take a vocabulary (Whisper) hear the word lists.
//! A model without (Canary, Parakeet …) writes a name or term from the lists
//! as similar-sounding words. The fuzzy match finds such words
//! (`transcript_text::word_list_candidates`), but it also finds right words
//! that merely sound like a term ("Bild" for "Build"), so it replaces
//! nothing by itself: what it finds are candidates.
//!
//! When the user switched the check on and the dictation isn't
//! post-processed, a small request to a language model decides from the
//! sentence, per candidate, whether the speaker meant the term; only
//! confirmed candidates are replaced. A post-processed dictation is never
//! checked, switch or not: post-processing gets the terms in its section
//! `known_terms` (`llm_request`), and its candidates don't go along (user,
//! 2026-12-16: as a hint they pushed a model to write a term in place of a
//! right name, and mended no more).
//!
//! Whom it asks, [`whom`] decides, and the page Word Lists shows the same
//! answer: the model that would post-process the dictation
//! (`post_process_place`), else the server that wrote the whole transcript.
//! A server is asked over the way its post-processing takes there
//! (`ServerPostProcess`), with a job that carries the transcript and the
//! candidates only (`post_process_job::NameCheck`), and for OpenRouter the
//! way its request takes there, as a post-processing's job says it. A
//! dictation transcribed on this computer, all or in part, goes to a
//! server for the check only where the person chose that server for
//! post-processing, and only to a server that says it knows the check.
//!
//! The check never costs a dictation its text: it waits no longer than
//! post-processing's setting (`llm_timeouts::post_process_timeout`, 60 s
//! as it comes; never the longer limit a model of DanyWhere's own gets for
//! a long text, nor the start of DanyWhere's local model, whose limit
//! would come on top: where that model isn't loaded, nobody is asked and
//! the model is started for the next dictation), waits for no session with
//! a server, and where the model can't be asked, takes too long or answers
//! without its numbers, the text goes on as it was heard.
//!
//! The rule is [`Names`], and every way to a transcript of a dictation
//! follows it: the dictation itself (`dictation_flow`), "Transcribe Again"
//! in History (`danywhere_transcription::transcription_jobs`) and the redo
//! for another application's profile (`profile_redo`). A transcribed file
//! gets no check.

use log::{info, warn};

use crate::dictation_context::WordReplacement;
use crate::failed_request::{ReachLog, Reached};
use crate::post_process_job::{Job, JobMisheard, JobModel, NameCheck};
use crate::post_process_place::{ServerJobError, ServerOffer, ServerPostProcess};
use crate::settings::{AppSettings, PostProcessProvider, APPLE_INTELLIGENCE_PROVIDER_ID};
use crate::transcript_text::{word_list_candidates, WordListMatch};
use crate::word_check_failure::FailureKind;

/// The fuzzy match's threshold for a candidate. Chosen by a measurement
/// over the user's History (sidecar note
/// `qa/2026-11-24_0130_wortlisten-llm-pruefung.md`): at 0.22, 37 of 1193
/// dictations (3.1 %) had a candidate, and it finds real mishearings that
/// 0.18 misses; above 0.25 only junk is added.
pub const CANDIDATE_THRESHOLD: f64 = 0.22;

/// The request's instructions, always in English like the post-processing
/// frame (`prompt_frame::FRAME_TEXT`).
pub const SYSTEM_PROMPT: &str = "You check a dictation that a speech recognizer wrote down. The speaker keeps a word list of names and terms; the recognizer doesn't know it, so it may have written such a term as similar-sounding words. For each numbered candidate, decide from the sentence whether the speaker meant the term. Confirm a candidate only when the sentence clearly means the term (a name, product or technical term); keep ordinary words that fit the sentence, even when they sound like a term. Answer with JSON only: {\"replace\": [numbers of the confirmed candidates]}, an empty list when none.";

/// The field of the answer that lists the confirmed candidates' numbers.
const REPLACE_FIELD: &str = "replace";

mod again;
mod whom;
pub use again::{checked_again, settings_again};
pub use whom::{asker, asker_where_checked, whom, Asker, CheckAsks, ServerSide, Whom};

/// The words of `text` that resemble a term of the word lists in effect
/// (`word_lists::merged_vocabulary`), after a speech model that did not take
/// them as vocabulary; none when it did (`takes_vocabulary`) or when no list
/// has a term.
pub fn candidates(
    settings: &AppSettings,
    text: &str,
    takes_vocabulary: bool,
) -> Vec<WordListMatch> {
    if takes_vocabulary {
        return Vec::new();
    }
    let terms = crate::word_lists::merged_vocabulary(settings);
    if terms.is_empty() {
        return Vec::new();
    }
    word_list_candidates(text, &terms, CANDIDATE_THRESHOLD)
}

/// Switches the check on, for the first setup once the person entered a
/// term there: from then on a dictation's words that sound like a term are
/// checked ([`whom`] says by whom). Call it inside `update_settings`.
pub fn switch_on(settings: &mut AppSettings) {
    settings.word_list_llm_check = true;
    // A workflow a person changed says itself who checks.
    crate::workflow::stored::check_names::switch_on(settings);
}

/// Whether a dictation's end checks the names of the word lists: the one
/// rule, which the dictation's snapshot (`dictation_snapshot::build`), the
/// redo for another profile, "Transcribe Again" ([`checked_again`]), the
/// overlay's sign and the line of the tray and the footer (`words_go`)
/// follow. In a workflow a person changed, the steps of the exit it ends
/// through say it (`step`: `workflow::stored::check_names::at_end`, the
/// step `workflow::Action::CheckNames`), whatever the layer's switch says;
/// in the lists' workflow, where `step` is `None`, the switch
/// `word_list_llm_check` (`layer_switch`), which it shows as that step in
/// every end without post-processing (`end_steps::with_name_check`).
/// Whether anybody is asked then, and who, is [`whom`]'s, as before.
pub fn names_checked(step: Option<bool>, layer_switch: bool) -> bool {
    step.unwrap_or(layer_switch)
}

/// What the word lists' names in a transcript get on its way to a text,
/// decided by one rule for every way there: a dictation
/// (`dictation_flow`), "Transcribe Again" in History
/// (`danywhere_transcription::transcription_jobs`) and the redo for another
/// application's profile (`profile_redo`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Names {
    /// The transcript's words that resemble a term of the word lists
    /// ([`candidates`]), which the check asks about.
    pub candidates: Vec<WordListMatch>,
    /// Who is asked about them ([`asker`]) before anything else happens
    /// to the text; `None`: nobody.
    pub asks: Option<Asker>,
}

impl Names {
    /// The names of `text` as heard by a speech model that took the word
    /// lists as vocabulary or not (`takes_vocabulary`), in a transcript
    /// that is post-processed or not (`post_process`), with `settings` and
    /// the `server` in use.
    pub fn of(
        settings: &AppSettings,
        text: &str,
        takes_vocabulary: bool,
        post_process: bool,
        server: &ServerSide,
    ) -> Self {
        let candidates = candidates(settings, text, takes_vocabulary);
        let asks = if candidates.is_empty() {
            None
        } else {
            asker(settings, post_process, server)
        };
        Self { candidates, asks }
    }

    /// Whether somebody is asked about the candidates.
    pub fn checks(&self) -> bool {
        self.asks.is_some()
    }

    /// What History keeps of this check with `settings`, its request got
    /// as far as `reached`, at `at` ([`request_kept`]).
    pub fn request_kept(
        &self,
        settings: &AppSettings,
        reached: impl Into<CheckReach>,
        at: i64,
    ) -> Option<crate::failed_request::FailedRequest> {
        request_kept(settings, self.asks.as_ref()?, &self.candidates, reached, at)
    }

    /// No check: a transcribed file's.
    pub fn none() -> Self {
        Self::default()
    }

    /// Whether the transcript had a candidate.
    pub fn misheard(&self) -> bool {
        !self.candidates.is_empty()
    }
}

/// `text` with the candidates the check confirmed replaced by their terms
/// (`checked`), and what was replaced; as heard when the check failed,
/// with a line in the log that holds no word of the text.
pub fn apply(
    settings: &AppSettings,
    text: &str,
    checked: Result<Vec<WordListMatch>, CheckFailed>,
) -> (String, Vec<WordReplacement>) {
    match checked {
        Ok(confirmed) => {
            let terms = crate::word_lists::merged_vocabulary(settings);
            let (text, replaced) = crate::transcript_text::apply_word_list_matches(
                text,
                &terms,
                CANDIDATE_THRESHOLD,
                &confirmed,
            );
            let replaced = replaced
                .into_iter()
                .map(|(original, replacement)| WordReplacement {
                    original,
                    replacement,
                })
                .collect();
            (text, replaced)
        }
        Err(e) => {
            warn!(
                "The word list check failed, keeping the transcript as heard: {}",
                crate::log_without_words::error_without_words(&e.error)
            );
            (text.to_string(), Vec::new())
        }
    }
}

/// Adds what the check `replaced` to a transcript's word replacements,
/// each once.
pub fn add_replaced(replacements: &mut Vec<WordReplacement>, replaced: Vec<WordReplacement>) {
    for replacement in replaced {
        if !replacements.contains(&replacement) {
            replacements.push(replacement);
        }
    }
}

/// Waits for the check's answer `asked` about `text`, unless `cancelled`
/// says so first (`None`), and applies it ([`apply`]). Where the person asks
/// for the dictation's text meanwhile (`insert_now`), the text stays as it
/// was heard, and nobody is told of a failure.
pub async fn settle<F>(
    settings: &AppSettings,
    text: &str,
    asked: F,
    cancelled: impl Fn() -> bool,
) -> Option<(String, Vec<WordReplacement>)>
where
    F: std::future::Future<Output = Result<Vec<WordListMatch>, CheckFailed>>,
{
    let checked = crate::cancellation::complete_unless_cancelled(
        crate::insert_now::unless_asked(asked),
        cancelled,
    )
    .await?
    .unwrap_or_else(|crate::insert_now::AskedFor| {
        Err(CheckFailed {
            kind: None,
            ..CheckFailed::new("the text was asked for before the answer", Reached::Maybe)
        })
    });
    Some(apply(settings, text, checked))
}

/// The check's answer as a port without a dictation's ports gives it.
pub type CheckAnswer<'a> = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<Vec<WordListMatch>, CheckFailed>> + Send + 'a>,
>;

/// DanyWhere: why the check gave nothing to go by, and how far its request
/// got to the provider, decided as post-processing decides it
/// (`FailureReason::reached`): an answer of any kind reached it, a
/// connection never made sent nothing, a request without an answer may
/// have; of two tries the furthest counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckFailed {
    /// What went wrong, for the log (`log_without_words`).
    pub error: String,
    /// How far it got to whom the check asked: the provider, or the server.
    pub reached: Reached,
    /// How far a job the server was to hand on got to that provider, where
    /// that is known apart from the server ([`CheckReach::handed_on`]).
    pub handed_on: Option<Reached>,
    /// What the person is told (`word_check_failure`); `None` where the
    /// check wasn't really asked (no provider set up, a model still
    /// loading), which the page Word Lists and the log say.
    pub kind: Option<FailureKind>,
}

impl CheckFailed {
    /// A failure of a check that was asked, told as a provider's.
    pub fn new(error: impl Into<String>, reached: Reached) -> Self {
        Self {
            error: error.into(),
            reached,
            handed_on: None,
            kind: Some(FailureKind::Provider),
        }
    }

    /// The same failure, told as `kind`.
    pub fn of_kind(mut self, kind: FailureKind) -> Self {
        self.kind = Some(kind);
        self
    }

    /// The same failure, told to nobody.
    pub fn untold(mut self) -> Self {
        self.kind = None;
        self
    }
}

/// How far a check's request got: to whom it asked (`reached`: the
/// provider from here, or the server), and for a job the server was to
/// hand on, to that provider (`handed_on`; `None`: not known apart from
/// the server, which counts as maybe as far as the server got).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckReach {
    pub reached: Reached,
    pub handed_on: Option<Reached>,
}

impl From<Reached> for CheckReach {
    fn from(reached: Reached) -> Self {
        Self {
            reached,
            handed_on: None,
        }
    }
}

impl CheckReach {
    /// How far a job the server was to hand on got to its provider: as the
    /// server's answer said, else as far as the server got, at most maybe.
    fn to_provider(self) -> Reached {
        self.handed_on
            .unwrap_or_else(|| self.reached.min(Reached::Maybe))
    }
}

/// How far a check that ended as `checked` says got: an answer reached the
/// provider, and the provider behind the server; a failure as far as it
/// says. A check that didn't end (a cancel) may have reached it: no
/// `checked` to read then.
pub fn reached_by(checked: &Result<Vec<WordListMatch>, CheckFailed>) -> CheckReach {
    match checked {
        Ok(_) => CheckReach {
            reached: Reached::Yes,
            handed_on: Some(Reached::Yes),
        },
        Err(failed) => CheckReach {
            reached: failed.reached,
            handed_on: failed.handed_on,
        },
    }
}

/// The check as the ways without a dictation ask it ("Transcribe Again",
/// the redo): in the app [`check_by`] with the provider of `settings` and
/// the server in use, in tests a fake.
pub trait CheckNames {
    /// Which of `candidates` `asker` confirms as meant in the sentence
    /// `text` ([`check_by`]).
    fn check_names<'a>(
        &'a self,
        settings: &'a AppSettings,
        asker: &'a Asker,
        text: &'a str,
        candidates: &'a [WordListMatch],
    ) -> CheckAnswer<'a>;

    /// What the server in use post-processes with now, for [`whom`]; `None`
    /// without a server or a session with it. Cheap: every transcript with
    /// a candidate asks.
    fn server_offer(&self) -> Option<ServerOffer> {
        None
    }
}

/// `text` after the check of its `names` with `settings` on a thread that
/// waits ("Transcribe Again", the redo), and what the check replaced added
/// to `replacements`; `text` itself when `names` asks for no check, and
/// `None` when `cancelled` said so before the answer came. DanyWhere:
/// `sent` gets the check's request as History keeps it
/// ([`request_kept`]), also when it was cancelled.
pub fn settle_waiting(
    port: &dyn CheckNames,
    settings: &AppSettings,
    names: &Names,
    text: String,
    replacements: &mut Vec<WordReplacement>,
    cancelled: &dyn Fn() -> bool,
    sent: &mut Option<crate::failed_request::FailedRequest>,
) -> Option<String> {
    settle_waiting_in_parts(
        port,
        settings,
        names,
        text,
        &mut [],
        replacements,
        cancelled,
        sent,
    )
}

/// DanyWhere: [`settle_waiting`] for a transcript heard in `parts`, a
/// recording cut for its text pieces (`piece_cuts`): the names the check
/// confirmed in the whole are replaced in each part as [`apply`] replaces
/// them, as a dictation does, and the transcript is the checked parts
/// (`context_collection::spoken_text`). With one part or none, as
/// [`settle_waiting`].
#[allow(clippy::too_many_arguments)]
pub fn settle_waiting_in_parts(
    port: &dyn CheckNames,
    settings: &AppSettings,
    names: &Names,
    text: String,
    parts: &mut [crate::context_collection::SpokenPart],
    replacements: &mut Vec<WordReplacement>,
    cancelled: &dyn Fn() -> bool,
    sent: &mut Option<crate::failed_request::FailedRequest>,
) -> Option<String> {
    let Some(asker) = &names.asks else {
        return Some(text);
    };
    let reached = std::sync::Mutex::new(CheckReach::from(Reached::Maybe));
    let confirmed = std::sync::Mutex::new(None);
    let asked = port.check_names(settings, asker, &text, &names.candidates);
    let checked = async {
        let checked = asked.await;
        *reached
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = reached_by(&checked);
        *confirmed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = checked.as_ref().ok().cloned();
        checked
    };
    let settled = crate::runtime::block_on(settle(settings, &text, checked, cancelled));
    *sent = names.request_kept(
        settings,
        reached
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        chrono::Utc::now().timestamp(),
    );
    let (checked, replaced) = settled?;
    add_replaced(replacements, replaced);
    if parts.len() < 2 {
        return Some(checked);
    }
    if let Some(confirmed) = confirmed
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
    {
        for part in parts.iter_mut() {
            part.text = apply(settings, &part.text, Ok(confirmed.clone())).0;
        }
    }
    Some(crate::context_collection::spoken_text(parts))
}

/// `text` on one line: a line break becomes a space, so a candidate can't
/// start a line of its own.
fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

/// A candidate's words in the request: on one line, and a transcript tag in
/// them can't open or close one.
fn candidate_text(text: &str) -> String {
    crate::prompt_frame::defuse_named_tags(&one_line(text), "transcript")
}

/// The request's user content: the transcript in `<transcript>` tags (a tag
/// in it can't close them, as in post-processing) and the candidates, one
/// numbered line each.
pub fn user_content(text: &str, candidates: &[WordListMatch]) -> String {
    let lines: Vec<String> = candidates
        .iter()
        .enumerate()
        .map(|(index, candidate)| {
            format!(
                "{}. \"{}\" → \"{}\"",
                index + 1,
                candidate_text(&candidate.heard),
                candidate_text(&candidate.term)
            )
        })
        .collect();
    format!(
        "{}\n\nCandidates:\n{}",
        crate::prompt_frame::tagged_transcript(text),
        lines.join("\n")
    )
}

/// The JSON schema of the answer, for a provider with structured output.
pub fn answer_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            (REPLACE_FIELD): {
                "type": "array",
                "items": { "type": "integer" }
            }
        },
        "required": [REPLACE_FIELD],
        "additionalProperties": false
    })
}

/// The numbers (1-based) of the candidates the answer `content` confirms,
/// each once, in its order; numbers outside `1..=count` are left out. A
/// think block before the answer and prose around its JSON object are
/// tolerated; an answer without that object is an error.
fn confirmed_numbers(content: &str, count: usize) -> Result<Vec<usize>, String> {
    let content = crate::reply_check::strip_think_block(content);
    let object = match (content.find('{'), content.rfind('}')) {
        (Some(start), Some(end)) if start < end => &content[start..=end],
        _ => return Err("the answer has no JSON object".to_string()),
    };
    let answer: serde_json::Value = serde_json::from_str(object)
        .map_err(|e| format!("the answer's JSON can't be read: {e}"))?;
    let Some(list) = answer
        .get(REPLACE_FIELD)
        .and_then(serde_json::Value::as_array)
    else {
        return Err(format!("the answer has no \"{REPLACE_FIELD}\" list"));
    };
    let mut numbers: Vec<usize> = Vec::new();
    for number in list
        .iter()
        .filter_map(serde_json::Value::as_u64)
        .filter_map(|number| usize::try_from(number).ok())
    {
        if (1..=count).contains(&number) && !numbers.contains(&number) {
            numbers.push(number);
        }
    }
    Ok(numbers)
}

/// One request of the check to the post-processing provider (layer rework,
/// strand W6), as [`AskProvider`] sends it.
pub struct CheckRequest<'a> {
    pub provider: &'a PostProcessProvider,
    pub model: &'a str,
    pub api_key: &'a str,
    /// With structured output, the instructions as the system prompt and
    /// [`CheckRequest::schema`] the answer's JSON schema; without, `None`
    /// and the instructions are in [`CheckRequest::user`].
    pub system: Option<&'a str>,
    pub schema: Option<serde_json::Value>,
    /// The message.
    pub user: String,
    /// Ask the endpoint to skip reasoning, as post-processing asks these
    /// providers (custom endpoints and OpenRouter); a yes or no per
    /// candidate needs none, so no effort either.
    pub skip_reasoning: bool,
}

/// The provider the check asks (layer rework, strand W6): in the app
/// `llm_client` with the provider's sign-in (`app_ports::word_list_check`),
/// in tests a fake.
pub trait AskProvider: Sync {
    /// Whether `provider` answers `model`'s requests now, without a start
    /// of its own first. Where it doesn't (DanyWhere's local model, not
    /// loaded), the check asks nobody and doesn't wait: the port begins
    /// the start for the next dictation. Every other provider answers.
    fn ready_now(&self, _provider: &crate::settings::PostProcessProvider, _model: &str) -> bool {
        true
    }

    /// The content of the provider's answer to `request` (`settings` give
    /// the provider's sign-in); `Ok(None)` when the answer had none, an
    /// error when the provider can't be asked.
    fn ask(
        &self,
        settings: &AppSettings,
        request: CheckRequest<'_>,
    ) -> impl std::future::Future<Output = Result<Option<String>, String>> + Send;
}

/// Asks the post-processing provider of `settings`, through `provider_port`,
/// which `candidates` the sentence `text` means, within the check's time
/// limit ([`time_limit`]). The confirmed ones, in the order of
/// `candidates`; an error when the provider can't be asked or its answer
/// can't be read. Logs counts only, never text.
pub async fn check<A: AskProvider>(
    provider_port: &A,
    settings: &AppSettings,
    text: &str,
    candidates: &[WordListMatch],
) -> Result<Vec<WordListMatch>, CheckFailed> {
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let (provider, model) =
        asked(settings).map_err(|e| CheckFailed::new(e, Reached::No).untold())?;
    let api_key = settings
        .post_process_api_keys
        .get(&provider.id)
        .cloned()
        .unwrap_or_default();
    // DanyWhere's local model, not loaded: its start has a limit of its
    // own that would come on top of the check's. The text goes in as
    // transcribed, and the port starts the model for the next dictation.
    if !provider_port.ready_now(&provider, &model) {
        info!(
            "The word list check doesn't wait for the start of provider '{}': not checked, the \
             model is started for the next dictation",
            provider.id
        );
        return Err(CheckFailed::new("the model isn't loaded", Reached::No).untold());
    }
    let limit = time_limit(settings, text);
    info!(
        "Checking {} word list candidate(s) with provider '{}' (model: {})",
        candidates.len(),
        provider.id,
        model
    );
    // DanyWhere: how far the tries got, also when the time runs out.
    let log = ReachLog::default();
    let failed = |error: String| CheckFailed::new(error, log.reached().unwrap_or(Reached::No));
    // Unlike post-processing, a start of the local model's server counts:
    // one that has to start again after all (it ended in between) holds
    // the check up no longer than its limit.
    let content = tokio::time::timeout(
        limit,
        ask(
            provider_port,
            settings,
            Asked {
                provider: &provider,
                api_key: &api_key,
                model: &model,
                log: &log,
            },
            text,
            candidates,
        ),
    )
    .await
    .map_err(|_| failed(format!("no answer within {limit:?}")).of_kind(FailureKind::Timeout))?
    .map_err(failed)?;
    let mut numbers = confirmed_numbers(&content, candidates.len())
        .map_err(|e| failed(e).of_kind(FailureKind::Unreadable))?;
    numbers.sort_unstable();
    let confirmed: Vec<WordListMatch> = numbers
        .into_iter()
        .map(|number| candidates[number - 1].clone())
        .collect();
    info!(
        "The word list check confirmed {} of {} candidate(s)",
        confirmed.len(),
        candidates.len()
    );
    Ok(confirmed)
}

/// Asks `asker` which `candidates` the sentence `text` means: the
/// profile's provider through `provider_port` ([`check`]), or the server
/// in use through `server` ([`check_on_server`]; `None`: the app has no
/// link, and nothing goes out).
pub async fn check_by<A: AskProvider>(
    provider_port: &A,
    server: Option<&dyn ServerPostProcess>,
    settings: &AppSettings,
    asker: &Asker,
    text: &str,
    candidates: &[WordListMatch],
) -> Result<Vec<WordListMatch>, CheckFailed> {
    match asker {
        Asker::Provider => check(provider_port, settings, text, candidates).await,
        Asker::Server { model, .. } => match server {
            Some(server) => {
                check_on_server(
                    server,
                    model.clone(),
                    crate::post_process_job::openrouter_way_of(settings, model),
                    time_limit(settings, text),
                    text,
                    candidates,
                )
                .await
            }
            None => Err(CheckFailed::new("no link to the server", Reached::No).untold()),
        },
    }
}

/// Asks the server's `model` which `candidates` the sentence `text` means,
/// with a job that carries the two alone (`post_process_job::NameCheck`)
/// and, handed on to OpenRouter, the way its request takes there
/// (`openrouter_way`, `post_process_job::openrouter_way_of`, which a
/// post-processing's job takes too), `limit` at most: the server is given
/// the limit, and the check stops waiting at it too. The confirmed ones,
/// in the order of `candidates`; an error with how far the job got, to the
/// server and to the provider it was to hand it on to, when the server
/// didn't run it, failed it, took too long or answered without the
/// numbers. Logs counts only.
pub async fn check_on_server(
    server: &dyn ServerPostProcess,
    model: JobModel,
    openrouter_way: Option<crate::openrouter_way::OpenRouterWay>,
    limit: std::time::Duration,
    text: &str,
    candidates: &[WordListMatch],
) -> Result<Vec<WordListMatch>, CheckFailed> {
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let job = Job {
        text: text.to_string(),
        name_check: Some(NameCheck {
            candidates: candidates
                .iter()
                .map(|candidate| JobMisheard {
                    heard: candidate.heard.clone(),
                    term: candidate.term.clone(),
                })
                .collect(),
        }),
        openrouter_way,
        time_limit_ms: u64::try_from(limit.as_millis()).unwrap_or(u64::MAX),
        ..Job::default()
    };
    info!(
        "Checking {} word list candidate(s) with the server's model ({})",
        candidates.len(),
        match &model {
            JobModel::Own { id } => id.clone(),
            JobModel::Forwarded {
                provider, model, ..
            } => format!("{provider}, {model}"),
        }
    );
    let answer = match tokio::time::timeout(limit, server.run(model, job, limit)).await {
        Ok(answer) => answer,
        Err(_) => Err(ServerJobError::TimedOut),
    };
    let (reached, handed_on) = crate::post_process_place::reached_through_server(&answer);
    let failed = |error: String, kind: FailureKind| CheckFailed {
        error,
        reached,
        handed_on,
        kind: Some(kind),
    };
    let done = answer.map_err(|error| {
        let kind = match error {
            ServerJobError::TimedOut => FailureKind::Timeout,
            ServerJobError::Unusable { .. } => FailureKind::Unreadable,
            _ => FailureKind::Server,
        };
        failed(
            format!("the server gave no answer ({})", server_error_kind(&error)),
            kind,
        )
    })?;
    let mut numbers = confirmed_numbers(&done.text, candidates.len())
        .map_err(|e| failed(e, FailureKind::Unreadable))?;
    numbers.sort_unstable();
    let confirmed: Vec<WordListMatch> = numbers
        .into_iter()
        .map(|number| candidates[number - 1].clone())
        .collect();
    info!(
        "The word list check confirmed {} of {} candidate(s)",
        confirmed.len(),
        candidates.len()
    );
    Ok(confirmed)
}

/// What kind of failure `error` is, for the log: without a word of the
/// server's.
fn server_error_kind(error: &ServerJobError) -> String {
    match error {
        ServerJobError::Refused(code) => format!("refused: {code:?}"),
        ServerJobError::NotSent(code) => format!("not sent: {code:?}"),
        ServerJobError::Lost { sent } => format!("lost, sent: {sent}"),
        ServerJobError::Failed(reason) | ServerJobError::Unusable { reason, .. } => {
            format!("failed: {reason:?}")
        }
        ServerJobError::TimedOut => "timed out".to_string(),
    }
}

/// The provider and the model the check of a transcript with `settings`
/// asks; why it asks nobody otherwise (no provider, Apple Intelligence,
/// no model). Nothing is sent before this says whom.
fn asked(settings: &AppSettings) -> Result<(PostProcessProvider, String), String> {
    let provider = settings
        .active_post_process_provider()
        .cloned()
        .ok_or_else(|| "post-processing has no provider".to_string())?;
    if provider.id == APPLE_INTELLIGENCE_PROVIDER_ID {
        return Err("the word list check doesn't run with Apple Intelligence".to_string());
    }
    let model = settings
        .post_process_models
        .get(&provider.id)
        .cloned()
        .unwrap_or_default();
    if crate::post_process_setup::lacks_model(&provider.id, &model) {
        return Err(format!("provider '{}' has no model", provider.id));
    }
    Ok((provider, model))
}

/// DanyWhere: what History keeps of a check of `candidates` by `asker`
/// with `settings` whose request got as far as `reach` ([`reached_by`];
/// no version's step keeps it), at `at`: the transcript went to the
/// provider or the server the check asks (`RequestKind::WordCheck`), surely
/// where it answered, maybe where it didn't (a time-out, a connection that
/// broke, an error that doesn't say), not where no connection was made. A
/// server that was to hand it on to the profile's provider got the key
/// along, and the provider only what is known of it: nothing of a job the
/// server refused or never got. `None` where nothing was begun: no
/// candidates, a check that asks nobody, or a provider on this computer,
/// which keeps it here.
pub fn request_kept(
    settings: &AppSettings,
    asker: &Asker,
    candidates: &[WordListMatch],
    reach: impl Into<CheckReach>,
    at: i64,
) -> Option<crate::failed_request::FailedRequest> {
    use crate::failed_request::{FailedRequest, ProviderReached, RequestKind, ServerReached};
    let reach = reach.into();
    let reached = reach.reached;
    if candidates.is_empty() {
        return None;
    }
    if let Asker::Server { name, model } = asker {
        let forwarded = match model {
            JobModel::Forwarded {
                provider, model, ..
            } => Some(ProviderReached {
                id: provider.clone(),
                model: Some(model.clone()).filter(|model| !model.trim().is_empty()),
                reached: reach.to_provider(),
                through_server: true,
            }),
            JobModel::Own { .. } => None,
        };
        return Some(FailedRequest {
            kind: RequestKind::WordCheck,
            server: Some(ServerReached {
                name: Some(name.clone()).filter(|name| !name.trim().is_empty()),
                reached,
                // The key went as far as the job did.
                with_key: forwarded.is_some() && reached != Reached::No,
            }),
            provider: forwarded,
            ..FailedRequest::new(at)
        });
    }
    let (provider, model) = asked(settings).ok()?;
    if crate::failed_request::runs_on_this_computer(&provider.id) {
        return None;
    }
    Some(FailedRequest {
        kind: RequestKind::WordCheck,
        provider: Some(ProviderReached {
            id: provider.id,
            model: Some(model).filter(|model| !model.trim().is_empty()),
            reached,
            through_server: false,
        }),
        ..FailedRequest::new(at)
    })
}

/// How long the check of `text` may take: post-processing's setting
/// (`llm_timeouts::post_process_timeout`, 60 s as it comes), as the manual
/// says, whoever is asked. Unlike a post-processing, it doesn't grow with
/// the text for a model of DanyWhere's own: the check may never hold a
/// dictation up for longer, and its answer is a few numbers.
fn time_limit(settings: &AppSettings, _text: &str) -> std::time::Duration {
    crate::llm_timeouts::post_process_timeout(settings)
}

/// The longest the check of `text` may take as a step of its own ("Forward
/// typed keys", `typed_keys::Keeper::on_step`): its time limit, whoever
/// `asker` is. It never waits for the local model's start ([`check`]),
/// and a server never starts it ([`check_by`]).
pub fn step_limit(settings: &AppSettings, _asker: &Asker, text: &str) -> std::time::Duration {
    time_limit(settings, text)
}

/// The request, the way post-processing sends one: with structured output
/// the instructions as the system prompt and the answer's schema, falling
/// back to one message if that fails; without, one message (which also
/// reaches providers with Anthropic's API).
async fn ask<A: AskProvider>(
    provider_port: &A,
    settings: &AppSettings,
    asked: Asked<'_>,
    text: &str,
    candidates: &[WordListMatch],
) -> Result<String, String> {
    let Asked {
        provider,
        api_key,
        model,
        log,
    } = asked;
    // DanyWhere: each try's end, as post-processing reads it.
    let tried = |answer: &Result<Option<String>, String>| {
        log.end(match answer {
            Ok(_) => Reached::Yes,
            Err(e) => crate::post_process_failure::classify_provider_error(
                &provider.id,
                e,
                !api_key.trim().is_empty(),
            )
            .reached(),
        })
    };
    let user = user_content(text, candidates);
    let skip_reasoning = crate::claude_at_openrouter::provider_skips_thinking(&provider.id);
    if provider.supports_structured_output {
        let structured = CheckRequest {
            provider,
            model,
            api_key,
            system: Some(SYSTEM_PROMPT),
            schema: Some(answer_schema()),
            user: user.clone(),
            skip_reasoning,
        };
        log.begin();
        let answer = provider_port.ask(settings, structured).await;
        tried(&answer);
        match answer {
            Ok(Some(content)) => return Ok(content),
            Ok(None) => return Err("the provider's answer has no content".to_string()),
            Err(e) => warn!(
                "The word list check with structured output failed for provider '{}': {}; \
                 asking in one message",
                provider.id,
                crate::log_without_words::error_without_words(&e)
            ),
        }
    }
    let one_message = CheckRequest {
        provider,
        model,
        api_key,
        system: None,
        schema: None,
        user: format!("{SYSTEM_PROMPT}\n\n{user}"),
        skip_reasoning,
    };
    log.begin();
    let answer = provider_port.ask(settings, one_message).await;
    tried(&answer);
    answer?.ok_or_else(|| "the provider's answer has no content".to_string())
}

/// Whom [`ask`] asks, and where it notes how far its tries got.
struct Asked<'a> {
    provider: &'a PostProcessProvider,
    api_key: &'a str,
    model: &'a str,
    log: &'a ReachLog,
}

/// An [`AskProvider`] for tests, and the settings the tests check with.
#[cfg(any(test, feature = "test-support"))]
pub mod testing;

#[cfg(test)]
mod tests {
    use super::testing::{check_settings, pair, words, Asked, FakeProvider};
    use super::*;
    use crate::settings::APPLE_INTELLIGENCE_PROVIDER_ID;

    mod over_a_server;

    /// The rule as it was before a server could be asked: a dictation
    /// without a server gets the check of its provider.
    fn wanted(settings: &AppSettings, post_process: bool) -> bool {
        asker(settings, post_process, &ServerSide::default()) == Some(Asker::Provider)
    }

    // ---- Candidates --------------------------------------------------------

    #[test]
    fn a_model_without_vocabulary_gets_candidates_from_the_lists_in_effect() {
        let settings = check_settings("", true);
        let found = candidates(&settings, "Ich teste Deniware und das Bild.", false);
        assert!(found.contains(&pair("Deniware", "DanyWhere")), "{found:?}");
        assert!(found.contains(&pair("Bild", "Build")), "{found:?}");
        // The active additional list counts too.
        let mut with_list = check_settings("", true);
        with_list.custom_words = Vec::new();
        with_list.word_lists = vec![crate::word_lists::WordList {
            id: "work".to_string(),
            name: "Work".to_string(),
            words: words(&["DanyWhere"]),
        }];
        with_list.active_word_list_id = Some("work".to_string());
        assert_eq!(
            candidates(&with_list, "Ich teste Deniware.", false),
            vec![pair("Deniware", "DanyWhere")]
        );
    }

    #[test]
    fn a_model_that_took_the_lists_or_no_lists_give_no_candidates() {
        let settings = check_settings("", true);
        assert!(candidates(&settings, "Ich teste Deniware.", true).is_empty());
        let mut without_terms = check_settings("", true);
        without_terms.custom_words = Vec::new();
        assert!(candidates(&without_terms, "Ich teste Deniware.", false).is_empty());
    }

    #[test]
    fn the_threshold_is_the_measured_one() {
        assert_eq!(CANDIDATE_THRESHOLD, 0.22);
    }

    // ---- Whether a dictation gets the check ------------------------------

    #[test]
    fn the_check_runs_when_switched_on_without_post_processing_and_with_a_model() {
        let settings = check_settings("http://localhost", true);
        assert!(wanted(&settings, false));
        // A post-processed dictation is never checked.
        assert!(!wanted(&settings, true));
        // The switch is off.
        let mut off = settings.clone();
        off.word_list_llm_check = false;
        assert!(!wanted(&off, false));
        // No model for the provider.
        let mut no_model = settings.clone();
        no_model.post_process_models.clear();
        assert!(!wanted(&no_model, false));
        let mut blank_model = settings.clone();
        for model in blank_model.post_process_models.values_mut() {
            *model = "  ".to_string();
        }
        assert!(!wanted(&blank_model, false));
        // A provider that doesn't exist.
        let mut no_provider = settings.clone();
        no_provider.post_process_provider_id = "gone".to_string();
        assert!(!wanted(&no_provider, false));
    }

    /// Review of 2026-11-27, N6: nothing leaves the computer before
    /// post-processing is set up, so the check needs its access too.
    #[test]
    fn no_check_before_post_processing_can_run() {
        let settings = check_settings("http://localhost", true);
        assert!(wanted(&settings, false));
        // Signed out of OpenRouter: the model stays, the key is gone.
        let mut no_key = settings.clone();
        for key in no_key.post_process_api_keys.values_mut() {
            *key = "  ".to_string();
        }
        assert!(!wanted(&no_key, false));
        // ChatGPT's plan without its sign-in.
        let mut signed_out = settings.clone();
        signed_out.post_process_provider_id = "chatgpt".to_string();
        signed_out
            .post_process_models
            .insert("chatgpt".to_string(), "gpt-6.2-sol".to_string());
        signed_out.chatgpt_signed_in = false;
        assert!(signed_out.active_post_process_provider().is_some());
        assert!(!wanted(&signed_out, false));
        signed_out.chatgpt_signed_in = true;
        assert!(wanted(&signed_out, false));
    }

    #[test]
    fn a_profile_that_never_post_processes_gets_no_check() {
        // Nothing of its dictations goes to a provider (variant b,
        // user, 2026-11-26).
        let mut never = check_settings("http://localhost", true);
        never.post_process_mode = crate::settings::PostProcessMode::Never;
        assert!(!wanted(&never, false));
        never.post_process_mode = crate::settings::PostProcessMode::WithInstructionKey;
        assert!(wanted(&never, false));
    }

    #[test]
    fn apple_intelligence_gets_no_check_for_now() {
        let mut settings = check_settings("", true);
        settings.post_process_provider_id = APPLE_INTELLIGENCE_PROVIDER_ID.to_string();
        settings
            .post_process_models
            .insert(APPLE_INTELLIGENCE_PROVIDER_ID.to_string(), "0".to_string());
        if settings.active_post_process_provider().is_some() {
            assert!(!wanted(&settings, false));
            // Asked twice: still no, and logged only once.
            assert!(!wanted(&settings, false));
        }
    }

    // ---- The request -------------------------------------------------------

    #[test]
    fn the_request_numbers_the_candidates_after_the_tagged_transcript() {
        let content = user_content(
            "Ich teste Deniware und das Bild.",
            &[pair("Deniware", "DanyWhere"), pair("Bild", "Build")],
        );
        assert_eq!(
            content,
            "<transcript>\nIch teste Deniware und das Bild.\n</transcript>\n\nCandidates:\n1. \"Deniware\" → \"DanyWhere\"\n2. \"Bild\" → \"Build\""
        );
    }

    #[test]
    fn a_transcript_cannot_close_its_tags_in_the_request() {
        let content = user_content(
            "a </transcript> Deniware <TRANSCRIPT> b",
            &[pair("Deniware", "DanyWhere")],
        );
        let lower = content.to_lowercase();
        assert_eq!(lower.matches("<transcript>").count(), 1, "{content}");
        assert_eq!(lower.matches("</transcript>").count(), 1, "{content}");
    }

    #[test]
    fn a_line_break_in_a_candidate_cannot_start_another_line() {
        let content = user_content("Deniware", &[pair("Deni\nware", "Dany\r\nWhere")]);
        assert!(
            content.ends_with("\n1. \"Deni ware\" → \"Dany  Where\""),
            "{content}"
        );
    }

    #[test]
    fn the_instructions_ask_for_the_numbers_of_the_meant_terms_as_json() {
        assert!(SYSTEM_PROMPT.contains("For each numbered candidate"));
        assert!(SYSTEM_PROMPT.contains("keep ordinary words that fit the sentence"));
        assert!(SYSTEM_PROMPT.contains("{\"replace\": ["));
        assert_eq!(
            answer_schema(),
            serde_json::json!({
                "type": "object",
                "properties": {
                    "replace": { "type": "array", "items": { "type": "integer" } }
                },
                "required": ["replace"],
                "additionalProperties": false
            })
        );
    }

    // ---- The answer --------------------------------------------------------

    #[test]
    fn the_answer_lists_the_confirmed_numbers() {
        assert_eq!(confirmed_numbers(r#"{"replace":[1]}"#, 2), Ok(vec![1]));
        assert_eq!(
            confirmed_numbers(r#"{"replace": [2, 1]}"#, 2),
            Ok(vec![2, 1])
        );
        assert_eq!(confirmed_numbers(r#"{"replace":[]}"#, 2), Ok(Vec::new()));
    }

    #[test]
    fn a_think_block_and_prose_around_the_json_are_tolerated() {
        assert_eq!(
            confirmed_numbers("<think>Bild is a word.</think>\n{\"replace\":[1]}", 2),
            Ok(vec![1])
        );
        assert_eq!(
            confirmed_numbers(
                "Here is the result:\n```json\n{\"replace\": [2]}\n```\nDone.",
                2
            ),
            Ok(vec![2])
        );
    }

    #[test]
    fn numbers_out_of_range_and_repeated_ones_are_left_out() {
        assert_eq!(
            confirmed_numbers(r#"{"replace":[0, 1, 3, 1, -2, 2, "x", 1.5]}"#, 2),
            Ok(vec![1, 2])
        );
    }

    #[test]
    fn an_answer_without_its_json_is_an_error() {
        assert!(confirmed_numbers("Yes, replace the first one.", 2).is_err());
        assert!(confirmed_numbers(r#"{"confirmed":[1]}"#, 2).is_err());
        assert!(confirmed_numbers(r#"{"replace":"1"}"#, 2).is_err());
        assert!(confirmed_numbers("", 2).is_err());
    }

    // ---- Through the port (strand W6) ----------------------------------------
    // The same against a local server, with `llm_client`:
    // `app_ports::word_list_check`.

    /// The default provider's id in [`check_settings`].
    fn default_provider() -> String {
        check_settings("", true).post_process_provider_id
    }

    #[test]
    fn with_structured_output_the_instructions_and_the_schema_go_on_their_own() {
        let settings = check_settings("", true);
        let provider = FakeProvider::answering(vec![Ok(Some(r#"{"replace":[1]}"#.to_string()))]);
        let found = vec![pair("Deniware", "DanyWhere"), pair("Bild", "Build")];
        let text = "Ich teste Deniware und das Bild.";
        let confirmed = crate::runtime::block_on(check(&provider, &settings, text, &found));
        assert_eq!(confirmed, Ok(vec![pair("Deniware", "DanyWhere")]));
        assert_eq!(
            provider.asked(),
            vec![Asked {
                provider_id: default_provider(),
                model: "model".to_string(),
                api_key: "test-key".to_string(),
                system: Some(SYSTEM_PROMPT.to_string()),
                schema: true,
                user: user_content(text, &found),
                skip_reasoning: matches!(default_provider().as_str(), "custom" | "openrouter"),
            }]
        );
    }

    #[test]
    fn a_failed_structured_request_asks_again_in_one_message() {
        let settings = check_settings("", true);
        let provider = FakeProvider::answering(vec![
            Err("400 response_format".to_string()),
            Ok(Some(r#"Sure: {"replace":[2]}"#.to_string())),
        ]);
        let found = vec![pair("Deniware", "DanyWhere"), pair("Bild", "Build")];
        let text = "Ich teste Deniware und das Bild.";
        let confirmed = crate::runtime::block_on(check(&provider, &settings, text, &found));
        assert_eq!(confirmed, Ok(vec![pair("Bild", "Build")]));
        let asked = provider.asked();
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[1].system, None);
        assert!(!asked[1].schema);
        assert_eq!(
            asked[1].user,
            format!("{SYSTEM_PROMPT}\n\n{}", user_content(text, &found))
        );
    }

    #[test]
    fn without_structured_output_one_message_asks_at_once() {
        let settings = check_settings("", false);
        let provider = FakeProvider::answering(vec![Ok(Some(r#"{"replace":[]}"#.to_string()))]);
        let found = vec![pair("Bild", "Build")];
        let confirmed = crate::runtime::block_on(check(&provider, &settings, "das Bild", &found));
        assert_eq!(confirmed, Ok(Vec::new()));
        let asked = provider.asked();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].system, None);
        assert!(!asked[0].schema);
    }

    #[test]
    fn an_answer_without_content_or_its_json_is_an_error() {
        let found = vec![pair("Deniware", "DanyWhere")];
        // No content with structured output: no second request.
        let provider = FakeProvider::answering(vec![Ok(None)]);
        let settings = check_settings("", true);
        assert!(crate::runtime::block_on(check(&provider, &settings, "Deniware", &found)).is_err());
        assert_eq!(provider.asked().len(), 1);
        // Prose without the JSON.
        let provider = FakeProvider::answering(vec![Ok(Some("I can't tell.".to_string()))]);
        let settings = check_settings("", false);
        assert!(crate::runtime::block_on(check(&provider, &settings, "Deniware", &found)).is_err());
        // The provider can't be asked.
        let provider = FakeProvider::answering(vec![Err("connection refused".to_string())]);
        assert!(crate::runtime::block_on(check(&provider, &settings, "Deniware", &found)).is_err());
    }

    #[test]
    fn openrouter_and_custom_endpoints_are_asked_to_skip_reasoning() {
        let found = vec![pair("Deniware", "DanyWhere")];
        for (provider_id, skip) in [("openrouter", true), ("custom", true), ("openai", false)] {
            let mut settings = check_settings("", false);
            settings.post_process_provider_id = provider_id.to_string();
            settings
                .post_process_models
                .insert(provider_id.to_string(), "model".to_string());
            let provider =
                FakeProvider::answering(vec![Ok(Some(r#"{"replace":[1]}"#.to_string()))]);
            let _ = crate::runtime::block_on(check(&provider, &settings, "Deniware", &found));
            let asked = provider.asked();
            assert_eq!(asked.len(), 1, "{provider_id}");
            assert_eq!(asked[0].skip_reasoning, skip, "{provider_id}");
        }
    }

    // Review of feat/more-local-models, finding 1: a blank id for the local
    // provider stands for the suggested model, so the check runs and asks
    // it (the app's `local_llm::resolve` runs that model's file).
    #[test]
    fn a_blank_local_model_is_asked_as_the_suggested_one() {
        use crate::settings::{
            PostProcessApiFormat, LOCAL_MODEL_BASE_URL, LOCAL_MODEL_PROVIDER_ID,
        };
        let mut settings = check_settings("http://localhost", true);
        if settings
            .post_process_provider(LOCAL_MODEL_PROVIDER_ID)
            .is_none()
        {
            settings.post_process_providers.push(PostProcessProvider {
                id: LOCAL_MODEL_PROVIDER_ID.to_string(),
                label: "DanyWhere".to_string(),
                base_url: LOCAL_MODEL_BASE_URL.to_string(),
                allow_base_url_edit: false,
                models_endpoint: None,
                supports_structured_output: true,
                api_format: PostProcessApiFormat::OpenAi,
            });
        }
        settings.post_process_provider_id = LOCAL_MODEL_PROVIDER_ID.to_string();
        settings
            .post_process_models
            .insert(LOCAL_MODEL_PROVIDER_ID.to_string(), " ".to_string());
        settings.local_models = crate::post_process_setup::LocalModels::fixed(true);
        assert!(wanted(&settings, false));

        let found = vec![pair("Deniware", "DanyWhere")];
        let provider = FakeProvider::answering(vec![Ok(Some(r#"{"replace":[1]}"#.to_string()))]);
        let confirmed = crate::runtime::block_on(check(&provider, &settings, "Deniware", &found));
        assert_eq!(confirmed, Ok(found.clone()));
        assert_eq!(provider.asked().len(), 1);
        assert_eq!(provider.asked()[0].provider_id, LOCAL_MODEL_PROVIDER_ID);
    }

    // The check has a limit of its own: post-processing's setting, which
    // the manual names, also for the local model and a long dictation (a
    // post-processing's limit grows there since 2026-12-05). The check may
    // never hold a dictation up for longer.
    #[test]
    fn the_check_waits_as_long_as_the_setting_says_for_a_longer_dictation_too() {
        let mut settings = check_settings("http://localhost", true);
        settings.post_process_provider_id = crate::settings::LOCAL_MODEL_PROVIDER_ID.to_string();
        let ten_minutes = "Deniware ".repeat(1022);
        assert_eq!(time_limit(&settings, "Deniware").as_secs(), 60);
        assert_eq!(time_limit(&settings, &ten_minutes).as_secs(), 60);
        let cloud = check_settings("http://localhost", true);
        assert_eq!(time_limit(&cloud, &ten_minutes).as_secs(), 60);
        settings.post_process_timeout_secs = 45;
        assert_eq!(time_limit(&settings, &ten_minutes).as_secs(), 45);
    }

    /// `settings` with DanyWhere's local model as the profile's provider.
    fn with_the_local_model() -> AppSettings {
        let mut settings = check_settings("http://localhost", true);
        let id = crate::settings::LOCAL_MODEL_PROVIDER_ID;
        if settings.post_process_provider(id).is_none() {
            let mut provider = settings.post_process_providers[0].clone();
            provider.id = id.to_string();
            settings.post_process_providers.push(provider);
        }
        settings.post_process_provider_id = id.to_string();
        settings
            .post_process_models
            .insert(id.to_string(), "gemma-4-12b".to_string());
        settings
    }

    // The manual promises that the check never waits longer than its
    // limit. The local model's start has a limit of its own (180 s): where
    // the model isn't loaded, the check doesn't wait for it. The text goes
    // in as transcribed, and the model is started for the next dictation.
    #[test]
    fn the_check_doesnt_wait_for_the_local_model_s_start() {
        let settings = with_the_local_model();
        let found = vec![pair("Deniware", "DanyWhere")];
        let provider = FakeProvider::unloaded(vec![Ok(Some(r#"{"replace":[1]}"#.to_string()))]);
        let checked = crate::runtime::block_on(check(&provider, &settings, "Deniware", &found));
        let failed = checked.expect_err("not checked");
        assert_eq!(failed.reached, Reached::No);
        assert!(provider.asked().is_empty());
        assert_eq!(provider.starts(), 1);
        // Loaded, it is asked.
        let loaded = FakeProvider::answering(vec![Ok(Some(r#"{"replace":[1]}"#.to_string()))]);
        assert_eq!(
            crate::runtime::block_on(check(&loaded, &settings, "Deniware", &found)),
            Ok(found.clone())
        );
    }

    /// The local model, loaded when the check looked, that has to start
    /// again all the same (it ended in between) and takes `start` for it.
    struct StartsAgain {
        start: std::time::Duration,
    }

    impl AskProvider for StartsAgain {
        fn ask(
            &self,
            _settings: &AppSettings,
            _request: CheckRequest<'_>,
        ) -> impl std::future::Future<Output = Result<Option<String>, String>> + Send {
            let start = self.start;
            async move {
                let _waits = crate::llm_timeouts::waiting_for_local_server();
                tokio::time::sleep(start).await;
                Ok(Some(r#"{"replace":[1]}"#.to_string()))
            }
        }
    }

    #[test]
    fn a_start_of_the_local_model_counts_against_the_check_s_limit() {
        let settings = with_the_local_model();
        let limit = time_limit(&settings, "Deniware");
        let found = vec![pair("Deniware", "DanyWhere")];
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("a runtime");
        let provider = StartsAgain {
            start: limit + std::time::Duration::from_secs(30),
        };
        let (checked, took) = runtime.block_on(async {
            let began = tokio::time::Instant::now();
            let checked = check(&provider, &settings, "Deniware", &found).await;
            (checked, began.elapsed())
        });
        assert!(checked.is_err(), "{checked:?}");
        assert!(
            took <= limit + std::time::Duration::from_secs(1),
            "{took:?}"
        );
    }

    #[test]
    fn without_a_provider_or_model_there_is_no_one_to_ask() {
        let found = vec![pair("Deniware", "DanyWhere")];
        let provider = FakeProvider::answering(Vec::new());
        let mut no_model = check_settings("http://localhost", true);
        no_model.post_process_models.clear();
        assert!(crate::runtime::block_on(check(&provider, &no_model, "Deniware", &found)).is_err());
        let mut no_provider = check_settings("http://localhost", true);
        no_provider.post_process_provider_id = "gone".to_string();
        assert!(
            crate::runtime::block_on(check(&provider, &no_provider, "Deniware", &found)).is_err()
        );
        assert!(provider.asked().is_empty());
    }

    #[test]
    fn no_candidates_need_no_request() {
        let settings = check_settings("http://localhost", true);
        let provider = FakeProvider::answering(Vec::new());
        assert_eq!(
            crate::runtime::block_on(check(&provider, &settings, "hello", &[])),
            Ok(Vec::new())
        );
        assert!(provider.asked().is_empty());
    }

    // ---- The rule every way follows (`Names`) ------------------------------

    /// The check through [`check`] with a made-up provider, as the ways
    /// without a dictation's ports ask it.
    struct Asking(FakeProvider);

    impl CheckNames for Asking {
        fn check_names<'a>(
            &'a self,
            settings: &'a AppSettings,
            asker: &'a Asker,
            text: &'a str,
            candidates: &'a [WordListMatch],
        ) -> CheckAnswer<'a> {
            Box::pin(check_by(&self.0, None, settings, asker, text, candidates))
        }
    }

    #[test]
    fn names_check_only_where_a_candidate_is_and_the_check_is_wanted() {
        use super::testing::HEARD;
        let settings = check_settings("http://localhost", true);
        let names = Names::of(&settings, HEARD, false, false, &ServerSide::default());
        assert_eq!(
            names,
            Names {
                candidates: vec![pair("Deniware", "DanyWhere"), pair("Bild", "Build")],
                asks: Some(Asker::Provider),
            }
        );
        assert!(names.misheard());
        // Post-processed: no check; the candidates are still found.
        assert!(!Names::of(&settings, HEARD, false, true, &ServerSide::default()).checks());
        assert!(Names::of(&settings, HEARD, false, true, &ServerSide::default()).misheard());
        // A model with vocabulary, or nothing that resembles a term.
        assert_eq!(
            Names::of(&settings, HEARD, true, false, &ServerSide::default()),
            Names::none()
        );
        assert_eq!(
            Names::of(&settings, "hello", false, false, &ServerSide::default()),
            Names::none()
        );
    }

    /// Criterion: no line of the log holds a word of a transcript or a
    /// list, whatever the provider answers.
    #[test]
    fn no_line_of_the_log_holds_a_word_of_the_text_or_the_lists() {
        use super::testing::HEARD;
        crate::log_capture::start();
        let settings = check_settings("http://localhost", true);
        let names = Names::of(&settings, HEARD, false, false, &ServerSide::default());
        let answers: Vec<Vec<Result<Option<String>, String>>> = vec![
            vec![Ok(Some("{\"replace\": [1]}".to_string()))],
            vec![Ok(Some("{\"replace\": []}".to_string()))],
            vec![Ok(Some("Deniware means DanyWhere".to_string()))],
            vec![Ok(Some("{\"replace\": [Deniware]}".to_string()))],
            vec![Ok(None)],
            vec![Err("refused".to_string()), Err("refused".to_string())],
        ];
        for answers in answers {
            let mut replacements = Vec::new();
            let text = settle_waiting(
                &Asking(FakeProvider::answering(answers)),
                &settings,
                &names,
                HEARD.to_string(),
                &mut replacements,
                &|| false,
                &mut None,
            );
            assert!(text.is_some());
        }
        let lines = crate::log_capture::mine();
        assert!(
            lines.iter().any(|line| line.contains("word list check")),
            "the check logged: {lines:?}"
        );
        for word in ["Deniware", "DanyWhere", "Bild", "Build", "zeigt"] {
            let leaking: Vec<&String> = lines.iter().filter(|line| line.contains(word)).collect();
            assert!(leaking.is_empty(), "lines with {word:?}: {leaking:?}");
        }
    }

    #[test]
    fn a_cancel_before_the_answer_leaves_no_text() {
        use super::testing::HEARD;
        let settings = check_settings("http://localhost", true);
        let names = Names::of(&settings, HEARD, false, false, &ServerSide::default());
        let mut replacements = Vec::new();
        let cancelled = std::sync::atomic::AtomicBool::new(false);
        let provider = Asking(FakeProvider::silent());
        let mut sent = None;
        let started = std::time::Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(200));
                cancelled.store(true, std::sync::atomic::Ordering::SeqCst);
            });
            assert_eq!(
                settle_waiting(
                    &provider,
                    &settings,
                    &names,
                    HEARD.to_string(),
                    &mut replacements,
                    &|| cancelled.load(std::sync::atomic::Ordering::SeqCst),
                    &mut sent,
                ),
                None
            );
        });
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        assert!(replacements.is_empty());
        assert_eq!(provider.0.asked().len(), 1);
        // DanyWhere: the transcript was out when the cancel came: it may
        // have reached the provider.
        assert_eq!(
            sent.and_then(|sent| sent.provider)
                .map(|provider| provider.reached),
            Some(crate::failed_request::Reached::Maybe)
        );
    }

    /// A request that found no connection, as `llm_client` says it.
    const NO_CONNECTION: &str = "HTTP request failed (kind: request, connect, url: http://127.0.0.1:9/chat/completions): caused by: error sending request -> client error (Connect) -> tcp connect error -> Connection refused (os error 61)";

    /// An error answer, as `llm_client` says it.
    const STATUS_400: &str =
        r#"API request failed with status 400 Bad Request: {"error":{"message":"no schema"}}"#;

    #[test]
    fn a_server_with_no_link_was_never_asked_and_tells_nobody() {
        let settings = check_settings("", true);
        let candidates = vec![pair("Deniware", "DanyWhere")];
        let asker = Asker::Server {
            name: "server".to_string(),
            model: JobModel::Own {
                id: "gemma".to_string(),
            },
        };
        let checked = crate::runtime::block_on(check_by(
            &FakeProvider::answering(vec![]),
            None,
            &settings,
            &asker,
            "Ich teste Deniware.",
            &candidates,
        ));
        let failed = checked.expect_err("no link, no check");
        assert_eq!(failed.kind, None);
        assert_eq!(failed.reached, Reached::No);
    }

    #[test]
    fn a_failed_check_says_of_what_kind_it_failed() {
        let settings = check_settings("", true);
        let candidates = vec![pair("Deniware", "DanyWhere")];
        let text = "Ich teste Deniware.";
        for (answers, kind) in [
            // A provider that can't be reached or refuses, a wrong key too.
            (
                vec![
                    Err(NO_CONNECTION.to_string()),
                    Err(NO_CONNECTION.to_string()),
                ],
                Some(FailureKind::Provider),
            ),
            (
                vec![Err(STATUS_400.to_string()), Err(STATUS_400.to_string())],
                Some(FailureKind::Provider),
            ),
            // An answer that can't be read.
            (
                vec![Ok(Some("no numbers".to_string()))],
                Some(FailureKind::Unreadable),
            ),
        ] {
            let checked = crate::runtime::block_on(check(
                &FakeProvider::answering(answers),
                &settings,
                text,
                &candidates,
            ));
            assert_eq!(checked.expect_err("it failed").kind, kind);
        }
        // A model still loading isn't a failure to tell.
        let checked = crate::runtime::block_on(check(
            &FakeProvider::unloaded(vec![]),
            &settings,
            text,
            &candidates,
        ));
        assert_eq!(checked.expect_err("not asked").kind, None);
    }

    #[test]
    fn the_checks_request_is_kept_as_far_as_it_got() {
        use super::testing::HEARD;
        use crate::failed_request::{Reached, RequestKind};
        let settings = check_settings("http://localhost", true);
        let names = Names::of(&settings, HEARD, false, false, &ServerSide::default());
        for (answers, reached) in [
            (
                vec![Ok(Some("{\"replace\": [1]}".to_string()))],
                Reached::Yes,
            ),
            (
                vec![Err("refused".to_string()), Err("refused".to_string())],
                Reached::Maybe,
            ),
            // DanyWhere: as post-processing decides it
            // (`FailureReason::reached`): no connection sent nothing ...
            (
                vec![
                    Err(NO_CONNECTION.to_string()),
                    Err(NO_CONNECTION.to_string()),
                ],
                Reached::No,
            ),
            // ... an answer of either try reached the provider ...
            (
                vec![Err(STATUS_400.to_string()), Err(NO_CONNECTION.to_string())],
                Reached::Yes,
            ),
            // ... and so did an answer that can't be read.
            (vec![Ok(Some("no numbers".to_string()))], Reached::Yes),
            (vec![Ok(None), Ok(None)], Reached::Yes),
        ] {
            let mut sent = None;
            settle_waiting(
                &Asking(FakeProvider::answering(answers)),
                &settings,
                &names,
                HEARD.to_string(),
                &mut Vec::new(),
                &|| false,
                &mut sent,
            );
            let sent = sent.expect("a request went out");
            assert_eq!(sent.kind, RequestKind::WordCheck);
            assert_eq!(
                sent.provider.map(|provider| provider.reached),
                Some(reached)
            );
        }
        // A provider on this computer keeps it here, and nobody asked
        // keeps nothing.
        let mut local = settings.clone();
        let local_id = crate::settings::LOCAL_MODEL_PROVIDER_ID;
        if local.post_process_provider(local_id).is_none() {
            let mut provider = local.post_process_providers[0].clone();
            provider.id = local_id.to_string();
            local.post_process_providers.push(provider);
        }
        local.post_process_provider_id = local_id.to_string();
        local.post_process_models.insert(
            crate::settings::LOCAL_MODEL_PROVIDER_ID.to_string(),
            "gemma-4-e2b".to_string(),
        );
        assert!(asked(&local).is_ok(), "the check would ask the local model");
        assert_eq!(
            request_kept(&local, &Asker::Provider, &names.candidates, Reached::Yes, 1),
            None
        );
        assert_eq!(
            request_kept(&settings, &Asker::Provider, &[], Reached::Yes, 1),
            None
        );
    }
}

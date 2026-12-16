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
//! post-processed, a small request to the post-processing provider decides
//! from the sentence, per candidate, whether the speaker meant the term;
//! only confirmed candidates are replaced. A post-processed dictation gets
//! its candidates as a hint in the `<known_terms>` block instead
//! (`prompt_frame`), switch or not.
//!
//! The rule is [`Names`], and every way to a transcript of a dictation
//! follows it: the dictation itself (`dictation_flow`), "Transcribe Again"
//! in History (`danywhere_transcription::transcription_jobs`) and the redo
//! for another application's profile (`profile_redo`). A transcribed file
//! gets neither the check nor the hint.

use std::sync::atomic::{AtomicBool, Ordering};

use log::{debug, info, warn};

use crate::dictation_context::WordReplacement;
use crate::failed_request::{ReachLog, Reached};
use crate::settings::{AppSettings, PostProcessProvider, APPLE_INTELLIGENCE_PROVIDER_ID};
use crate::transcript_text::{word_list_candidates, WordListMatch};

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

/// Logged once per run of the app: the check doesn't run with Apple
/// Intelligence.
static APPLE_INTELLIGENCE_LOGGED: AtomicBool = AtomicBool::new(false);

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

/// Whether a dictation with `settings` gets the check: the switch is on,
/// the dictation is not post-processed (`post_process`; post-processing
/// gets the candidates as a hint instead), its profile may post-process
/// (not "never", where nothing goes to a provider; variant b, 2026-11-26),
/// and post-processing can run: a provider, its model and its access
/// (`post_process_setup::post_process_ready`; review of 2026-11-27, N6:
/// before it is set up nothing leaves the computer). Not with Apple
/// Intelligence for now.
pub fn wanted(settings: &AppSettings, post_process: bool) -> bool {
    if !settings.word_list_llm_check || post_process || !settings.post_process_mode.allows() {
        return false;
    }
    let Some(provider) = settings.active_post_process_provider() else {
        debug!("No word list check: post-processing has no provider");
        return false;
    };
    if provider.id == APPLE_INTELLIGENCE_PROVIDER_ID {
        if !APPLE_INTELLIGENCE_LOGGED.swap(true, Ordering::Relaxed) {
            info!(
                "No word list check with Apple Intelligence for now: it is asked through its own \
                 interface, not a chat request"
            );
        }
        return false;
    }
    // A blank id for DanyWhere's own model stands for the suggested one
    // (`post_process_setup::lacks_model`).
    let model = settings
        .post_process_models
        .get(&provider.id)
        .map(String::as_str)
        .unwrap_or_default();
    if crate::post_process_setup::lacks_model(&provider.id, model) {
        debug!(
            "No word list check: provider '{}' has no model",
            provider.id
        );
        return false;
    }
    let readiness = crate::post_process_setup::post_process_ready(settings);
    if readiness != crate::post_process_setup::Readiness::Ready {
        debug!(
            "No word list check: provider '{}' is not set up ({readiness:?})",
            provider.id
        );
        return false;
    }
    true
}

/// What the word lists' names in a transcript get on its way to a text,
/// decided by one rule for every way there: a dictation
/// (`dictation_flow`), "Transcribe Again" in History
/// (`danywhere_transcription::transcription_jobs`) and the redo for another
/// application's profile (`profile_redo`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Names {
    /// The transcript's words that resemble a term of the word lists
    /// ([`candidates`]); a post-processing gets them as its hint
    /// (`ContextQuery::with_misheard`).
    pub candidates: Vec<WordListMatch>,
    /// Whether the provider is asked about them ([`wanted`]) before
    /// anything else happens to the text.
    pub checks: bool,
}

impl Names {
    /// The names of `text` as heard by a speech model that took the word
    /// lists as vocabulary or not (`takes_vocabulary`), in a transcript
    /// that is post-processed or not (`post_process`), with `settings`.
    pub fn of(
        settings: &AppSettings,
        text: &str,
        takes_vocabulary: bool,
        post_process: bool,
    ) -> Self {
        let candidates = candidates(settings, text, takes_vocabulary);
        let checks = !candidates.is_empty() && wanted(settings, post_process);
        Self { candidates, checks }
    }

    /// No check and no hint: a transcribed file's.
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
/// says so first (`None`), and applies it ([`apply`]).
pub async fn settle<F>(
    settings: &AppSettings,
    text: &str,
    asked: F,
    cancelled: impl Fn() -> bool,
) -> Option<(String, Vec<WordReplacement>)>
where
    F: std::future::Future<Output = Result<Vec<WordListMatch>, CheckFailed>>,
{
    let checked = crate::cancellation::complete_unless_cancelled(asked, cancelled).await?;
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
    pub reached: Reached,
}

impl CheckFailed {
    pub fn new(error: impl Into<String>, reached: Reached) -> Self {
        Self {
            error: error.into(),
            reached,
        }
    }
}

/// How far a check that ended as `checked` says got: an answer reached the
/// provider; a failure as far as it says. A check that didn't end (a
/// cancel) may have reached it: no `checked` to read then.
pub fn reached_by(checked: &Result<Vec<WordListMatch>, CheckFailed>) -> Reached {
    match checked {
        Ok(_) => Reached::Yes,
        Err(failed) => failed.reached,
    }
}

/// The check as the ways without a dictation ask it ("Transcribe Again",
/// the redo): in the app [`check`] with the provider of `settings`, in
/// tests a fake.
pub trait CheckNames {
    /// Which of `candidates` the post-processing provider of `settings`
    /// confirms as meant in the sentence `text` ([`check`]).
    fn check_names<'a>(
        &'a self,
        settings: &'a AppSettings,
        text: &'a str,
        candidates: &'a [WordListMatch],
    ) -> CheckAnswer<'a>;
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
    if !names.checks {
        return Some(text);
    }
    let reached = std::sync::Mutex::new(Reached::Maybe);
    let asked = port.check_names(settings, &text, &names.candidates);
    let checked = async {
        let checked = asked.await;
        *reached
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = reached_by(&checked);
        checked
    };
    let settled = crate::runtime::block_on(settle(settings, &text, checked, cancelled));
    *sent = request_kept(
        settings,
        &names.candidates,
        reached
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        chrono::Utc::now().timestamp(),
    );
    let (checked, replaced) = settled?;
    add_replaced(replacements, replaced);
    Some(checked)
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
/// which `candidates` the sentence `text` means, within post-processing's
/// time limit (`llm_timeouts::post_process_timeout`). The confirmed ones,
/// in the order of `candidates`; an error when the provider can't be asked
/// or its answer can't be read. Logs counts only, never text.
pub async fn check<A: AskProvider>(
    provider_port: &A,
    settings: &AppSettings,
    text: &str,
    candidates: &[WordListMatch],
) -> Result<Vec<WordListMatch>, CheckFailed> {
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let (provider, model) = asked(settings).map_err(|e| CheckFailed::new(e, Reached::No))?;
    let api_key = settings
        .post_process_api_keys
        .get(&provider.id)
        .cloned()
        .unwrap_or_default();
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
    // As post-processing: starting the local model's server doesn't count.
    let content = crate::llm_timeouts::within_limit_once_ready(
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
    .map_err(|_| failed(format!("no answer within {limit:?}")))?
    .map_err(failed)?;
    let mut numbers = confirmed_numbers(&content, candidates.len()).map_err(failed)?;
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

/// DanyWhere: what History keeps of a check of `candidates` with
/// `settings` whose request got as far as `reached` ([`reached_by`]; no
/// version's step keeps it), at `at`: the transcript went to the provider
/// the check asks (`RequestKind::WordCheck`), surely where it answered,
/// maybe where it didn't (a time-out, a connection that broke, an error
/// that doesn't say), not where no connection was made. `None` where
/// nothing was begun: no candidates, a check that asks nobody, or a
/// provider on this computer, which keeps it here.
pub fn request_kept(
    settings: &AppSettings,
    candidates: &[WordListMatch],
    reached: Reached,
    at: i64,
) -> Option<crate::failed_request::FailedRequest> {
    use crate::failed_request::{FailedRequest, ProviderReached, RequestKind};
    if candidates.is_empty() {
        return None;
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

/// How long the check of `text` may take: post-processing's limit, which
/// for the local model grows with the text it reads
/// (`llm_timeouts::post_process_timeout_for`); the answer is a few numbers.
fn time_limit(settings: &AppSettings, text: &str) -> std::time::Duration {
    crate::llm_timeouts::post_process_timeout_for(
        settings,
        crate::llm_timeouts::RequestSize {
            read_bytes: text.len(),
            answer_bytes: 0,
        },
    )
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
    let skip_reasoning = matches!(provider.id.as_str(), "custom" | "openrouter");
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
pub mod testing {
    use std::sync::{Mutex, PoisonError};

    use super::{AskProvider, CheckRequest};
    use crate::settings::{get_default_settings, AppSettings, PostProcessMode};
    use crate::transcript_text::WordListMatch;

    pub fn pair(heard: &str, term: &str) -> WordListMatch {
        WordListMatch {
            heard: heard.to_string(),
            term: term.to_string(),
        }
    }

    pub fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| word.to_string()).collect()
    }

    /// Settings that check with the default provider at `base_url`, with
    /// the model "model", structured output as `structured` says, the
    /// switch on and "DanyWhere" and "Build" in the global word list.
    pub fn check_settings(base_url: &str, structured: bool) -> AppSettings {
        let mut settings = get_default_settings();
        settings.word_list_llm_check = true;
        settings.custom_words = words(&["DanyWhere", "Build"]);
        let provider = settings
            .post_process_providers
            .iter_mut()
            .find(|provider| provider.id == settings.post_process_provider_id)
            .expect("the default provider exists");
        provider.base_url = base_url.to_string();
        provider.supports_structured_output = structured;
        let provider_id = provider.id.clone();
        settings
            .post_process_models
            .insert(provider_id.clone(), "model".to_string());
        settings
            .post_process_api_keys
            .insert(provider_id, "test-key".to_string());
        settings
    }

    /// What a model without vocabulary heard for "DanyWhere zeigt das
    /// Build.": "DanyWhere" as "Deniware", and the right word "Bild",
    /// which sounds like "Build". With [`check_settings`]' lists the
    /// candidates are these two, in this order.
    pub const HEARD: &str = "Deniware zeigt das Bild.";

    /// The hint a post-processing of [`HEARD`] with [`check_settings`]'
    /// lists gets, word for word as a dictation's request has it.
    pub const HEARD_HINT: &str = "Possibly misheard in this dictation:\n\"Deniware\" (DanyWhere?)\n\"Bild\" (Build?)\n</known_terms>";

    /// The provider confirms the first candidate and refuses the second.
    pub const FIRST_CONFIRMED: &str = "{\"replace\": [1]}";

    /// One case of the table every way to a transcript runs through: the
    /// dictation, "Transcribe Again" and the redo for another
    /// application's profile ([`way_cases`]).
    #[derive(Debug, Clone)]
    pub struct WayCase {
        pub name: &'static str,
        /// What the speech model wrote.
        pub heard: &'static str,
        /// The global word list.
        pub lists: &'static [&'static str],
        /// The switch for the check (`word_list_llm_check`).
        pub switch: bool,
        /// The profile's post-processing mode; only `Always`
        /// post-processes a dictation without an instruction key.
        pub mode: PostProcessMode,
        /// The speech model took the word lists as vocabulary (Whisper).
        pub takes_vocabulary: bool,
        /// The provider's one answer to the check; `None`: it fails.
        pub answer: Option<&'static str>,
        /// The transcript every way has to give.
        pub text: &'static str,
        /// Whether the provider is asked.
        pub asked: bool,
    }

    impl WayCase {
        /// Whether the transcript is post-processed.
        pub fn post_processed(&self) -> bool {
            self.mode == PostProcessMode::Always
        }

        /// The settings of the case, [`check_settings`] at `base_url`
        /// with structured output.
        pub fn settings(&self, base_url: &str) -> AppSettings {
            let mut settings = check_settings(base_url, true);
            settings.custom_words = words(self.lists);
            settings.word_list_llm_check = self.switch;
            settings.post_process_mode = self.mode;
            settings
        }

        /// The provider's answers, as a [`FakeProvider`] gives them.
        pub fn answers(&self) -> Vec<Result<Option<String>, String>> {
            vec![self
                .answer
                .map(|answer| Some(answer.to_string()))
                .ok_or_else(|| "the provider can't be reached".to_string())]
        }
    }

    /// The table of cases (text, lists, switch, mode, model) every way to
    /// a transcript has to treat alike.
    pub fn way_cases() -> Vec<WayCase> {
        let base = WayCase {
            name: "one confirmed, one refused",
            heard: HEARD,
            lists: &["DanyWhere", "Build"],
            switch: true,
            mode: PostProcessMode::WithInstructionKey,
            takes_vocabulary: false,
            answer: Some(FIRST_CONFIRMED),
            text: "DanyWhere zeigt das Bild.",
            asked: true,
        };
        vec![
            base.clone(),
            WayCase {
                name: "both confirmed",
                answer: Some("{\"replace\": [2, 1]}"),
                text: "DanyWhere zeigt das Build.",
                ..base.clone()
            },
            WayCase {
                name: "none confirmed",
                answer: Some("{\"replace\": []}"),
                text: HEARD,
                ..base.clone()
            },
            WayCase {
                name: "the switch off",
                switch: false,
                text: HEARD,
                asked: false,
                ..base.clone()
            },
            WayCase {
                name: "post-processing never",
                mode: PostProcessMode::Never,
                text: HEARD,
                asked: false,
                ..base.clone()
            },
            WayCase {
                name: "post-processed",
                mode: PostProcessMode::Always,
                text: HEARD,
                asked: false,
                ..base.clone()
            },
            WayCase {
                name: "a model with vocabulary",
                takes_vocabulary: true,
                text: HEARD,
                asked: false,
                ..base.clone()
            },
            WayCase {
                name: "no word list",
                lists: &[],
                text: HEARD,
                asked: false,
                ..base.clone()
            },
            WayCase {
                name: "no candidate",
                heard: "Das zeigt ein Foto.",
                text: "Das zeigt ein Foto.",
                asked: false,
                ..base.clone()
            },
            WayCase {
                name: "the provider fails",
                answer: None,
                text: HEARD,
                ..base
            },
        ]
    }

    /// A request as a [`FakeProvider`] keeps it.
    #[derive(Debug, Clone, PartialEq)]
    pub struct Asked {
        pub provider_id: String,
        pub model: String,
        pub api_key: String,
        pub system: Option<String>,
        pub schema: bool,
        pub user: String,
        pub skip_reasoning: bool,
    }

    /// A provider that gives its answers in order (then an error) and keeps
    /// every request.
    pub struct FakeProvider {
        answers: Mutex<Vec<Result<Option<String>, String>>>,
        asked: Mutex<Vec<Asked>>,
        /// It never answers.
        silent: bool,
    }

    impl FakeProvider {
        pub fn answering(answers: Vec<Result<Option<String>, String>>) -> Self {
            Self {
                answers: Mutex::new(answers),
                asked: Mutex::new(Vec::new()),
                silent: false,
            }
        }

        /// A provider that takes every request and never answers.
        pub fn silent() -> Self {
            Self {
                silent: true,
                ..Self::answering(Vec::new())
            }
        }

        /// The requests, in order.
        pub fn asked(&self) -> Vec<Asked> {
            self.asked
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }
    }

    impl AskProvider for FakeProvider {
        fn ask(
            &self,
            _settings: &AppSettings,
            request: CheckRequest<'_>,
        ) -> impl std::future::Future<Output = Result<Option<String>, String>> + Send {
            self.asked
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(Asked {
                    provider_id: request.provider.id.clone(),
                    model: request.model.to_string(),
                    api_key: request.api_key.to_string(),
                    system: request.system.map(str::to_string),
                    schema: request.schema.is_some(),
                    user: request.user,
                    skip_reasoning: request.skip_reasoning,
                });
            let mut answers = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
            let answer = if answers.is_empty() {
                Err("no answer left".to_string())
            } else {
                answers.remove(0)
            };
            let silent = self.silent;
            async move {
                if silent {
                    std::future::pending::<()>().await;
                }
                answer
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{check_settings, pair, words, Asked, FakeProvider};
    use super::*;
    use crate::settings::APPLE_INTELLIGENCE_PROVIDER_ID;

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
        // Post-processing gets the candidates as a hint instead.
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
        crate::post_process_setup::pretend_local_model_on_disk(true);
        assert!(wanted(&settings, false));

        let found = vec![pair("Deniware", "DanyWhere")];
        let provider = FakeProvider::answering(vec![Ok(Some(r#"{"replace":[1]}"#.to_string()))]);
        let confirmed = crate::runtime::block_on(check(&provider, &settings, "Deniware", &found));
        assert_eq!(confirmed, Ok(found.clone()));
        assert_eq!(provider.asked().len(), 1);
        assert_eq!(provider.asked()[0].provider_id, LOCAL_MODEL_PROVIDER_ID);
    }

    // User, 2026-12-05: the local model's time limit grows with the
    // dictation; the check reads the whole of it.
    #[test]
    fn the_local_model_gets_longer_to_check_a_longer_dictation() {
        let mut settings = check_settings("http://localhost", true);
        settings.post_process_provider_id = crate::settings::LOCAL_MODEL_PROVIDER_ID.to_string();
        let ten_minutes = "Deniware ".repeat(1022);
        assert_eq!(time_limit(&settings, "Deniware").as_secs(), 61);
        assert_eq!(time_limit(&settings, &ten_minutes).as_secs(), 60 + 128);
        // Another provider, or a limit the user set, stays as it is.
        let cloud = check_settings("http://localhost", true);
        assert_eq!(time_limit(&cloud, &ten_minutes).as_secs(), 60);
        settings.post_process_timeout_secs = 45;
        assert_eq!(time_limit(&settings, &ten_minutes).as_secs(), 45);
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
            text: &'a str,
            candidates: &'a [WordListMatch],
        ) -> CheckAnswer<'a> {
            Box::pin(check(&self.0, settings, text, candidates))
        }
    }

    #[test]
    fn names_check_only_where_a_candidate_is_and_the_check_is_wanted() {
        use super::testing::HEARD;
        let settings = check_settings("http://localhost", true);
        let names = Names::of(&settings, HEARD, false, false);
        assert_eq!(
            names,
            Names {
                candidates: vec![pair("Deniware", "DanyWhere"), pair("Bild", "Build")],
                checks: true,
            }
        );
        assert!(names.misheard());
        // Post-processed: the hint, no check.
        assert!(!Names::of(&settings, HEARD, false, true).checks);
        assert!(Names::of(&settings, HEARD, false, true).misheard());
        // A model with vocabulary, or nothing that resembles a term.
        assert_eq!(Names::of(&settings, HEARD, true, false), Names::none());
        assert_eq!(Names::of(&settings, "hello", false, false), Names::none());
    }

    /// Criterion: no line of the log holds a word of a transcript or a
    /// list, whatever the provider answers.
    #[test]
    fn no_line_of_the_log_holds_a_word_of_the_text_or_the_lists() {
        use super::testing::HEARD;
        crate::log_capture::start();
        let settings = check_settings("http://localhost", true);
        let names = Names::of(&settings, HEARD, false, false);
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
        let names = Names::of(&settings, HEARD, false, false);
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
    fn the_checks_request_is_kept_as_far_as_it_got() {
        use super::testing::HEARD;
        use crate::failed_request::{Reached, RequestKind};
        let settings = check_settings("http://localhost", true);
        let names = Names::of(&settings, HEARD, false, false);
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
            request_kept(&local, &names.candidates, Reached::Yes, 1),
            None
        );
        assert_eq!(request_kept(&settings, &[], Reached::Yes, 1), None);
    }
}

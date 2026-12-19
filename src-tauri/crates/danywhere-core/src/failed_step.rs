//! DanyWhere: the last post-processing of a History entry that gave no
//! text, as History shows it beside the steps that did (`FailedStep`).
//!
//! A step that worked keeps what made it in its version
//! (`history_versions::VersionStep`): the provider, the model, the prompts
//! and the request word for word. One that failed kept its reason only
//! (`dictation_record::DictationRecord::post_process_failure`) and whom its
//! request was for (`failed_request`). A [`FailedStep`] keeps the same as a
//! step that worked, and what went wrong: the reason as a notice names it,
//! the provider's answer as far as it may be shown ([`answer_shown`]), how
//! long it took and whether anything reached anybody. For a job a server
//! got, the job's values ([`SentJob`]): the server builds the request.
//!
//! The user's decisions (2026-12-16, on the draft): an entry keeps
//! only its last failure, also after a later success; of the provider's
//! answer the text, cut to [`MAX_ANSWER_CHARS`] and without anything that
//! looks like a key, and for 401 and 403 the status alone. Never kept: a
//! key, a token, a header, the local helper's key, a provider's address
//! (one of the user's own can hold `?key=` or `user:pass@`).

use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::failed_request::Reached;
use crate::history_versions::{AiStepDetails, VersionAuthor, VersionStep};
use crate::post_process_failure::PostProcessFailure;
use crate::post_process_job::Job;

/// The longest answer of a provider a failed step keeps, in characters.
pub const MAX_ANSWER_CHARS: usize = 200;

/// The last post-processing of an entry that gave no text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct FailedStep {
    /// What made it, as a step that worked keeps it: its time, prompts,
    /// profile, provider, model, instruction, selection, the request as it
    /// went out, the server's part and how long it took.
    pub step: VersionStep,
    /// Why it failed: the detail of the notice that said so
    /// (`PostProcessFailure::notice_detail`, read by the frontend's
    /// `postProcessFailure.ts`), without anything that looks like a key;
    /// `"{}"` for a reason not known.
    pub failure: String,
    /// What the provider answered, as far as it may be shown
    /// ([`answer_shown`]); `None` without an answer, or for 401 and 403.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    /// Whether its request reached anybody: `No` says that nothing was
    /// sent.
    pub reached: Reached,
    /// For a job a server got: the job's values, from which the server
    /// builds the request; `None` for a request this computer sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<SentJob>,
}

/// The values of a post-processing's job a server got
/// (`post_process_job::Job`), as History shows them: the prompts and the
/// instruction are the step's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct SentJob {
    /// The dictation's text.
    pub text: String,
    /// The word lists' terms in effect.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub known_terms: Vec<String>,
    /// The earlier dictations that went along as context, each as text.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub earlier: Vec<String>,
    /// How many pieces of collected context went along; the entry keeps
    /// their texts where a model read them.
    #[serde(skip_serializing_if = "is_zero", default)]
    pub pieces: u32,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

impl SentJob {
    /// The values of `job`.
    pub fn of(job: &Job) -> Self {
        let context = job.context.as_ref();
        Self {
            text: job.text.clone(),
            known_terms: job.known_terms.clone(),
            earlier: context.map(|c| c.earlier.clone()).unwrap_or_default(),
            pieces: context.map_or(0, |c| u32::try_from(c.pieces.len()).unwrap_or(u32::MAX)),
        }
    }
}

impl FailedStep {
    /// The step of a post-processing made of `details` that failed with
    /// `failure` at `at` (Unix milliseconds), the provider answering
    /// `answer` ([`answer_shown`]), its request reaching anybody as far as
    /// `reached` says.
    pub fn new(
        at: i64,
        details: &AiStepDetails,
        failure: &PostProcessFailure,
        answer: Option<String>,
        reached: Reached,
    ) -> Self {
        let mut step = VersionStep::new(VersionAuthor::Ai, Some(at));
        // The prompts' names as a step that worked names them
        // (`prompt_library::request_names`).
        step.prompt_name = (!details.prompts.is_empty()).then(|| {
            details
                .prompts
                .iter()
                .map(|prompt| prompt.name.as_str())
                .collect::<Vec<_>>()
                .join(crate::prompt_library::NAMES_SEPARATOR)
        });
        step.spoken_instruction = false;
        step.prompts = details.prompts.clone();
        step.profile = details.profile.clone();
        step.provider = details.provider.clone();
        step.model = details.model.clone();
        step.instruction = details.instruction.clone();
        step.selection = details.selection;
        step.request = details.request.clone();
        step.server = details.server.clone();
        step.text_pieces = details.text_pieces;
        step.took_ms = details.took_ms;
        Self {
            step,
            failure: without_keys(&crate::dictation_record::failure_detail(failure)),
            answer: answer.as_deref().and_then(cleaned),
            reached,
            job: None,
        }
    }

    /// The same step, of `job` that a server got.
    pub fn of_job(self, job: &Job) -> Self {
        Self {
            job: Some(SentJob::of(job)),
            ..self
        }
    }

    /// The same step in the profile `id` of `profiles`, as it is named now
    /// (`AiStepDetails::in_profile`).
    pub fn in_profile(mut self, profiles: &[crate::profiles::Profile], id: &str) -> Self {
        self.step.profile = AiStepDetails::default().in_profile(profiles, id).profile;
        self
    }

    /// The same step, made by History for an entry rather than by its
    /// dictation.
    pub fn from_history(mut self) -> Self {
        self.step.added_later = true;
        self
    }
}

/// What a failed step shows of a provider's answer, from the error of its
/// client (`llm_client`, "API request failed with status 500: …"): the
/// answer's text, without anything that looks like a key ([`without_keys`]),
/// cut to [`MAX_ANSWER_CHARS`]; `None` for 401 and 403, whose answers name
/// the key (OpenAI quotes its beginning and end), and where nothing is
/// left.
pub fn answer_shown(error: &str) -> Option<String> {
    let status = crate::post_process_failure::error_status(error)?;
    if matches!(status, 401 | 403) {
        return None;
    }
    let prefix = format!(
        "{}{status}",
        crate::post_process_failure::STATUS_ERROR_PREFIX
    );
    let body = error.trim_start().strip_prefix(&prefix)?;
    let body = body.strip_prefix(':').unwrap_or(body);
    cleaned(body)
}

/// `text` as a failed step keeps an answer: without keys, trimmed and cut
/// to [`MAX_ANSWER_CHARS`]; `None` where nothing is left.
fn cleaned(text: &str) -> Option<String> {
    let text = without_keys(&crate::post_process_failure::redact_secrets(text.trim()));
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.chars().count() <= MAX_ANSWER_CHARS {
        return Some(text.to_string());
    }
    let mut short: String = text.chars().take(MAX_ANSWER_CHARS - 1).collect();
    short.push('…');
    Some(short)
}

/// `text` without what looks like a key, a token or a password: keys of
/// the known forms (`sk-…`, `AIza…`, `gh…_`, `xox…-`, a JWT), a bearer
/// token, the value of a field or parameter named like a key, the user and
/// password of an address, and any long run of letters and digits.
pub fn without_keys(text: &str) -> String {
    static PATTERNS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        [
            // The user and password of an address.
            (r"([A-Za-z][A-Za-z0-9+.\-]*://)[^/\s@\x22\\]+@", "${1}[removed]@"),
            // A bearer token.
            (r"(?i)\b(bearer)\s+[A-Za-z0-9._~+/=\-]+", "${1} [removed]"),
            // A field or parameter named like a key, JSON or a query.
            (
                r#"(?i)\b((?:api[_-]?key|apikey|access[_-]?token|refresh[_-]?token|id[_-]?token|token|secret|password|passwd|key|auth)\\?"?\s*[:=]\s*\\?"?)[^\s"\\&,;}]+"#,
                "${1}[removed]",
            ),
            // Keys of the known forms.
            (r"\bsk-[A-Za-z0-9_\-]{6,}", "sk-[removed]"),
            (r"\bAIza[0-9A-Za-z_\-]{20,}", "[removed]"),
            (r"\bgh[pousr]_[A-Za-z0-9]{20,}", "[removed]"),
            (r"\bxox[abpors]-[A-Za-z0-9\-]{8,}", "[removed]"),
            (
                r"\beyJ[A-Za-z0-9_\-]{4,}\.[A-Za-z0-9_\-]{4,}\.[A-Za-z0-9_\-]{4,}",
                "[removed]",
            ),
        ]
        .into_iter()
        .filter_map(|(pattern, with)| Regex::new(pattern).ok().map(|regex| (regex, with)))
        .collect()
    });
    let mut text = text.to_string();
    for (pattern, with) in patterns {
        text = pattern.replace_all(&text, *with).into_owned();
    }
    without_long_runs(&text)
}

/// `text` without any run of 24 or more letters, digits, `_` and `-` that
/// has letters and digits both: a key of a form not known.
fn without_long_runs(text: &str) -> String {
    static RUN: OnceLock<Option<Regex>> = OnceLock::new();
    let Some(run) = RUN
        .get_or_init(|| Regex::new(r"[A-Za-z0-9_\-]{24,}").ok())
        .as_ref()
    else {
        return text.to_string();
    };
    run.replace_all(text, |found: &regex::Captures<'_>| {
        let found = &found[0];
        let letters = found.chars().any(|c| c.is_ascii_alphabetic());
        let digits = found.chars().any(|c| c.is_ascii_digit());
        if letters && digits {
            "[removed]".to_string()
        } else {
            found.to_string()
        }
    })
    .into_owned()
}

#[cfg(test)]
mod tests;
